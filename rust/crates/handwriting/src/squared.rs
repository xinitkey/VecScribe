//! An ordinary sheet of a squared notebook instead of the form: a frame drawn along its lines, a filled square or two in
//! the corner to tell which sheet it is, and letters written three squares apart.

use vecscribe_imaging::Grey;

use crate::area::{Area, Room};
use crate::bend::{across, mean};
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
/// A letter may go so far out of its squares.
const BEYOND: f64 = 2.5;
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

/// Where the letters of a sheet are; the frame is looked for on the straightened sheet, for hardly anybody draws it
/// exactly along the lines.
pub(crate) fn areas(sheet: Sheet, frame: Squares, dark: &Grey, px: f64) -> Vec<Area> {
    let (width, height) = (LETTER.0 as f64 * SQUARE, LETTER.1 as f64 * SQUARE);
    let above = STANDS as f64 * SQUARE;
    places(sheet)
        .map(|(ch, (column, row))| {
            let (x, y) = at(column, row);
            // of the frame's sides only these can be near: there is a row of squares over the first letters
            let on_frame = [column == 0, false, column + LETTER.0 == frame.0, row + LETTER.1 == frame.1];
            let ends = [((x, y), (x, y + height)), ((x, y), (x, y)), ((x + width, y), (x + width, y + height)), {
                ((x, y + height), (x + width, y + height))
            }];
            let sides = std::array::from_fn(|i| if on_frame[i] { BEYOND + reach(dark, px, ends[i], i) } else { 0.0 });
            let clear = |lines: usize, first: usize, last: usize| {
                let within = (0..=lines).filter(move |&i| !(i == 0 && on_frame[first] || i == lines && on_frame[last]));
                within.map(|i| BEYOND + i as f64 * SQUARE).collect()
            };
            Area {
                ch,
                x: x - BEYOND,
                y: y - BEYOND,
                width: width + 2.0 * BEYOND,
                height: height + 2.0 * BEYOND,
                left: BEYOND,
                line: BEYOND + above,
                room: Room { across: width, above, below: height - above },
                level: clear(LETTER.1, 1, 3),
                upright: clear(LETTER.0, 0, 2),
                sides,
                shared: true,
            }
        })
        .collect()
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
