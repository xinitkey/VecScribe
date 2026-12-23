//! Where a letter is looked for on a straightened sheet, whichever paper it is written on.

use vecscribe_imaging::Grey;

use crate::sheet::{CELL, Cell, GUIDES, LINE, STRIP};

/// Along the sides of a cell of the form nothing is taken for ink: the side itself is there, millimetres.
const SIDE: f64 = 0.55;

/// The room a letter has, millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    /// From side to side.
    pub across: f64,
    /// Over the line letters stand on.
    pub above: f64,
    /// Under it.
    pub below: f64,
}

/// The part of a sheet that is cut out for one letter, millimetres.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Area {
    pub(crate) ch: char,
    /// Its top left corner on the sheet.
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
    /// Where in it the letter's own room begins, and the line it stands on.
    pub(crate) left: f64,
    pub(crate) line: f64,
    pub(crate) room: Room,
    /// Lines of the paper, from its top and from its left side.
    pub(crate) level: Vec<f64>,
    pub(crate) upright: Vec<f64>,
    /// Nothing is taken for ink nearer than this to its left side, top, right side and bottom.
    pub(crate) sides: [f64; 4],
    /// Whose the ink in it is, when it is not all of this letter.
    pub(crate) owners: Option<Owners>,
}

/// Whose ink is where.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Owners {
    /// The number this letter has.
    pub(crate) own: u8,
    /// For every pixel of the area the number of the letter whose ink it is, 0 for paper.
    pub(crate) map: Grey,
}

impl Area {
    /// The part of a cell of the printed form that is written in.
    pub(crate) fn of_form(cell: &Cell) -> Self {
        let height = CELL.1 - STRIP;
        Self {
            ch: cell.ch,
            x: cell.x,
            y: cell.top(),
            width: CELL.0,
            height,
            left: 0.0,
            line: LINE,
            room: Room { across: CELL.0, above: LINE, below: height - LINE },
            level: GUIDES.to_vec(),
            upright: Vec::new(),
            sides: [SIDE; 4],
            owners: None,
        }
    }

    /// Whether most of a piece of ink is of this letter: runs of its pixels, the row, the first and the one after the last,
    /// `finer` of them to a pixel of the area.
    pub(crate) fn owns(&self, runs: &[(usize, usize, usize)], finer: usize) -> bool {
        let (mine, others) = self.shared(runs, finer);
        self.owners.is_none() || mine > others
    }

    /// How many pixels of a piece of ink are of this letter, and how many are not.
    pub(crate) fn shared(&self, runs: &[(usize, usize, usize)], finer: usize) -> (usize, usize) {
        let Some(Owners { own, map }) = &self.owners else { return (0, 0) };
        let (mut mine, mut others) = (0, 0);
        for &(y, a, b) in runs {
            for x in (a..b).step_by(finer) {
                match map.at((x / finer).min(map.width() - 1), (y / finer).min(map.height() - 1)) {
                    0 => {}
                    of if of == *own => mine += 1,
                    _ => others += 1,
                }
            }
        }
        (mine, others)
    }
}
