//! An ordinary sheet of a squared notebook instead of the form: a frame drawn along its lines, a filled square or two in
//! the corner to tell which sheet it is, and letters written three squares apart.

use vecscribe_geometry::in_parallel;
use vecscribe_imaging::Grey;

use crate::area::{Area, Owners, Room};
use crate::bend::{across, mean};
use crate::ink::{Level, Patch};
use crate::rows::{self, Bounds, Written};
use crate::{Sheet, sheet};

/// A square of the paper, millimetres.
pub(crate) const SQUARE: f64 = 5.0;
/// Squares within the frame, across and down.
pub(crate) const FRAME: (usize, usize) = (27, 34);
/// Squares a letter has, across and down; it stands on the line under the third.
pub(crate) const LETTER: (usize, usize) = (3, 4);
const STANDS: usize = 3;
/// Squares from the top of the frame to the first row of letters: the filled ones are there.
pub(crate) const FIRST: usize = 2;
/// Around the frame on a straightened sheet, millimetres.
pub(crate) const MARGIN: f64 = 4.0;
/// Half a square.
const HALF: f64 = SQUARE / 2.0;
/// Around the filled squares nothing is taken for a letter, millimetres.
const BESIDE_FILLED: f64 = 1.5;
/// The least of the usual ink that is still taken for writing.
const FAINT: f64 = 0.35;
/// How far from its place the frame may be drawn.
const ASKEW: f64 = 1.3;

/// Squares within a frame, across and down.
pub(crate) type Squares = (usize, usize);

/// Where the squares of a letter begin, counted within the frame, for every letter of a sheet.
pub(crate) fn places(sheet: Sheet) -> impl Iterator<Item = (char, Squares)> {
    let rows = sheet.rows().into_iter().enumerate();
    let places = rows.flat_map(|(row, n)| (0..n).map(move |column| (column * LETTER.0, FIRST + row * LETTER.1)));
    sheet.characters().chars().collect::<Vec<_>>().into_iter().zip(places)
}

/// The squares a sheet needs within its frame.
pub(crate) fn needed(sheet: Sheet) -> Squares {
    (sheet::COLUMNS * LETTER.0, FIRST + sheet.rows().len() * LETTER.1)
}

/// The straightened sheet with the frame and what is around it, millimetres.
pub(crate) fn page((across, down): Squares) -> (f64, f64) {
    (across as f64 * SQUARE + 2.0 * MARGIN, down as f64 * SQUARE + 2.0 * MARGIN)
}

/// The top left corner of a square on the straightened sheet.
pub(crate) fn at(column: usize, row: usize) -> (f64, f64) {
    (MARGIN + column as f64 * SQUARE, MARGIN + row as f64 * SQUARE)
}

/// The corners of the frame, clockwise from the top left one.
pub(crate) fn corners((across, down): Squares) -> [(f64, f64); 4] {
    [at(0, 0), at(across, 0), at(across, down), at(0, down)]
}

/// Where the letters of a sheet usually are: the line the row stands on.
pub(crate) fn usual_line(row: usize) -> f64 {
    at(0, FIRST + row * LETTER.1 + STANDS).1
}

/// Where the letters of a sheet are, and how dark its ink is; none when it is empty.
pub(crate) fn areas(sheet: Sheet, frame: Squares, dark: &Grey, px: f64) -> (Vec<Area>, Option<Level>) {
    let (clear, level) = cleared(sheet, frame, dark, px);
    let limit = level.map_or(f64::INFINITY, |level| FAINT * level.ink);
    let Written { places, owners } = rows::written(sheet, &clear, limit, px);
    let (across, above) = (LETTER.0 as f64 * SQUARE, STANDS as f64 * SQUARE);
    let room = Room { across, above, below: LETTER.1 as f64 * SQUARE - above };
    let areas = places.iter().enumerate().map(|(i, place)| {
        let here = Bounds { left: place.x - 1.0, top: place.line - SQUARE, right: place.x + 1.0, bottom: place.line };
        let Part { x, y, width, height, level, upright, sides } = Part::around(place.ink.unwrap_or(here), frame, dark, px);
        let cut = |mm: f64| (mm * px).round() as usize;
        let map = owners.cropped(cut(x), cut(y), cut(width), cut(height));
        Area {
            ch: place.ch,
            x,
            y,
            width,
            height,
            left: place.x - across / 2.0 - x,
            line: place.line - y,
            room,
            level,
            upright,
            sides,
            owners: Some(Owners { own: i as u8 + 1, map }),
        }
    });
    (areas.collect(), level)
}

