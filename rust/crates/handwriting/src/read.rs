//! A photo of a filled sheet -> its letters as pen strokes.

use std::borrow::Cow;

use vecscribe_geometry::{Point, Stroke, in_parallel};
use vecscribe_imaging::Grey;

use crate::find::{Found, find_sheet};
use crate::frame::{Framed, find_frame};
use crate::ink::{FINER, Ink, Level, Line, Patch, Piece};
use crate::judge::{Seen, has_dots, judged};
use crate::light::{darkness, tone_at};
use crate::plane::{Bend, Plane, flattened, sample};
use crate::sheet::{MARK, MARKS, PAGE};
use crate::trace::{Xy, joined, length, simplified, smoothed};
use crate::{HandwritingError, Paper, Room, Sheet, State, area::Area, bend, squared};

/// Pixels to the millimetre of a letter's picture, and of the whole sheet when it is straightened.
pub const PICTURE_PX: f64 = 12.0;

/// The same while the lines of the cells are followed: they are long, so less will do.
const ROUGH_PX: f64 = 5.0;
/// Pixels of the photo for a millimetre of the sheet: with fewer, thin strokes are lost.
pub(crate) const LEAST_SCALE: f64 = 3.2;
/// How far a sharp edge may be spread (the deviation of a bell curve), millimetres.
const MOST_BLUR: f64 = 0.42;
/// The same for a line of a pen, which has a width of its own.
const MOST_LINE_BLUR: f64 = 0.46;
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
    /// The way of the pen, millimetres on the paper: x from the left side of the letter's room, y from the line letters
    /// stand on, downwards. A single point is a dot.
    pub strokes: Vec<Stroke>,
    /// The room it had.
    pub room: Room,
    /// The place in the photo, straightened and evenly lit, [`PICTURE_PX`] pixels to the millimetre; on squared paper with
    /// a little of what is around it.
    pub picture: Grey,
}

/// A sheet that was read.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetRead {
    /// Which one.
    pub sheet: Sheet,
    /// What it is written on.
    pub paper: Paper,
    /// All its letters, in the order of the cells; those not written too.
    pub letters: Vec<Letter>,
}

/// Reads a photo of a filled sheet, whichever way it is turned. The other kind of paper is tried too when there is no
/// sheet of this kind in the photo.
///
/// # Errors
///
/// When the sheet cannot be found or read in the photo, and when it is another one than `wanted`.
pub fn read_sheet(photo: &Grey, paper: Paper, wanted: Option<Sheet>) -> Result<SheetRead, HandwritingError> {
    let other = if paper == Paper::Form { Paper::Squared } else { Paper::Form };
    let straight = straightened(photo, paper).or_else(|why| match straightened(photo, other) {
        Ok(found) => Ok(found),
        // of a sheet of the other kind that was found, though it cannot be read, its own fault is told
        Err(own @ (HandwritingError::UnknownSheet | HandwritingError::MissingMark(_))) if why == HandwritingError::NoFrame => {
            Err(own)
        }
        Err(own @ HandwritingError::SmallFrame { .. }) => Err(own),
        Err(_) => Err(why),
    })?;
    let Straight { sheet, paper, frame, page } = straight;
    if let Some(wanted) = wanted.filter(|&w| w != sheet) {
        return Err(HandwritingError::WrongSheet { wanted, found: sheet });
    }
    let dark = darkness(&page, PICTURE_PX);
    drop(page);
    let blurred = match frame {
        None => blur(&dark) > MOST_BLUR * PICTURE_PX,
        Some(squares) => line_blur(&dark, squares) > MOST_LINE_BLUR * PICTURE_PX,
    };
    if blurred {
        return Err(HandwritingError::Blurred);
    }
    let areas = match frame {
        None => sheet.cells().iter().map(Area::of_form).collect(),
        Some(squares) => squared::areas(sheet, squares, &dark, PICTURE_PX),
    };
    let patches: Vec<Patch> = areas.into_iter().map(|area| Patch::of(&dark, PICTURE_PX, area)).collect();
    drop(dark);
    let letters = match level(&patches) {
        None => patches.iter().map(empty).collect(),
        Some(level) => letters(&patches, level),
    };
    Ok(SheetRead { sheet, paper, letters })
}

