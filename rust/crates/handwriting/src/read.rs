//! A photo of a filled sheet -> its letters as pen strokes.

use vecscribe_geometry::{Point, Stroke, in_parallel};
use vecscribe_imaging::Grey;

use crate::find::{Found, find_sheet};
use crate::ink::{FINER, Ink, Level, Line, Patch, Piece};
use crate::judge::{Seen, has_dots, judged};
use crate::light::{darkness, tone_at};
use crate::plane::{Bend, flattened};
use crate::sheet::{LINE, MARK, MARKS};
use crate::trace::{Xy, joined, length, simplified, smoothed};
use crate::{HandwritingError, Sheet, State, bend};

/// Pixels to the millimetre of a letter's picture, and of the whole sheet when it is straightened.
pub const PICTURE_PX: f64 = 10.0;
/// From the top of a letter's picture to the line letters stand on, millimetres.
pub const PICTURE_LINE: f64 = LINE;

/// The same while the lines of the cells are followed: they are long, so less will do.
const ROUGH_PX: f64 = 5.0;
/// Pixels of the photo for a millimetre of the sheet: with fewer, thin strokes are lost.
const LEAST_SCALE: f64 = 3.2;
/// How far a sharp edge may be spread (the deviation of a bell curve), millimetres.
const MOST_BLUR: f64 = 0.42;
/// The least darkness taken for ink before the ink of the sheet is known, 0 to 255.
const LEAST_INK: f64 = 38.0;
/// A sheet with less ink than this in all its cells is empty, square millimetres.
const NOTHING: f64 = 0.4;
/// Half the width of a pen, millimetres.
const PENS: std::ops::RangeInclusive<f64> = 0.1..=0.6;
/// How far the shake of the pixels is smoothed along a stroke, and how far a stroke with fewer points may be off,
/// millimetres.
const SMOOTH: f64 = 0.17;
const OFF: f64 = 0.02;

/// A letter as it was written.
#[derive(Debug, Clone, PartialEq)]
pub struct Letter {
    /// Which one.
    pub ch: char,
    /// Whether it will do.
    pub state: State,
    /// The way of the pen, millimetres on the form: x from the left side of the cell, y from the line letters stand on,
    /// downwards. A single point is a dot.
    pub strokes: Vec<Stroke>,
    /// The cell in the photo, straightened and evenly lit, [`PICTURE_PX`] pixels to the millimetre; the line is
    /// [`PICTURE_LINE`] millimetres from the top.
    pub picture: Grey,
}

/// A sheet that was read.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetRead {
    /// Which one.
    pub sheet: Sheet,
    /// All its letters, in the order of the cells; those not written too.
    pub letters: Vec<Letter>,
}

/// Reads a photo of a filled sheet, whichever way it is turned.
///
/// # Errors
///
/// When the sheet cannot be found or read in the photo, and when it is another one than `wanted`.
pub fn read_sheet(photo: &Grey, wanted: Option<Sheet>) -> Result<SheetRead, HandwritingError> {
    let (sheet, page) = straightened(photo)?;
    if let Some(wanted) = wanted.filter(|&w| w != sheet) {
        return Err(HandwritingError::WrongSheet { wanted, found: sheet });
    }
    let dark = darkness(&page, PICTURE_PX);
    drop(page);
    if blur(&dark) > MOST_BLUR * PICTURE_PX {
        return Err(HandwritingError::Blurred);
    }
    let cells = sheet.cells();
    let patches: Vec<Patch> = cells.iter().map(|c| Patch::of(&dark, PICTURE_PX, c)).collect();
    drop(dark);
    let letters = match level(&patches) {
        None => cells.iter().zip(&patches).map(|(c, p)| empty(c.ch, p)).collect(),
        Some(level) => letters(&cells.iter().map(|c| c.ch).collect::<Vec<_>>(), &patches, level),
    };
    Ok(SheetRead { sheet, letters })
}

