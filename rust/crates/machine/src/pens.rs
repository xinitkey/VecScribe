//! Several pens on one sheet. The plotter holds one of them, so everything of one pen is written before a person puts
//! the next one in.

use std::collections::BTreeSet;

use crate::geometry::Stroke;

/// Pens are counted from 1 to this one.
pub const MOST_PENS: u8 = 4;
/// The pen that writes everything as long as nobody chose others.
pub const USUAL_PEN: u8 = 1;
/// Stands for the pen in the holder when nobody knows which one that is: it is asked for before the first stroke.
pub const UNKNOWN_PEN: u8 = 0;

/// Which pen writes every stroke of a sheet; by default the usual one writes them all.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SheetPens {
    /// Of every stroke. Empty when all of them are for the usual pen.
    of: Vec<u8>,
    names: Vec<String>,
}

impl SheetPens {
    /// The pen of every stroke, from 1 to [`MOST_PENS`], and what the person calls pen 1, pen 2 and so on.
    #[must_use]
    pub fn new(mut of: Vec<u8>, names: Vec<String>) -> Self {
        if of.iter().all(|&pen| pen == USUAL_PEN) {
            of.clear();
        }
        Self { of, names }
    }

    /// The pen of a stroke, counted from 0.
    #[must_use]
    pub fn of(&self, stroke: usize) -> u8 {
        self.of.get(stroke).copied().unwrap_or(USUAL_PEN)
    }

    /// The pen of every stroke; nothing when all of them are for the usual pen.
    #[must_use]
    pub fn list(&self) -> &[u8] {
        &self.of
    }

    /// What the pens are called, the first of them is pen 1.
    #[must_use]
    pub fn names(&self) -> &[String] {
        &self.names
    }

    /// What a pen is called; empty when the person did not name it.
    #[must_use]
    pub fn name(&self, pen: u8) -> &str {
        usize::from(pen).checked_sub(1).and_then(|n| self.names.get(n)).map_or("", String::as_str)
    }

    /// The same for what is left of the sheet from this stroke on.
    #[must_use]
    pub fn rest(&self, first: usize) -> Self {
        Self::new(self.of.get(first..).unwrap_or_default().to_vec(), self.names.clone())
    }

    /// The pens these strokes need, in the order they are put in: the one in the holder first, which saves a change,
    /// then by their numbers.
    #[must_use]
    pub fn order(&self, strokes: &[Stroke], in_holder: Option<u8>) -> Vec<u8> {
        let inked = strokes.iter().enumerate().filter(|(_, stroke)| !stroke.is_empty());
        let used: BTreeSet<u8> = inked.map(|(n, _)| self.of(n)).collect();
        let first = in_holder.filter(|pen| used.contains(pen));
        first.into_iter().chain(used.into_iter().filter(|&pen| Some(pen) != first)).collect()
    }
}