/// The straightened sheet without the lines of the paper, the frame and the filled squares, and how dark its ink is.
fn cleared(sheet: Sheet, frame: Squares, dark: &Grey, px: f64) -> (Grey, Option<Level>) {
    /// Squares of a part that is cleared at once.
    const PART: Squares = (3, 4);
    let of = |(column, row): Squares| {
        let (left, top) = (column.min(frame.0 - PART.0), row.min(frame.1 - PART.1));
        let part = Part::of((left, top), (left + PART.0, top + PART.1), frame, dark, px);
        let Part { x, y, width, height, level, upright, sides } = part;
        let room = Room { across: width, above: height, below: 0.0 };
        Area { ch: ' ', x, y, width, height, left: 0.0, line: height, room, level, upright, sides, owners: None }
    };
    let parts = (0..frame.1).step_by(PART.1).flat_map(|row| (0..frame.0).step_by(PART.0).map(move |column| (column, row)));
    let patches: Vec<Patch> = parts.map(|part| Patch::of(dark, px, of(part))).collect();
    // the filled squares are in the first part, and darker than writing
    let level = Level::of(&patches[1..]);
    let (width, height) = (dark.width(), dark.height());
    let mut out = vec![0; width * height];
    if let Some(level) = level {
        for clear in in_parallel(patches.len(), |i| patches[i].cleared(level)).iter().zip(&patches) {
            let (clear, area) = (clear.0, clear.1.area());
            let (left, top) = ((area.x * px).round() as usize, (area.y * px).round() as usize);
            for y in 0..clear.height().min(height - top) {
                let from = (top + y) * width + left;
                out[from..from + clear.width()].copy_from_slice(clear.row(y));
            }
        }
    }
    let filled = at(usize::from(sheet.number()), 1);
    let (right, bottom) = (((filled.0 + BESIDE_FILLED) * px) as usize, ((filled.1 + BESIDE_FILLED) * px) as usize);
    (0..bottom).for_each(|y| out[y * width..y * width + right].fill(0));
    (Grey::new(width, height, out), level)
}

/// A part of the straightened sheet from the middle of a square to the middle of another, millimetres.
struct Part {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// The lines of the paper in it, from its top and from its left side.
    level: Vec<f64>,
    upright: Vec<f64>,
    /// How far the frame reaches into it.
    sides: [f64; 4],
}

impl Part {
    /// With these lines of the paper in it, counted from the top left corner of the frame, and half a square around them.
    fn of(first: Squares, last: Squares, frame: Squares, dark: &Grey, px: f64) -> Self {
        let ((left, top), (right, bottom)) = (at(first.0, first.1), at(last.0, last.1));
        let on_frame = [first.0 == 0, first.1 == 0, last.0 == frame.0, last.1 == frame.1];
        let ends = [
            ((left, top), (left, bottom)),
            ((left, top), (right, top)),
            ((right, top), (right, bottom)),
            ((left, bottom), (right, bottom)),
        ];
        let clear = |lines: usize, first: usize, last: usize| {
            let within = (0..=lines).filter(move |&i| !(i == 0 && on_frame[first] || i == lines && on_frame[last]));
            within.map(|i| HALF + i as f64 * SQUARE).collect()
        };
        Self {
            x: left - HALF,
            y: top - HALF,
            width: right - left + SQUARE,
            height: bottom - top + SQUARE,
            level: clear(last.1 - first.1, 1, 3),
            upright: clear(last.0 - first.0, 0, 2),
            sides: std::array::from_fn(|i| if on_frame[i] { HALF + reach(dark, px, ends[i], i) } else { 0.0 }),
        }
    }

    /// The least one that some ink fits into with paper around it, and with enough of the lines to see them beside it.
    fn around(ink: Bounds, frame: Squares, dark: &Grey, px: f64) -> Self {
        /// Around the ink, millimetres.
        const PAPER: f64 = 1.5;
        let lines = |from: f64, to: f64, most: usize| {
            let first = ((from - PAPER - MARGIN) / SQUARE + 0.5).floor().clamp(0.0, (most - 2) as f64) as usize;
            let last = ((to + PAPER - MARGIN) / SQUARE - 0.5).ceil().clamp(0.0, most as f64) as usize;
            // letters written wide leave little of a line to be seen
            let first = if last < first + 3 { first.min(most - 3) } else { first };
            (first, last.max(first + 3))
        };
        let (left, right) = lines(ink.left, ink.right, frame.0);
        let (top, bottom) = lines(ink.top, ink.bottom, frame.1);
        Self::of((left, top), (right, bottom), frame, dark, px)
    }
}

/// How far the line of the frame reaches into the squares at its left side, top, right side or bottom.
fn reach(dark: &Grey, px: f64, (from, to): ((f64, f64), (f64, f64)), side: usize) -> f64 {
    let inwards = if side < 2 { 1.0 } else { -1.0 };
    let steps = (ASKEW * px) as i32;
    let seen: Vec<(f64, f64)> = (-steps..=steps)
        .map(|i| {
            let by = f64::from(i) / px;
            let (from, to) = across(from, to, by * inwards);
            (by, mean(dark, px, from, to))
        })
        .collect();
    let most = seen.iter().map(|s| s.1).fold(0.0, f64::max);
    if most < 25.0 {
        return 0.2; // it is not there
    }
    let last = seen.iter().rfind(|s| s.1 > 0.4 * most).map_or(0.0, |s| s.0);
    last + 0.25
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sheet_fits_into_the_frame() {
        for sheet in Sheet::ALL {
            let (across, down) = needed(sheet);
            assert!(across <= FRAME.0 && down <= FRAME.1, "{sheet:?}: {across} {down}");
            let places: Vec<_> = places(sheet).collect();
            assert_eq!(places.len(), sheet.characters().chars().count());
            assert!(places.iter().all(|&(_, (x, y))| x + LETTER.0 <= across && y >= FIRST && y + LETTER.1 <= down));
        }
    }
}