/// The sheet in a photo as if it lay flat under the camera, the right way up, [`PICTURE_PX`] pixels to the millimetre.
///
/// # Errors
///
/// When there is none in the photo, or it is too small in it.
pub fn straightened(photo: &Grey) -> Result<(Sheet, Grey), HandwritingError> {
    let Found { sheet, mut plane } = find_sheet(photo)?;
    let scale = MARKS.iter().map(|&m| plane.scale_at(m)).fold(f64::INFINITY, f64::min);
    if scale < LEAST_SCALE {
        return Err(HandwritingError::TooSmall);
    }
    // of more pixels than are needed the mean is taken: that is less noise
    let times = (scale / PICTURE_PX).round().max(1.0) as usize;
    let smaller = (times > 1).then(|| photo.reduced(times, times));
    let photo = smaller.as_ref().unwrap_or(photo);
    plane = plane.smaller(times);
    let rough = flattened(photo, &plane, &Bend::default(), ROUGH_PX);
    let bend = bend::followed(&darkness(&rough, ROUGH_PX), ROUGH_PX, sheet);
    Ok((sheet, flattened(photo, &plane, &bend, PICTURE_PX)))
}

/// How far the edges of the corner marks are spread, pixels: the deviation of the bell curve that blurs a sharp edge so.
fn blur(dark: &Grey) -> f64 {
    let mut found = Vec::new();
    let reach = (0.18 * MARK * PICTURE_PX) as isize;
    for (x, y) in MARKS {
        for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            for along in [-0.35, -0.2, 0.0, 0.2, 0.35] {
                let edge = (x + (dx / 2.0 + along * dy) * MARK, y + (dy / 2.0 + along * dx) * MARK);
                let at = |i: isize| {
                    let i = i as f64;
                    let (x, y) = ((edge.0 * PICTURE_PX + i * dx) as usize, (edge.1 * PICTURE_PX + i * dy) as usize);
                    f64::from(dark.at(x.min(dark.width() - 1), y.min(dark.height() - 1)))
                };
                let tones: Vec<f64> = (-reach..=reach).map(at).collect();
                let all = tones.iter().copied().fold(0.0, f64::max) - tones.iter().copied().fold(255.0, f64::min);
                // over two pixels, so that noise is not taken for sharpness
                let steepest = tones.windows(3).map(|w| (w[2] - w[0]).abs() / 2.0).fold(0.0, f64::max);
                if all > 60.0 {
                    found.push(all / (steepest * std::f64::consts::TAU.sqrt()));
                }
            }
        }
    }
    found.sort_by(f64::total_cmp);
    found.get(found.len() / 2).copied().unwrap_or(0.0)
}

/// How dark the ink of a sheet is; none when there is no ink.
fn level(patches: &[Patch]) -> Option<Level> {
    let mut counts = [0; 256];
    patches.iter().for_each(|p| p.count(&mut counts));
    // the paper is most of it; what is far darker than its own noise is ink
    let paper = f64::from(tone_at(&counts, 0.5));
    let noise = f64::from(tone_at(&counts, 0.84)) - paper;
    let least = (paper + 5.0 * noise).max(LEAST_INK);
    counts.iter_mut().enumerate().filter(|(tone, _)| (*tone as f64) < least).for_each(|(_, n)| *n = 0);
    let enough = counts.iter().sum::<usize>() as f64 > NOTHING * PICTURE_PX * PICTURE_PX;
    enough.then(|| Level { ink: f64::from(tone_at(&counts, 0.7)), line: Line::usual(patches) })
}

fn empty(ch: char, patch: &Patch) -> Letter {
    Letter { ch, state: State::Empty, strokes: Vec::new(), picture: patch.picture() }
}