/// A sheet as if it lay flat under the camera, the right way up.
#[derive(Debug, Clone, PartialEq)]
pub struct Straight {
    /// Which one.
    pub sheet: Sheet,
    /// What it is written on.
    pub paper: Paper,
    /// The squares within the frame of a squared sheet, across and down.
    frame: Option<(usize, usize)>,
    /// [`PICTURE_PX`] pixels to the millimetre.
    pub page: Grey,
}

/// Finds the sheet in a photo and straightens it.
///
/// # Errors
///
/// When there is none in the photo, or it is too small in it.
pub fn straightened(photo: &Grey, paper: Paper) -> Result<Straight, HandwritingError> {
    match paper {
        Paper::Form => {
            let Found { sheet, plane } = find_sheet(photo)?;
            let (photo, plane) = nearer(photo, plane, &MARKS)?;
            let rough = flattened(&photo, &plane, &Bend::none(PAGE), ROUGH_PX);
            let bend = bend::followed(&darkness(&rough, ROUGH_PX), ROUGH_PX, sheet);
            Ok(Straight { sheet, paper, frame: None, page: flattened(&photo, &plane, &bend, PICTURE_PX) })
        }
        Paper::Squared => {
            let Framed { sheet, squares, plane, bend } = find_frame(photo)?;
            let (photo, plane) = nearer(photo, plane, &squared::corners(squares))?;
            let rough = flattened(&photo, &plane, &Bend::none(squared::page(squares)), ROUGH_PX);
            let bend = bend::along_squares(&darkness(&rough, ROUGH_PX), ROUGH_PX, squares, &bend);
            Ok(Straight { sheet, paper, frame: Some(squares), page: flattened(&photo, &plane, &bend, PICTURE_PX) })
        }
    }
}

/// The photo with no more pixels than are needed; it is refused when it has too few.
fn nearer<'p>(photo: &'p Grey, plane: Plane, corners: &[Xy; 4]) -> Result<(Cow<'p, Grey>, Plane), HandwritingError> {
    let scale = corners.iter().map(|&m| plane.scale_at(m)).fold(f64::INFINITY, f64::min);
    if scale < LEAST_SCALE {
        return Err(HandwritingError::TooSmall);
    }
    // of more pixels than are needed the mean is taken: that is less noise
    let times = (scale / PICTURE_PX).round().max(1.0) as usize;
    let photo = if times > 1 { Cow::Owned(photo.reduced(times, times)) } else { Cow::Borrowed(photo) };
    Ok((photo, plane.smaller(times)))
}

/// How far the line of the frame is spread, pixels: the deviation of the bell curve it looks like.
fn line_blur(dark: &Grey, squares: (usize, usize)) -> f64 {
    /// Around its place, millimetres.
    const NEAR: f64 = 1.6;
    let corners = squared::corners(squares);
    let reach = (NEAR * PICTURE_PX) as i32;
    let mut found = Vec::new();
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        for n in 0..12 {
            let t = (f64::from(n) + 0.7) / 12.4;
            let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            let tone = |by: i32| {
                let (p, _) = bend::across(p, (p.0 + b.0 - a.0, p.1 + b.1 - a.1), f64::from(by) / PICTURE_PX);
                sample(dark, p.0 * PICTURE_PX, p.1 * PICTURE_PX)
            };
            let tones: Vec<f64> = (-reach..=reach).map(|by| f64::from(tone(by))).collect();
            let peak = tones.iter().copied().fold(0.0, f64::max) - tones.iter().copied().fold(255.0, f64::min);
            let steepest = tones.windows(3).map(|w| (w[2] - w[0]).abs() / 2.0).fold(0.0, f64::max);
            if peak > 25.0 {
                // a bell curve is steepest one deviation from its middle, at this share of its height
                found.push(0.6065 * peak / steepest);
            }
        }
    }
    found.sort_by(f64::total_cmp);
    found.get(found.len() / 2).copied().unwrap_or(0.0)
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

