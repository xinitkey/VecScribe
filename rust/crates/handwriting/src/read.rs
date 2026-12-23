//! A photo of a filled sheet -> its letters as pen strokes.

use std::borrow::Cow;

use vecscribe_geometry::{Point, Stroke, in_parallel};
use vecscribe_imaging::Grey;

use crate::find::{Found, find_sheet};
use crate::fit::{Pen, Shot, Views, pen_of};
use crate::form::name;
use crate::frame::{Framed, find_frame};
use crate::hidden::with_hidden;
use crate::ink::{FINER, Ink, Level, Patch, Piece};
use crate::judge::{Seen, has_dots, is_in_parts, judged};
use crate::light::darkness;
use crate::looks::lines_of;
use crate::plane::{Bend, Plane, flattened, sample};
use crate::sheet::{CELL, Cell, MARK, MARKS, PAGE};
use crate::trace::{Xy, joined, length, simplified, smoothed};
use crate::{HandwritingError, Lang, Paper, Room, Sheet, State, area::Area, bend, squared};

/// Pixels to the millimetre of a letter's picture, and of the whole sheet when it is straightened.
pub const PICTURE_PX: f64 = 12.0;

/// The same while the lines of the cells are followed: they are long, so less will do.
const ROUGH_PX: f64 = 5.0;
/// Pixels of the photo for a millimetre of the sheet: with fewer, letters cannot be told apart even by a person.
pub(crate) const LEAST_SCALE: f64 = 1.8;
/// How far a sharp edge may be spread (the deviation of a bell curve), millimetres.
const MOST_BLUR: f64 = 0.42;
/// The same for a line of a pen, which has a width of its own.
const MOST_LINE_BLUR: f64 = 0.46;
/// Half the width of a pen, millimetres.
const PENS: std::ops::RangeInclusive<f64> = 0.1..=0.6;
/// How far the shake of the pixels is smoothed along a stroke, and how far a stroke with fewer points may be off,
/// millimetres.
const SMOOTH: f64 = 0.06;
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
    /// Why the photo shows the letters so badly that some may have been read wrong.
    pub unclear: Option<Unclear>,
}

/// Why a photo shows letters badly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unclear {
    /// They are so small in it, or it is so blurred, that not all their strokes can be told apart.
    Small,
    /// It is so dark or they are so pale that its noise hides their ends.
    Dim,
}

impl SheetRead {
    /// What a person can do about a photo that shows the letters badly.
    #[must_use]
    pub fn advice(&self, lang: Lang) -> Option<&'static str> {
        self.unclear.map(|why| match why {
            Unclear::Small => lang.of(
                "На этом фото буквы мелкие и нечёткие, поэтому часть из них могла прочитаться неточно. Снимите лист ближе и без размытия или напишите буквы крупнее.",
                "The letters are small and not sharp in this photo, so some of them may have been read badly. Take the picture from nearer and keep it sharp, or write larger letters.",
            ),
            Unclear::Dim => lang.of(
                "На этом фото буквы бледные, а света мало, поэтому часть из них могла прочитаться неточно. Снимите лист при хорошем свете или обведите буквы тёмной ручкой.",
                "The letters are pale in this photo and there is little light, so some of them may have been read badly. Take the picture in good light, or go over the letters with a dark pen.",
            ),
        })
    }
}

/// Reads a photo of a filled sheet, whichever way it is turned. The other kind of paper is tried too when there is no
/// sheet of this kind in the photo.
///
/// # Errors
///
/// When the sheet cannot be found or read in the photo, and when it is another one than `wanted`.
pub fn read_sheet(photo: &Grey, paper: Paper, wanted: Option<Sheet>) -> Result<SheetRead, HandwritingError> {
    read_with(photo, paper, wanted, Lines::Fitted)
}

/// How the lines of the letters are made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lines {
    /// Moved until their drawing looks like the photo.
    Fitted,
    /// As the middle of the ink goes: enough for tests of what is where on the sheet, and many times quicker.
    #[cfg(test)]
    Followed,
}