fn letters(chars: &[char], patches: &[Patch], level: Level) -> Vec<Letter> {
    let inks = in_parallel(patches.len(), |i| patches[i].ink(level));
    // one pen wrote all of it
    let mut halves: Vec<f64> = inks.iter().flat_map(|ink| &ink.pieces).flat_map(|p| p.skeleton.halves()).collect();
    halves.sort_by(f64::total_cmp);
    let px = PICTURE_PX * FINER as f64;
    let pen = halves.get(halves.len() / 2).map_or(0.25, |h| h / px).clamp(*PENS.start(), *PENS.end()) * px;
    let written = in_parallel(chars.len(), |i| strokes(chars[i], &inks[i], pen));
    let seen: Vec<Seen<'_>> = chars
        .iter()
        .zip(&written)
        .zip(&inks)
        .map(|((&ch, (strokes, cut)), ink)| {
            let area: f64 = ink.pieces.iter().map(|p| p.area).sum();
            Seen { ch, strokes, cut: *cut, line: area / (2.0 * pen * px), ink: ink.level / level.ink }
        })
        .collect();
    let states = judged(&seen);
    let parts = chars.iter().zip(patches).zip(written.iter().zip(states));
    parts
        .map(|((&ch, patch), ((strokes, _), state))| Letter { ch, state, strokes: strokes.clone(), picture: patch.picture() })
        .collect()
}

/// The strokes of the ink in a cell, and whether the letter goes on beyond its sides.
fn strokes(ch: char, ink: &Ink, pen: f64) -> (Vec<Stroke>, bool) {
    let px = PICTURE_PX * FINER as f64;
    let wide = 2.0 * pen;
    let size = |p: &Piece| p.width.max(p.height);
    let all: f64 = ink.pieces.iter().map(|p| p.area).sum();
    let largest = ink.pieces.iter().map(size).fold(0.0, f64::max);
    // a tail of a neighbour comes in from beyond the side and is not most of what is there
    let foreign = |p: &Piece| p.enters.is_some_and(|depth| depth < 2.0 * px || p.area < 0.3 * all);
    let (mut dots, mut lines): (Vec<Xy>, Vec<Vec<Xy>>) = (Vec::new(), Vec::new());
    let mut cut = false;
    for piece in ink.pieces.iter().filter(|p| p.area > 0.3 * wide * wide && !foreign(p)) {
        let small = size(piece) <= 1.9 * wide;
        if small && largest > 4.0 * wide && !has_dots(ch) {
            continue;
        }
        cut |= piece.enters.is_some();
        // a dot that was filled in
        let round =
            piece.area > 0.6 * piece.width * piece.height && piece.width.max(piece.height) < 1.6 * piece.width.min(piece.height);
        let middle = (piece.at.0 + 2.0 + piece.width / 2.0, piece.at.1 + 2.0 + piece.height / 2.0);
        if small || round && size(piece) < 4.5 * wide {
            dots.push(middle);
            continue;
        }
        let found = piece.skeleton.strokes(pen);
        if found.is_empty() {
            dots.push(middle);
        }
        lines.extend(found.into_iter().map(|s| s.into_iter().map(|(x, y)| (x + piece.at.0, y + piece.at.1)).collect()));
    }
    let lines = joined(lines, 0.7 * px, |p| ink.faint(p));
    let mut out: Vec<Stroke> = lines
        .iter()
        .map(|s| smoothed(s, SMOOTH * px))
        .filter(|s| length(s) > 0.6 * wide)
        .map(|s| simplified(&as_written(s), OFF * px))
        .chain(dots.into_iter().map(|d| vec![d]))
        // the middle of the first pixel is half a pixel from the side
        .map(|s| s.into_iter().map(|(x, y)| Point::new((x + 0.5) / px, (y + 0.5) / px - LINE)).collect())
        .collect();
    in_order(&mut out);
    (out, cut)
}

/// A stroke in the direction a hand writes it: downwards or, when it is level, to the right; a ring from its top.
fn as_written(mut points: Vec<Xy>) -> Vec<Xy> {
    let (first, last) = (points[0], points[points.len() - 1]);
    if first == last {
        points.pop();
        let top = (0..points.len()).min_by(|&i, &j| points[i].1.total_cmp(&points[j].1)).unwrap_or(0);
        points.rotate_left(top);
        // to the left from there, as an "o" is written
        if points[points.len() / 4].0 > points[points.len() * 3 / 4].0 {
            points[1..].reverse();
        }
        points.push(points[0]);
        return points;
    }
    let (right, down) = (last.0 - first.0, last.1 - first.1);
    let backwards = if down.abs() > right.abs() { down < 0.0 } else { right < 0.0 };
    if backwards {
        points.reverse();
    }
    points
}

