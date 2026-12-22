//! Where a letter is looked for on a straightened sheet, whichever paper it is written on.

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
    /// It is larger than the letter's own room: ink with its middle outside that is a neighbour's.
    pub(crate) shared: bool,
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
            shared: false,
        }
    }

    /// Whether a place in it is within the letter's own room.
    pub(crate) fn owns(&self, (x, y): (f64, f64)) -> bool {
        let top = self.line - self.room.above;
        !self.shared
            || ((self.left..self.left + self.room.across).contains(&x)
                && (top..top + self.room.above + self.room.below).contains(&y))
    }
}