fn read_with(photo: &Grey, paper: Paper, wanted: Option<Sheet>, lines: Lines) -> Result<SheetRead, HandwritingError> {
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
    let of = |areas: Vec<Area>| -> Vec<Patch> { areas.into_iter().map(|area| Patch::of(&dark, PICTURE_PX, area)).collect() };
    let (patches, level) = match frame {
        None => {
            let patches = of(sheet.cells().iter().map(Area::of_form).collect());
            let level = Level::of(&patches);
            (patches, level)
        }
        Some(squares) => {
            let (areas, level) = squared::areas(sheet, squares, &dark, PICTURE_PX);
            (of(areas), level)
        }
    };
    let (mut letters, unclear) = match level {
        None => (patches.iter().map(empty).collect(), None),
        Some(level) => letters(&patches, level, lines),
    };
    if let (None, Some(level)) = (frame, level) {
        let cut = letters.iter_mut().zip(sheet.cells()).filter(|(_, cell)| goes_on_above(&dark, cell, level));
        cut.filter(|(letter, _)| letter.state.usable()).for_each(|(letter, _)| letter.state = State::TouchesEdge);
    }
    Ok(SheetRead { sheet, paper, letters, unclear })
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

/// Whether a letter of the form goes on in the strip over its place, where its sample is printed.
fn goes_on_above(dark: &Grey, cell: &Cell, level: Level) -> bool {
    /// Where the sample ends, and how much around it can still be of a line, millimetres.
    const SAMPLE: f64 = 5.2;
    const SIDE: f64 = 0.7;
    /// Less ink than this is dust, square millimetres.
    const LEAST: f64 = 0.35;
    if name(cell.ch, Lang::En).is_some() {
        return false;
    }
    let to = |mm: f64| (mm * PICTURE_PX) as usize;
    let rows = to(cell.y + SIDE)..to(cell.top() - SIDE);
    let columns = to(cell.x + SAMPLE)..to(cell.x + CELL.0 - SIDE);
    let inked = rows.map(|y| dark.row(y)[columns.clone()].iter().filter(|&&v| f64::from(v) > 0.6 * level.ink).count());
    inked.sum::<usize>() as f64 > LEAST * PICTURE_PX * PICTURE_PX
}

fn empty(patch: &Patch) -> Letter {
    let Area { ch, room, .. } = *patch.area();
    Letter { ch, state: State::Empty, strokes: Vec::new(), room, picture: patch.picture() }
}

/// The letters, and why the photo shows them badly if it does.
fn letters(patches: &[Patch], level: Level, lines: Lines) -> (Vec<Letter>, Option<Unclear>) {
    /// Strokes run into each other when a small letter is only so many times as high as they are wide in the photo.
    const CLEAR: f64 = 2.7;
    /// From so much noise on, of the darkness of a stroke, ten times as many letters are read badly.
    const DIM: f64 = 0.055;
    let inks = in_parallel(patches.len(), |i| patches[i].ink(level));
    // one pen wrote all of it
    let mut halves: Vec<f64> = inks.iter().flat_map(|ink| &ink.pieces).flat_map(|p| p.skeleton.halves()).collect();
    halves.sort_by(f64::total_cmp);
    let px = PICTURE_PX * FINER as f64;
    let pen = halves.get(halves.len() / 2).map_or(0.25, |h| h / px).clamp(*PENS.start(), *PENS.end()) * px;
    let Followed { written, pen: seen_pen, noise } = followed(patches, &inks, level, pen, lines);
    let seen: Vec<Seen<'_>> = patches
        .iter()
        .zip(&written)
        .zip(&inks)
        .map(|((patch, (strokes, cut)), ink)| {
            let area: f64 = ink.pieces.iter().filter(|p| !p.foreign).map(|p| p.area).sum();
            Seen { ch: patch.area().ch, strokes, cut: *cut, line: area / (2.0 * pen * px), ink: ink.level / level.ink }
        })
        .collect();
    let (states, high) = judged(&seen);
    let unclear = if high * PICTURE_PX < CLEAR * 2.0 * (seen_pen.half + seen_pen.blur) {
        Some(Unclear::Small)
    } else {
        (noise > DIM).then_some(Unclear::Dim)
    };
    let parts = patches.iter().zip(written.into_iter().zip(states));
    (parts.map(|(patch, ((strokes, _), state))| Letter { state, strokes, ..empty(patch) }).collect(), unclear)
}

/// What was made of the ink of a sheet.
struct Followed {
    /// The strokes in each patch, and whether the letter goes on beyond its sides.
    written: Vec<(Vec<Stroke>, bool)>,
    /// The pen as the photo shows it.
    pen: Pen,
    /// The noise of the photo, of the darkness of a stroke.
    noise: f64,
}

/// The strokes of the ink in each patch.
fn followed(patches: &[Patch], inks: &[Ink], level: Level, pen: f64, how: Lines) -> Followed {
    /// What else is tried for the edge of the ink: strokes that nearly touch stay apart, or pale ones hang together.
    const EDGES: [f64; 3] = [0.65, 0.8, 0.36];
    /// The deviation of the blur in a usual photo, millimetres.
    const BLUR: f64 = 0.16;
    /// With so much noise, of the darkness of a stroke, a photo can be believed by half.
    const NOISY: f64 = 0.07;
    let models = lines_of(&patches.iter().map(|p| p.area().ch).collect::<Vec<char>>());
    let coarse = |lines: Vec<Vec<Xy>>| -> Vec<Vec<Xy>> {
        let to = |v: f64| (v + 0.5) / FINER as f64 - 0.5;
        lines.into_iter().map(|l| l.into_iter().map(|(x, y)| (to(x), to(y))).collect()).collect()
    };
    let rough = in_parallel(patches.len(), |i| {
        let mut rough = Rough::of(&patches[i], level, &inks[i], pen);
        let shot = patches[i].shot(level, &inks[i], &rough.is_line);
        rough.add_pale_dots(&patches[i], level, pen);
        (rough, shot)
    });
    let some: Vec<(Shot, Vec<Vec<Xy>>)> = rough
        .iter()
        .filter(|(r, _)| !r.lines.is_empty())
        .map(|(r, shot)| (shot.clone(), shot.inside(&coarse(r.lines.clone()))))
        .collect();
    let pen_seen = pen_of(&some, Pen { half: pen / FINER as f64, blur: BLUR * PICTURE_PX });
    // in a dim photo of thin strokes the noise is nearly as dark as they are
    let noise = level.noise / (level.ink * f64::from(pen_seen.peak()));
    let sure = 1.0 / (1.0 + (noise / NOISY).powi(4));
    let written = in_parallel(patches.len(), |i| {
        let (rough, shot) = &rough[i];
        let mut starts = vec![shot.inside(&coarse(rough.lines.clone()))];
        if how != Lines::Fitted {
            let lines = shot.outside(&starts[0]);
            return (written_strokes(patches[i].area(), lines, &rough.marks, pen_seen.half), rough.cut);
        }
        if !rough.lines.is_empty() {
            for share in EDGES {
                let lines = shot.inside(&coarse(Rough::of(&patches[i], level, &patches[i].ink_from(level, share), pen).lines));
                if !starts.contains(&lines) {
                    starts.push(lines);
                }
            }
        }
        let fit = Views::of(&shot.believed(sure), pen_seen).fitted(&starts, &models[i]);
        let lines = fit.map_or_else(Vec::new, |f| shot.outside(&f.lines));
        let lines = with_hidden(lines, &models[i], &patches[i].hiding(level), PICTURE_PX);
        (written_strokes(patches[i].area(), lines, &rough.marks, pen_seen.half), rough.cut)
    });
    Followed { written, pen: pen_seen, noise }
}

/// Signs and letters some of whose ink are dots.
const DOTTED: &str = ".,:;!?÷…·ijёЁйЙ";

/// What the skeleton says about the ink in a cell.
struct Rough {
    /// In fine pixels, as the marks.
    lines: Vec<Vec<Xy>>,
    /// Dots, and rings that are too small to be followed.
    marks: Vec<Vec<Xy>>,
    /// Whether the letter goes on beyond the sides of its cell.
    cut: bool,
    /// Which of the pieces of ink are lines of the letter.
    is_line: Vec<bool>,
}

impl Rough {
    fn of(patch: &Patch, level: Level, ink: &Ink, pen: f64) -> Self {
        let area = patch.area();
        let px = PICTURE_PX * FINER as f64;
        let wide = 2.0 * pen;
        let size = |p: &Piece| p.width.max(p.height);
        let own = || ink.pieces.iter().filter(|p| !p.foreign);
        let all: f64 = own().map(|p| p.area).sum();
        let largest = own().map(size).fold(0.0, f64::max);
        // a tail of a neighbour comes in from beyond the side and is not most of what is there, if it is not known whose it is
        let tail = |p: &Piece| p.enters.is_some_and(|depth| depth < 2.0 * px || p.area < 0.3 * all);
        // the dots over a capital letter can be as high as the side
        let over = |p: &Piece| has_dots(area.ch) && area.ch.is_alphabetic() && p.at.1 < area.sides[1] * px;
        let foreign = |p: &Piece| p.foreign || area.owners.is_none() && tail(p) && !over(p);
        // a hair of a line of the paper is thinner than any stroke
        let hair = |p: &Piece| p.area < 0.45 * wide * size(p);
        let over_letter =
            own().filter(|p| !foreign(p) && !hair(p) && size(p) < 0.5 * largest && p.area > 0.12 * wide * wide).count();
        let mut out = Self { lines: Vec::new(), marks: Vec::new(), cut: false, is_line: vec![false; ink.pieces.len()] };
        for (piece, is_line) in ink.pieces.iter().zip(&mut out.is_line) {
            let least = if has_dots(area.ch) { 0.12 } else { 0.3 };
            if piece.area <= least * wide * wide || hair(piece) || foreign(piece) || patch.left_of_line(level, piece) {
                continue;
            }
            let small = size(piece) <= 1.9 * wide;
            if small && largest > 4.0 * wide && !has_dots(area.ch) {
                continue;
            }
            out.cut |= piece.enters.is_some();
            // a dot that was filled in; of a letter only something beside its lines can be one, for with a thick pen
            // a little letter is as round and as dark
            let ring = "°%№".contains(area.ch);
            let beside = DOTTED.contains(area.ch) && (!area.ch.is_alphanumeric() || size(piece) < 0.5 * largest);
            let round = piece.area > 0.6 * piece.width * piece.height
                && piece.width.max(piece.height) < 1.6 * piece.width.min(piece.height);
            let middle = (piece.at.0 + 2.0 + piece.width / 2.0, piece.at.1 + 2.0 + piece.height / 2.0);
            if ring && round && size(piece) < 4.5 * wide {
                // the photo has filled a little ring
                let half = ((piece.width + piece.height) / 4.0 - 0.6 * pen).max(0.5 * pen);
                let round = (0..=16).map(|i| f64::from(i % 16) / 16.0 * std::f64::consts::TAU);
                out.marks.push(round.map(|a| (middle.0 + half * a.cos(), middle.1 + half * a.sin())).collect());
                continue;
            }
            if small && (beside || largest > 1.9 * wide) || beside && round && size(piece) < 4.5 * wide {
                let apart = (piece.width - piece.height.max(wide)) / 2.0;
                // a little stroke in place of a dot stays what it is
                let ticks = piece.skeleton.strokes(pen);
                match area.ch {
                    // what is over this letter is a line, however short
                    'й' | 'Й' => {
                        let half = apart.max(0.3 * wide);
                        out.lines.push(vec![(middle.0 - half, middle.1), (middle.0 + half, middle.1)]);
                        *is_line = true;
                    }
                    // two dots that have run into one another
                    'ё' | 'Ё' if apart > 0.15 * wide && over_letter == 1 => {
                        let half = apart + 0.2 * wide;
                        out.marks.extend([-half, half].map(|by| vec![(middle.0 + by, middle.1)]));
                    }
                    _ if !round
                        && let [tick] = &ticks[..]
                        && length(tick) > 0.4 * wide =>
                    {
                        out.lines.push(tick.iter().map(|(x, y)| (x + piece.at.0, y + piece.at.1)).collect());
                        *is_line = true;
                    }
                    _ => out.marks.push(vec![middle]),
                }
                continue;
            }
            let found = piece.skeleton.strokes(pen);
            if found.is_empty() {
                out.marks.push(vec![middle]);
                continue;
            }
            *is_line = true;
            out.lines.extend(found.into_iter().map(|s| s.into_iter().map(|(x, y)| (x + piece.at.0, y + piece.at.1)).collect()));
        }
        out.lines = joined(out.lines, 0.7 * px, |p| ink.faint(p));
        out
    }

    /// Looks for the dots of a letter in paler ink when none are seen: a dot on a line of the paper is hardly darker than it.
    fn add_pale_dots(&mut self, patch: &Patch, level: Level, pen: f64) {
        const PALER: [f64; 2] = [0.36, 0.25];
        let ch = patch.area().ch;
        let wanted = if "ёЁ÷:".contains(ch) { 2 } else { 1 };
        // this one is written in several strokes
        let few = self.lines.len() == 1 || ch == 'Ё' && !self.lines.is_empty();
        if self.marks.len() >= wanted || !(self.lines.is_empty() && DOTTED.contains(ch) || few && is_in_parts(ch)) {
            return;
        }
        let top = |line: &[Xy]| line.iter().map(|p| p.1).fold(f64::INFINITY, f64::min);
        let body = self.lines.iter().max_by(|a, b| length(a).total_cmp(&length(b))).map_or(0.0, |line| top(line));
        if self.lines.iter().any(|line| line.iter().all(|p| p.1 < body - pen)) {
            // its dots are little strokes
            return;
        }
        let line = self.lines.concat();
        let ends = |of: fn(&Xy) -> f64| {
            let all = || line.iter().map(of);
            (all().fold(f64::INFINITY, f64::min), all().fold(f64::NEG_INFINITY, f64::max))
        };
        let ((left, right), (top, bottom)) = (ends(|p| p.0), ends(|p| p.1));
        let reach = 0.6 * (bottom - top) + 4.0 * pen;
        let beside = |&(x, y): &Xy| {
            if line.is_empty() {
                return true;
            }
            let off = line.iter().map(|p| (p.0 - x).hypot(p.1 - y)).fold(f64::INFINITY, f64::min);
            (left - 3.0 * pen..right + 3.0 * pen).contains(&x)
                && (top - reach..bottom + reach).contains(&y)
                && !(top..bottom).contains(&y)
                && off > 2.0 * pen
        };
        for share in PALER {
            let paler = Self::of(patch, level, &patch.ink_from(level, share), pen);
            let found: Vec<Vec<Xy>> = paler.marks.into_iter().filter(|m| m.iter().all(&beside)).collect();
            if found.len() > self.marks.len() {
                self.marks = found;
            }
            if self.marks.len() >= wanted {
                return;
            }
        }
        // the other dot of this letter has run into the one that is seen, or cannot be told from the paper
        if let ('ё' | 'Ё', [mark]) = (ch, &self.marks[..])
            && let &[(x, y)] = &mark[..]
            && !line.is_empty()
        {
            let off = x - (left + right) / 2.0;
            let both = if off.abs() > 1.5 * pen { [x, x - 2.0 * off] } else { [x - 1.5 * pen, x + 1.5 * pen] };
            self.marks = both.map(|x| vec![(x, y)]).to_vec();
        }
    }
}

/// The strokes of a letter, millimetres, from lines in pixels and marks in fine ones.
fn written_strokes(area: &Area, lines: Vec<Vec<Xy>>, marks: &[Vec<Xy>], half: f64) -> Vec<Stroke> {
    // the middle of the first pixel is half a pixel from the side
    let on_paper = |(x, y): Xy, px: f64| Point::new((x + 0.5) / px - area.left, (y + 0.5) / px - area.line);
    // what is too short to be a line is a dot where there can be one, and no other line beside it
    let far = |i: usize, p: Xy| {
        lines.iter().enumerate().all(|(j, l)| i == j || l.iter().all(|q| (q.0 - p.0).hypot(q.1 - p.1) > 2.5 * half))
    };
    let dots = lines
        .iter()
        .enumerate()
        .filter(|(i, l)| !l.is_empty() && length(l) <= 1.2 * half && DOTTED.contains(area.ch) && far(*i, l[l.len() / 2]));
    let dots: Vec<Stroke> = dots.map(|(_, l)| vec![on_paper(l[l.len() / 2], PICTURE_PX)]).collect();
    let mut out: Vec<Stroke> = lines
        .iter()
        .filter(|s| length(s) > 1.2 * half)
        .map(|s| simplified(&as_written(smoothed(s, SMOOTH * PICTURE_PX)), OFF * PICTURE_PX))
        .map(|s| s.into_iter().map(|p| on_paper(p, PICTURE_PX)).collect())
        .chain(marks.iter().map(|m| m.iter().map(|&p| on_paper(p, PICTURE_PX * FINER as f64)).collect()))
        .chain(dots)
        .collect();
    in_order(&mut out);
    out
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
    use crate::simulated::{
        Camera, Nearness, Notebook, Print, Sheeted, Written, compared, in_rows, in_squares, written, written_at,
    };
    use crate::trace::{evenly, far, minus};
    use crate::{Corner, Doubt, Handwriting};

    /// Fewer pixels than a phone takes, to be quick.
    const SMALL: (usize, usize) = (1350, 1800);

    fn read_form(photo: &Grey, wanted: Option<Sheet>) -> Result<SheetRead, HandwritingError> {
        read_sheet(photo, Paper::Form, wanted)
    }

    /// Where the letters are, read without fitting their lines to the photo.
    fn found(photo: &Grey, paper: Paper, wanted: Option<Sheet>) -> Result<SheetRead, HandwritingError> {
        read_with(photo, paper, wanted, Lines::Followed)
    }

    fn filled(sheet: Sheet, paper: Print, letters: &[Written]) -> Sheeted {
        let mut page = Sheeted::printed(sheet, paper, 8.0);
        page.write(letters, 0.55, 0.22);
        page
    }

    /// Nearly all letters are found; of nearly all of them every part of the true line was read, and nothing was read
    /// that is not there, to within `off` millimetres.
    fn assert_near(near: &Nearness, off: f64) {
        assert!(near.found * 100 >= near.written * 97, "{} of {} letters without {:?}", near.found, near.written, near.lost);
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
            let photo = Camera::phone(SMALL).turned(quarters).photo(&page);
            let read = found(&photo, Paper::Form, Some(Sheet::Latin)).expect("it is read");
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
        let far = Camera { corners: good.corners.map(|(x, y)| (0.3 + 0.38 * x, 0.3 + 0.38 * y)), ..good.clone() };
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
            Written { ch, strokes: vec![points.iter().map(place).collect()], stands: 0.0 }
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
            let read = found(&Camera::phone(SMALL).photo(&notebook(kind, &some, 8)), Paper::Squared, None).expect("it is read");
            let empty = read.letters.iter().filter(|l| l.state == State::Empty).count();
            assert_eq!(empty, 66 - some.len(), "{lines}");
        }
    }

    /// Of nearly all letters the line was found where it is.
    fn assert_on_lines(near: &Nearness, off: f64) {
        let bad: Vec<_> = near.lines.iter().filter(|l| l.1.abs() > off).collect();
        assert!(bad.len() * 100 <= near.lines.len() * 6, "{bad:?}");
    }

    /// Rows two lines apart, capitals three, as hardly anybody counts the squares.
    const CLOSE: [f64; 8] = [5.0, 7.0, 9.0, 11.0, 15.0, 18.0, 21.0, 24.0];

    #[test]
    fn rows_are_found_wherever_they_are_written() {
        let sheet = Sheet::Russian;
        for (rows, rise, font, high) in [
            (CLOSE, 2.5, "pangolin", 3.2),
            (CLOSE, -2.0, "neucha", 2.8),
            ([4.0, 7.0, 10.0, 13.0, 16.0, 19.0, 22.0, 25.0], 0.0, "shantell", 4.0),
        ] {
            let truth = written_at(&in_rows(sheet, &rows, rise), 15.0, high, font, 21);
            let read = found(&Camera::phone(SMALL).photo(&notebook(Notebook::of(sheet), &truth, 22)), Paper::Squared, None)
                .expect("it is read");
            let near = compared(&read, &truth);
            assert_near(&near, 0.4);
            assert_on_lines(&near, 1.0);
        }
    }

    #[test]
    fn a_sheet_bent_and_seen_from_the_side_among_other_things_is_read() {
        let sheet = Sheet::Russian;
        let truth = written_at(&in_rows(sheet, &CLOSE, 1.0), 15.0, 3.6, "pangolin", 23);
        let page = notebook(Notebook { lines: 0.86, ..Notebook::of(sheet) }, &truth, 24);
        let camera = Camera {
            corners: [(0.11, 0.13), (0.86, 0.1), (0.97, 0.88), (0.02, 0.9)],
            curl: 2.5,
            bright: 150.0,
            among: true,
            ..Camera::phone((1200, 1600))
        };
        let read = read_squared(&camera.photo(&page)).expect("it is read");
        let near = compared(&read, &truth);
        assert_near(&near, 0.45);
        assert_on_lines(&near, 1.0);
    }

    /// How far the ways of the pen are askew, in degrees, where a letter read runs along one that was written.
    fn askew(read: &[Stroke], truth: &[Stroke]) -> Option<f64> {
        const HALF_TURN: f64 = std::f64::consts::PI;
        let middle = |strokes: &[Stroke]| {
            let middle = |of: fn(&Point) -> f64| {
                let all = || strokes.iter().flatten().map(of);
                (all().fold(f64::INFINITY, f64::min) + all().fold(f64::NEG_INFINITY, f64::max)) / 2.0
            };
            (middle(|p| p.x), middle(|p| p.y))
        };
        let ways = |strokes: &[Stroke], by: Xy| -> Vec<(Xy, f64)> {
            let steps = strokes.iter().map(|s| evenly(&s.iter().map(|p| (p.x + by.0, p.y + by.1)).collect::<Vec<_>>(), 0.1));
            let along = |w: &[Xy]| (w[2], minus(w[4], w[0]));
            steps.flat_map(|s| s.windows(5).map(along).map(|(at, way)| (at, way.1.atan2(way.0))).collect::<Vec<_>>()).collect()
        };
        let theirs = ways(truth, (0.0, 0.0));
        let off: Vec<f64> = ways(read, minus(middle(truth), middle(read)))
            .into_iter()
            .filter_map(|(at, way)| {
                let near = theirs.iter().filter(|(p, _)| far(*p, at) < 0.25);
                // a stroke may have been drawn from either end
                near.map(|(_, w)| (w - way).rem_euclid(HALF_TURN)).map(|d| d.min(HALF_TURN - d)).min_by(f64::total_cmp)
            })
            .collect();
        let squares: f64 = off.iter().map(|d| d.to_degrees().powi(2)).sum();
        (!off.is_empty()).then(|| (squares / off.len() as f64).sqrt())
    }

    #[test]
    fn letters_have_the_shape_that_was_written() {
        // small letters, as a messenger sends the photo, and noise
        for (font, height, seed) in [("neucha", 2.6, 300), ("caveat", 3.0, 302)] {
            let sheet = Sheet::Russian;
            let truth = written_at(&in_squares(sheet), 15.0, height, font, seed);
            let page = notebook(Notebook { lines: 0.8, ..Notebook::of(sheet) }, &truth, seed + 100);
            let photo = Camera { noise: 4.0, ..Camera::phone((960, 1280)) }.photo(&page);
            let read = read_squared(&photo).expect("a sheet is there");
            let near = compared(&read, &truth);
            assert!(near.lost.is_empty(), "{font}: {:?} are lost", near.lost);
            let mean = |far: &[(char, f64)]| far.iter().map(|(_, d)| d).sum::<f64>() / far.len() as f64;
            assert!(
                mean(&near.missed) < 0.09 && mean(&near.added) < 0.08,
                "{font}: {} {}",
                mean(&near.missed),
                mean(&near.added)
            );
            let worst: Vec<_> = near.missed.iter().chain(&near.added).filter(|(_, d)| *d > 0.4).collect();
            assert!(worst.is_empty(), "{font}: {worst:?}");
            let askew: Vec<f64> =
                truth.iter().filter_map(|t| askew(&read.letters.iter().find(|l| l.ch == t.ch)?.strokes, &t.strokes)).collect();
            let askew = askew.iter().sum::<f64>() / askew.len() as f64;
            assert!(askew < 6.0, "{font}: {askew} degrees askew");
        }
    }

    #[test]
    fn rows_that_are_missing_do_not_move_the_others() {
        let sheet = Sheet::Russian;
        let whole = written_at(&in_rows(sheet, &CLOSE, 1.0), 15.0, 3.4, "pangolin", 25);
        let camera = Camera::phone(SMALL);
        let small = |l: &Written| l.ch.is_lowercase();
        let some = |l: &Written| "абвгдеёжзАБВИЙКЛМНОПР".contains(l.ch);
        let few = |l: &Written| !"арсъАРСЪ".contains(l.ch);
        for (what, kept) in
            [("small", &small as &dyn Fn(&Written) -> bool), ("capitals", &|l| !small(l)), ("some", &some), ("few", &few)]
        {
            let truth: Vec<Written> = whole.iter().filter(|l| kept(l)).cloned().collect();
            let read =
                found(&camera.photo(&notebook(Notebook::of(sheet), &truth, 26)), Paper::Squared, None).expect("it is read");
            for letter in &read.letters {
                let written = truth.iter().any(|l| l.ch == letter.ch);
                assert_eq!(letter.state != State::Empty, written, "{what}: {}", letter.ch);
            }
            assert_near(&compared(&read, &truth), 0.4);
        }
    }

    #[test]
    fn a_frame_of_another_size_is_counted() {
        let sheet = Sheet::Latin;
        let truth = in_notebook(sheet, "pangolin", 4.6, 9);
        let camera = Camera::phone(SMALL);
        let of = |frame| Notebook { frame, ..Notebook::of(sheet) };
        for frame in [(28, 35), (27, 32)] {
            let read = found(&camera.photo(&notebook(of(frame), &truth, 10)), Paper::Squared, None).expect("it is large enough");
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
        let far = Camera { corners: camera.corners.map(|(x, y)| (0.3 + 0.3 * x, 0.3 + 0.3 * y)), ..camera.clone() };
        assert_eq!(read_squared(&far.photo(&page)), Err(HandwritingError::TooSmall));
    }

    #[test]
    fn either_paper_is_read_when_the_other_was_expected() {
        let camera = Camera::phone(SMALL);
        let truth = in_notebook(Sheet::Signs, "pangolin", 4.6, 13);
        let photo = camera.photo(&notebook(Notebook::of(Sheet::Signs), &truth, 13));
        let read = found(&photo, Paper::Form, None).expect("it is read");
        assert_eq!((read.sheet, read.paper), (Sheet::Signs, Paper::Squared));
        let photo = camera.photo(&filled(Sheet::Latin, Print::Colour, &written(Sheet::Latin, "neucha", 4)));
        let read = found(&photo, Paper::Squared, None).expect("it is read");
        assert_eq!((read.sheet, read.paper), (Sheet::Latin, Paper::Form));
    }
}