/// Strokes from left to right, of those that begin at about the same place the upper one first; dots at the end.
fn in_order(strokes: &mut [Stroke]) {
    /// Strokes that begin this close side by side begin at the same place, millimetres.
    const SAME: f64 = 1.2;
    let left = |s: &Stroke| s.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let top = |s: &Stroke| s.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    let key = |s: &Stroke| (s.len() == 1, (left(s) / SAME).floor(), top(s));
    strokes.sort_by(|a, b| {
        let (a, b) = (key(a), key(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.total_cmp(&b.2))
    });
}

#[cfg(test)]
mod tests {
    use vecscribe_fonts::{FontLibrary, GlyphShape, Typeface};

    use super::*;
    use crate::simulated::{Camera, Nearness, Paper, Sheeted, Written, compared, written};
    use crate::{Corner, Doubt, Handwriting};

    /// Fewer pixels than a phone takes, to be quick.
    const SMALL: (usize, usize) = (1350, 1800);

    fn filled(sheet: Sheet, paper: Paper, letters: &[Written]) -> Sheeted {
        let mut page = Sheeted::printed(sheet, paper, 8.0);
        page.write(letters, 0.55, 0.22);
        page
    }

    /// Nearly all letters are found; of nearly all of them every part of the true line was read, and nothing was read
    /// that is not there, to within `off` millimetres.
    fn assert_near(near: &Nearness, off: f64) {
        assert!(near.found * 100 >= near.written * 97, "{} of {} letters", near.found, near.written);
        for (what, letters) in [("missed", &near.missed), ("added", &near.added)] {
            let bad: Vec<_> = letters.iter().filter(|l| l.1 > off).collect();
            assert!(bad.len() * 100 <= letters.len() * 4, "{what}: {bad:?}");
        }
    }

    #[test]
    fn a_sheet_photographed_askew_in_uneven_light_is_read_back() {
        let truth = written(Sheet::Russian, "pangolin", 3);
        let mut camera = Camera::phone(SMALL);
        // the paper is not flat, and the lens bends lines
        (camera.curl, camera.lens) = (0.8, 0.008);
        let read = read_sheet(&camera.photo(&filled(Sheet::Russian, Paper::Colour, &truth)), None).expect("it is read");
        assert_eq!(read.sheet, Sheet::Russian);
        assert_near(&compared(&read, &truth), 0.3);
    }

    #[test]
    fn a_photo_turned_any_way_is_read_even_when_all_was_printed_black() {
        let truth = written(Sheet::Latin, "neucha", 4);
        let page = filled(Sheet::Latin, Paper::AllBlack, &truth);
        for quarters in 1..4 {
            let read = read_sheet(&Camera::phone(SMALL).turned(quarters).photo(&page), Some(Sheet::Latin)).expect("it is read");
            assert_near(&compared(&read, &truth), 0.35);
        }
    }

    #[test]
    fn a_form_the_plotter_drew_with_the_same_pen_is_read() {
        let truth = written(Sheet::Signs, "shantell", 5);
        let page = filled(Sheet::Signs, Paper::Drawn(0.5), &truth);
        let read = read_sheet(&Camera::phone(SMALL).photo(&page), None).expect("it is read");
        assert_near(&compared(&read, &truth), 0.35);
    }
    #[test]
    fn a_covered_corner_is_named_as_it_is_seen_in_the_photo() {
        let page = Sheeted::printed(Sheet::Russian, Paper::Colour, 6.0);
        let corners = [Corner::TopLeft, Corner::TopRight, Corner::BottomRight, Corner::BottomLeft];
        for (i, corner) in corners.into_iter().enumerate() {
            let mut covered = page.clone();
            let (x, y) = MARKS[i];
            covered.cover((x - 2.0, y - 6.0), (x + 6.0, y + 3.0), 0.6);
            // held upside down the photo shows it across
            for (quarters, seen) in [(0, corner), (2, corners[(i + 2) % 4])] {
                let photo = Camera::phone((900, 1200)).turned(quarters).photo(&covered);
                assert_eq!(read_sheet(&photo, None), Err(HandwritingError::MissingMark(seen)), "{corner:?}, {quarters}");
            }
        }
    }

    #[test]
    fn what_is_no_sheet_of_the_form_is_refused() {
        let mut page = Sheeted::blank(6.0);
        assert_eq!(read_sheet(&Camera::phone((900, 1200)).photo(&page), None), Err(HandwritingError::NoForm));
        // a page of writing
        page.write(&written(Sheet::Russian, "caveat", 6), 0.6, 0.2);
        assert_eq!(read_sheet(&Camera::phone((900, 1200)).photo(&page), None), Err(HandwritingError::NoForm));
        assert_eq!(read_sheet(&Grey::filled(40, 30, 200), None), Err(HandwritingError::NoForm));
        // the corners of the form without its row of squares
        let mut form = Sheeted::printed(Sheet::Signs, Paper::Colour, 6.0);
        form.cover((116.0, 10.0), (187.0, 17.0), 0.9);
        assert_eq!(read_sheet(&Camera::phone((900, 1200)).photo(&form), None), Err(HandwritingError::UnknownSheet));
    }

    #[test]
    fn a_bad_photo_is_refused_with_its_fault() {
        let page = filled(Sheet::Russian, Paper::Colour, &written(Sheet::Russian, "caveat", 7));
        let good = Camera::phone((1200, 1600));
        let dark = Camera { bright: 34.0, ..good.clone() };
        assert_eq!(read_sheet(&dark.photo(&page), None), Err(HandwritingError::TooDark));
        for blur in [4.5, 12.0] {
            let blurred = Camera { blur, ..good.clone() };
            assert_eq!(read_sheet(&blurred.photo(&page), None), Err(HandwritingError::Blurred), "{blur}");
        }
        let far = Camera { corners: good.corners.map(|(x, y)| (0.3 + 0.45 * x, 0.3 + 0.45 * y)), ..good.clone() };
        assert_eq!(read_sheet(&far.photo(&page), None), Err(HandwritingError::TooSmall));
        let other = HandwritingError::WrongSheet { wanted: Sheet::Signs, found: Sheet::Russian };
        assert_eq!(read_sheet(&good.photo(&page), Some(Sheet::Signs)), Err(other));
    }

    #[test]
    fn cells_left_empty_and_letters_gone_wrong_are_told_apart() {
        let mut letters = written(Sheet::Russian, "pangolin", 8);
        letters.retain(|l| "абвгдеёжзийклм".contains(l.ch));
        let mark = |ch: char, points: &[(f64, f64)]| {
            let cell = Sheet::Russian.cells().into_iter().find(|c| c.ch == ch).expect("it is on the sheet");
            let place = |&(x, y): &(f64, f64)| Point::new(cell.x + x, cell.line() + y);
            Written { ch, strokes: vec![points.iter().map(place).collect()] }
        };
        // out to the right and into the next cell, which is empty
        letters.push(mark('п', &[(6.0, -5.0), (6.0, 0.0), (6.0, -5.0), (22.0, -5.0)]));
        letters.push(mark('т', &[(6.0, -5.0), (6.6, -4.4)]));
        let scribble: Vec<(f64, f64)> =
            (0..24).map(|i| (4.0 + 0.5 * f64::from(i), if i % 2 == 0 { -6.0 } else { 0.0 })).collect();
        letters.push(mark('ф', &scribble));
        letters.push(mark('н', &[(6.0, -15.0), (6.0, -9.5), (6.0, -12.0), (10.0, -12.0), (10.0, -15.0), (10.0, -9.5)]));
        letters.retain(|l| l.ch != 'й');
        letters.push(mark('й', &[(6.0, -5.0), (6.0, 0.0), (10.0, -5.0), (10.0, 0.0)]));
        let page = filled(Sheet::Russian, Paper::Colour, &letters);
        let read = read_sheet(&Camera::phone(SMALL).photo(&page), None).expect("it is read");
        let state = |ch: char| read.letters.iter().find(|l| l.ch == ch).expect("every cell is there").state;
        for ch in "абвгдеёжзиклм".chars() {
            assert_eq!(state(ch), State::Good, "{ch}");
        }
        for ch in "орсуАБЯ".chars() {
            assert_eq!(state(ch), State::Empty, "{ch}");
        }
        assert_eq!(state('п'), State::TouchesEdge);
        assert_eq!(state('т'), State::TooLittle);
        assert_eq!(state('ф'), State::Doubtful(Doubt::Crossed));
        assert_eq!(state('н'), State::Doubtful(Doubt::Place));
        assert_eq!(state('й'), State::Doubtful(Doubt::Dots));
    }

    #[test]
    fn sheets_in_any_order_make_one_font_that_writes_a_note() {
        let camera = Camera::phone(SMALL);
        let read = |sheet, letters: &[Written]| {
            read_sheet(&camera.photo(&filled(sheet, Paper::Colour, letters)), None).expect("it is read")
        };
        let mut all = Handwriting::new();
        assert_eq!(all.font("Мой почерк"), Err(HandwritingError::FewLetters));
        all.add(read(Sheet::Signs, &written(Sheet::Signs, "neucha", 9))).expect("the first sheet");
        assert_eq!(all.font("Мой почерк"), Err(HandwritingError::FewLetters), "digits alone are no measure");
        let mut letters = written(Sheet::Russian, "neucha", 9);
        letters.retain(|l| l.ch != 'ж' && l.ch != 'Ю');
        all.add(read(Sheet::Russian, &letters)).expect("the second sheet");
        assert_eq!(all.sheets(), [Sheet::Russian, Sheet::Signs]);

        // the letters that were left out, on another copy of the sheet
        let mut rest = written(Sheet::Russian, "neucha", 10);
        rest.retain(|l| l.ch == 'ж' || l.ch == 'Ю' || l.ch == 'о');
        let rest = read(Sheet::Russian, &rest);
        let before = all.font(" Мой почерк ").expect("there are letters enough");
        assert_eq!(all.add(rest.clone()), Err(HandwritingError::SheetTwice(Sheet::Russian)));
        assert_eq!(all.font("Мой почерк").as_ref(), Ok(&before), "nothing has changed");
        all.replace(rest);
        all.set_taken('щ', false);
        let font = all.font("Мой почерк").expect("there are letters enough");
        assert!(font.has('ж') && font.has('Ю') && !before.has('ж') && !font.has('щ') && before.has('щ'));
        assert_ne!(font.strokes('о'), before.strokes('о'), "a new letter takes the place of the old one");
        assert_eq!(font.strokes('в'), before.strokes('в'), "an empty cell takes nothing away");

        let folder = std::env::temp_dir().join(format!("vecscribe-handwriting-{}", std::process::id()));
        let library = FontLibrary::new(&folder);
        let info = library.add_font(&font, "Мой почерк").expect("it is kept");
        assert_eq!((info.id.as_str(), info.name.as_str()), ("мой-почерк", "Мой почерк"));
        let mut face = Typeface::new(library.chain(Some(&info.id)).expect("it is found")).expect("it can be measured");
        std::fs::remove_dir_all(&folder).expect("the folder is ours");
        let own = face.glyph('н').expect("a letter of its own");
        let height = |g: &GlyphShape| g.strokes.iter().flatten().map(|p| -p.y).fold(0.0, f64::max);
        assert!((0.8..1.2).contains(&height(&own)), "{}", height(&own));
        assert!((1.2..2.2).contains(&height(&face.glyph('Н').expect("a capital"))));
        assert!(face.glyph('щ').is_some() && face.glyph('Q').is_some(), "other fonts fill in what is missing");
    }

    #[test]
    #[ignore = "as large as a phone takes them: some seconds"]
    fn a_photo_of_ten_megapixels_is_read() {
        let truth = written(Sheet::Russian, "propis", 11);
        let mut page = Sheeted::printed(Sheet::Russian, Paper::Colour, 12.0);
        page.write(&truth, 0.5, 0.22);
        let mut camera = Camera::phone((2736, 3648)).turned(1);
        (camera.curl, camera.lens) = (1.0, 0.01);
        let photo = camera.photo(&page);
        let start = std::time::Instant::now();
        let read = read_sheet(&photo, None).expect("it is read");
        println!("read in {:?}", start.elapsed());
        assert_near(&compared(&read, &truth), 0.25);
    }
}