fn empty(patch: &Patch) -> Letter {
    let Area { ch, room, .. } = *patch.area();
    Letter { ch, state: State::Empty, strokes: Vec::new(), room, picture: patch.picture() }
}

fn letters(patches: &[Patch], level: Level) -> Vec<Letter> {
    let inks = in_parallel(patches.len(), |i| patches[i].ink(level));
    // one pen wrote all of it
    let mut halves: Vec<f64> = inks.iter().flat_map(|ink| &ink.pieces).flat_map(|p| p.skeleton.halves()).collect();
    halves.sort_by(f64::total_cmp);
    let px = PICTURE_PX * FINER as f64;
    let pen = halves.get(halves.len() / 2).map_or(0.25, |h| h / px).clamp(*PENS.start(), *PENS.end()) * px;
    let written = in_parallel(patches.len(), |i| strokes(patches[i].area(), &inks[i], pen));
    let seen: Vec<Seen<'_>> = patches
        .iter()
        .zip(&written)
        .zip(&inks)
        .map(|((patch, (strokes, cut)), ink)| {
            let area: f64 = ink.pieces.iter().filter(|p| !p.foreign).map(|p| p.area).sum();
            Seen { ch: patch.area().ch, strokes, cut: *cut, line: area / (2.0 * pen * px), ink: ink.level / level.ink }
        })
        .collect();
    let states = judged(&seen);
    let parts = patches.iter().zip(written.into_iter().zip(states));
    parts.map(|(patch, ((strokes, _), state))| Letter { state, strokes, ..empty(patch) }).collect()
}

/// The strokes of the ink in a cell, and whether the letter goes on beyond its sides.
fn strokes(area: &Area, ink: &Ink, pen: f64) -> (Vec<Stroke>, bool) {
    let px = PICTURE_PX * FINER as f64;
    let wide = 2.0 * pen;
    let size = |p: &Piece| p.width.max(p.height);
    let own = || ink.pieces.iter().filter(|p| !p.foreign);
    let all: f64 = own().map(|p| p.area).sum();
    let largest = own().map(size).fold(0.0, f64::max);
    // a tail of a neighbour comes in from beyond the side and is not most of what is there
    let foreign = |p: &Piece| p.enters.is_some_and(|depth| depth < 2.0 * px || p.area < 0.3 * all);
    let (mut dots, mut lines): (Vec<Xy>, Vec<Vec<Xy>>) = (Vec::new(), Vec::new());
    let mut cut = false;
    for piece in own().filter(|p| p.area > 0.3 * wide * wide && !foreign(p)) {
        let small = size(piece) <= 1.9 * wide;
        if small && largest > 4.0 * wide && !has_dots(area.ch) {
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
        .map(|s| s.into_iter().map(|(x, y)| Point::new((x + 0.5) / px - area.left, (y + 0.5) / px - area.line)).collect())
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
    use crate::simulated::{Camera, Nearness, Notebook, Print, Sheeted, Written, compared, in_squares, written, written_at};
    use crate::{Corner, Doubt, Handwriting};

    /// Fewer pixels than a phone takes, to be quick.
    const SMALL: (usize, usize) = (1350, 1800);

    fn read_form(photo: &Grey, wanted: Option<Sheet>) -> Result<SheetRead, HandwritingError> {
        read_sheet(photo, Paper::Form, wanted)
    }

    fn filled(sheet: Sheet, paper: Print, letters: &[Written]) -> Sheeted {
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
        let read = read_form(&camera.photo(&filled(Sheet::Russian, Print::Colour, &truth)), None).expect("it is read");
        assert_eq!(read.sheet, Sheet::Russian);
        assert_near(&compared(&read, &truth), 0.3);
    }

    #[test]
    fn a_photo_turned_any_way_is_read_even_when_all_was_printed_black() {
        let truth = written(Sheet::Latin, "neucha", 4);
        let page = filled(Sheet::Latin, Print::AllBlack, &truth);
        for quarters in 1..4 {
            let read = read_form(&Camera::phone(SMALL).turned(quarters).photo(&page), Some(Sheet::Latin)).expect("it is read");
            assert_near(&compared(&read, &truth), 0.35);
        }
    }

    #[test]
    fn a_form_the_plotter_drew_with_the_same_pen_is_read() {
        let truth = written(Sheet::Signs, "shantell", 5);
        let page = filled(Sheet::Signs, Print::Drawn(0.5), &truth);
        let read = read_form(&Camera::phone(SMALL).photo(&page), None).expect("it is read");
        assert_near(&compared(&read, &truth), 0.35);
    }
    #[test]
    fn a_covered_corner_is_named_as_it_is_seen_in_the_photo() {
        let page = Sheeted::printed(Sheet::Russian, Print::Colour, 6.0);
        let corners = [Corner::TopLeft, Corner::TopRight, Corner::BottomRight, Corner::BottomLeft];
        for (i, corner) in corners.into_iter().enumerate() {
            let mut covered = page.clone();
            let (x, y) = MARKS[i];
            covered.cover((x - 2.0, y - 6.0), (x + 6.0, y + 3.0), 0.6);
            // held upside down the photo shows it across
            for (quarters, seen) in [(0, corner), (2, corners[(i + 2) % 4])] {
                let photo = Camera::phone((900, 1200)).turned(quarters).photo(&covered);
                assert_eq!(read_form(&photo, None), Err(HandwritingError::MissingMark(seen)), "{corner:?}, {quarters}");
            }
        }
    }

    #[test]
    fn what_is_no_sheet_of_the_form_is_refused() {
        let mut page = Sheeted::blank(PAGE, 6.0);
        assert_eq!(read_form(&Camera::phone((900, 1200)).photo(&page), None), Err(HandwritingError::NoForm));
        // a page of writing
        page.write(&written(Sheet::Russian, "caveat", 6), 0.6, 0.2);
        assert_eq!(read_form(&Camera::phone((900, 1200)).photo(&page), None), Err(HandwritingError::NoForm));
        assert_eq!(read_form(&Grey::filled(40, 30, 200), None), Err(HandwritingError::NoForm));
        // the corners of the form without its row of squares
        let mut form = Sheeted::printed(Sheet::Signs, Print::Colour, 6.0);
        form.cover((116.0, 10.0), (187.0, 17.0), 0.9);
        assert_eq!(read_form(&Camera::phone((900, 1200)).photo(&form), None), Err(HandwritingError::UnknownSheet));
    }

    #[test]
    fn a_bad_photo_is_refused_with_its_fault() {
        let page = filled(Sheet::Russian, Print::Colour, &written(Sheet::Russian, "caveat", 7));
        let good = Camera::phone((1200, 1600));
        let dark = Camera { bright: 34.0, ..good.clone() };
        assert_eq!(read_form(&dark.photo(&page), None), Err(HandwritingError::TooDark));
        for blur in [4.5, 12.0] {
            let blurred = Camera { blur, ..good.clone() };
            assert_eq!(read_form(&blurred.photo(&page), None), Err(HandwritingError::Blurred), "{blur}");
        }
        let far = Camera { corners: good.corners.map(|(x, y)| (0.3 + 0.45 * x, 0.3 + 0.45 * y)), ..good.clone() };
        assert_eq!(read_form(&far.photo(&page), None), Err(HandwritingError::TooSmall));
        let other = HandwritingError::WrongSheet { wanted: Sheet::Signs, found: Sheet::Russian };
        assert_eq!(read_form(&good.photo(&page), Some(Sheet::Signs)), Err(other));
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
        let page = filled(Sheet::Russian, Print::Colour, &letters);
        let read = read_form(&Camera::phone(SMALL).photo(&page), None).expect("it is read");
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
            read_form(&camera.photo(&filled(sheet, Print::Colour, letters)), None).expect("it is read")
        };
        let mut all = Handwriting::new();
        assert_eq!(all.font("Мой почерк"), Err(HandwritingError::FewLetters));
        all.add(read(Sheet::Signs, &written(Sheet::Signs, "neucha", 9)));
        assert_eq!(all.font("Мой почерк"), Err(HandwritingError::FewLetters), "digits alone are no measure");
        let mut letters = written(Sheet::Russian, "neucha", 9);
        letters.retain(|l| l.ch != 'ж' && l.ch != 'Ю');
        all.add(read(Sheet::Russian, &letters));
        assert_eq!(all.sheets(), [Sheet::Russian, Sheet::Signs]);

        // the letters that were left out, on another copy of the sheet
        let mut rest = written(Sheet::Russian, "neucha", 10);
        rest.retain(|l| l.ch == 'ж' || l.ch == 'Ю' || l.ch == 'о');
        let rest = read(Sheet::Russian, &rest);
        let before = all.font(" Мой почерк ").expect("there are letters enough");
        all.add(rest);
        all.set_taken('щ', 0, false);
        let font = all.font("Мой почерк").expect("there are letters enough");
        assert!(font.has('ж') && font.has('Ю') && !before.has('ж') && !font.has('щ') && before.has('щ'));
        assert_eq!(font.strokes('о'), before.strokes('о'));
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
    fn a_photo_of_ten_megapixels_is_read() {
        let truth = written(Sheet::Russian, "propis", 11);
        let mut page = Sheeted::printed(Sheet::Russian, Print::Colour, 12.0);
        page.write(&truth, 0.5, 0.22);
        let mut camera = Camera::phone((2736, 3648)).turned(1);
        (camera.curl, camera.lens) = (1.0, 0.01);
        let photo = camera.photo(&page);
        let start = std::time::Instant::now();
        let read = read_form(&photo, None).expect("it is read");
        println!("read in {:?}", start.elapsed());
        assert_near(&compared(&read, &truth), 0.25);
    }

    /// Letters written into the squares of a notebook, small ones so high.
    fn in_notebook(sheet: Sheet, font: &str, high: f64, seed: u64) -> Vec<Written> {
        written_at(&in_squares(sheet), 15.0, high, font, seed)
    }

    fn notebook(kind: Notebook, letters: &[Written], seed: u64) -> Sheeted {
        let mut page = Sheeted::squared(kind, seed, 8.0);
        page.write(letters, kind.pen, kind.ink);
        page
    }

    fn read_squared(photo: &Grey) -> Result<SheetRead, HandwritingError> {
        read_sheet(photo, Paper::Squared, None)
    }

    #[test]
    fn a_sheet_of_a_notebook_is_read_back_whichever_way_it_is_turned() {
        for (sheet, font, high, quarters) in
            [(Sheet::Russian, "pangolin", 4.6, 0), (Sheet::Signs, "shantell", 4.8, 1), (Sheet::Latin, "neucha", 4.4, 2)]
        {
            let truth = in_notebook(sheet, font, high, 3);
            let mut camera = Camera::phone(SMALL).turned(quarters);
            (camera.curl, camera.lens) = (0.8, 0.008);
            let read = read_squared(&camera.photo(&notebook(Notebook::of(sheet), &truth, 5))).expect("it is read");
            assert_eq!((read.sheet, read.paper), (sheet, Paper::Squared));
            assert_near(&compared(&read, &truth), 0.35);
        }
    }

    #[test]
    fn dark_lines_pale_ones_and_none_at_all_are_no_letters() {
        for (lines, ink) in [(0.62, 0.25), (0.93, 0.45), (1.0, 0.3)] {
            let sheet = Sheet::Russian;
            let truth = in_notebook(sheet, "caveat", 4.8, 7);
            let kind = Notebook { lines, ink, askew: 0.2, ..Notebook::of(sheet) };
            let read = read_squared(&Camera::phone(SMALL).photo(&notebook(kind, &truth, 8))).expect("it is read");
            assert_near(&compared(&read, &truth), 0.4);
            // squares left empty stay empty
            let some: Vec<Written> = in_notebook(sheet, "caveat", 4.8, 7).into_iter().filter(|l| l.ch < 'п').collect();
            let read = read_squared(&Camera::phone(SMALL).photo(&notebook(kind, &some, 8))).expect("it is read");
            let empty = read.letters.iter().filter(|l| l.state == State::Empty).count();
            assert_eq!(empty, 66 - some.len(), "{lines}");
        }
    }

    #[test]
    fn a_frame_of_another_size_is_counted() {
        let sheet = Sheet::Latin;
        let truth = in_notebook(sheet, "pangolin", 4.6, 9);
        let camera = Camera::phone(SMALL);
        let of = |frame| Notebook { frame, ..Notebook::of(sheet) };
        for frame in [(28, 35), (27, 32)] {
            let read = read_squared(&camera.photo(&notebook(of(frame), &truth, 10))).expect("it is large enough");
            assert_near(&compared(&read, &truth), 0.35);
        }
        let small = read_squared(&camera.photo(&notebook(of((26, 34)), &truth, 10)));
        assert_eq!(small, Err(HandwritingError::SmallFrame { found: (26, 34), needed: (27, 34) }));
    }

    #[test]
    fn what_is_wrong_with_a_squared_sheet_is_told() {
        let sheet = Sheet::Russian;
        let truth = in_notebook(sheet, "pangolin", 4.6, 11);
        let camera = Camera::phone((1200, 1600));
        let page = notebook(Notebook::of(sheet), &truth, 12);
        let none = notebook(Notebook { filled: 0, ..Notebook::of(sheet) }, &truth, 12);
        assert_eq!(read_squared(&camera.photo(&none)), Err(HandwritingError::NoFilledSquare));
        let unframed = notebook(Notebook { pen: 0.01, ink: 1.0, ..Notebook::of(sheet) }, &[], 12);
        assert_eq!(read_squared(&camera.photo(&unframed)), Err(HandwritingError::NoFrame));
        let dark = Camera { bright: 34.0, ..camera.clone() };
        assert_eq!(read_squared(&dark.photo(&page)), Err(HandwritingError::TooDark));
        for blur in [4.5, 12.0] {
            let blurred = Camera { blur, ..camera.clone() };
            assert_eq!(read_squared(&blurred.photo(&page)), Err(HandwritingError::Blurred), "{blur}");
        }
        let far = Camera { corners: camera.corners.map(|(x, y)| (0.25 + 0.5 * x, 0.25 + 0.5 * y)), ..camera.clone() };
        assert_eq!(read_squared(&far.photo(&page)), Err(HandwritingError::TooSmall));
    }

    #[test]
    fn either_paper_is_read_when_the_other_was_expected() {
        let camera = Camera::phone(SMALL);
        let truth = in_notebook(Sheet::Signs, "pangolin", 4.6, 13);
        let photo = camera.photo(&notebook(Notebook::of(Sheet::Signs), &truth, 13));
        let read = read_sheet(&photo, Paper::Form, None).expect("it is read");
        assert_eq!((read.sheet, read.paper), (Sheet::Signs, Paper::Squared));
        let photo = camera.photo(&filled(Sheet::Latin, Print::Colour, &written(Sheet::Latin, "neucha", 4)));
        let read = read_sheet(&photo, Paper::Squared, None).expect("it is read");
        assert_eq!((read.sheet, read.paper), (Sheet::Latin, Paper::Form));
    }
}
