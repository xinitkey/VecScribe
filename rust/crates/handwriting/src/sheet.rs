//! What is on which sheet of the form, and where: the one place both the drawing and the reading take it from.

use crate::Lang;

/// A4, millimetres.
pub(crate) const PAGE: (f64, f64) = (210.0, 297.0);

/// A corner mark is a square ring with a square in it, seven of these across, as in the corners of a QR code.
pub(crate) const MODULE: f64 = 1.3;
/// The side of a corner mark.
pub(crate) const MARK: f64 = 7.0 * MODULE;
/// From the edges of the paper to the marks: printers leave out about 5 mm.
const MARK_EDGE: f64 = 9.0;

/// Cells in a row.
pub(crate) const COLUMNS: usize = 9;
/// Where the cells begin.
const GRID: (f64, f64) = (12.75, 24.0);
/// A cell with the strip that shows its letter.
pub(crate) const CELL: (f64, f64) = (20.5, 30.5);
/// The strip at the top of a cell that shows which letter goes there; nothing is written in it.
pub(crate) const STRIP: f64 = 5.0;

/// From the top of the part that is written in to the line letters stand on.
pub(crate) const LINE: f64 = 16.0;
/// Heights over that line: of small letters and of capitals; and how far tails go below it.
pub(crate) const X_HEIGHT: f64 = 5.5;
pub(crate) const CAPITAL: f64 = 9.5;
pub(crate) const TAIL: f64 = 5.0;

/// The guide lines of a cell, from the top of the part that is written in.
pub(crate) const GUIDES: [f64; 4] = [LINE - CAPITAL, LINE - X_HEIGHT, LINE, LINE + TAIL];

/// The row of squares that tells the sheet: the first one's left side and the middle of the row, from one to the next, a
/// square's side.
pub(crate) const CODE_AT: (f64, f64) = (117.0, MARK_EDGE + MARK / 2.0);
pub(crate) const CODE_PITCH: f64 = 5.0;
pub(crate) const CODE_SQUARE: f64 = 3.8;

/// The middles of the corner marks, clockwise from the top left one.
pub(crate) const MARKS: [(f64, f64); 4] = {
    let near = MARK_EDGE + MARK / 2.0;
    let (right, bottom) = (PAGE.0 - near, PAGE.1 - near);
    [(near, near), (right, near), (right, bottom), (near, bottom)]
};

/// What a sheet is written on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Paper {
    /// A sheet of an ordinary squared notebook with a frame drawn on it: no printer is needed.
    #[default]
    Squared,
    /// The printed form.
    Form,
}

/// Which letters are on a sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Sheet {
    /// Small and capital Russian letters.
    Russian,
    /// Digits and signs.
    Signs,
    /// Small and capital Latin letters.
    Latin,
}

/// Which letters a person wants in their font.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Characters {
    /// Russian letters, digits and signs: two sheets.
    #[default]
    Russian,
    /// Russian and Latin letters, digits and signs: three sheets.
    RussianAndLatin,
    /// Latin letters, digits and signs: two sheets.
    Latin,
}

impl Characters {
    /// The sheets that have them.
    #[must_use]
    pub fn sheets(self) -> &'static [Sheet] {
        match self {
            Self::Russian => &[Sheet::Russian, Sheet::Signs],
            Self::RussianAndLatin => &[Sheet::Russian, Sheet::Signs, Sheet::Latin],
            Self::Latin => &[Sheet::Latin, Sheet::Signs],
        }
    }
}

impl Sheet {
    /// All of them.
    pub const ALL: [Self; 3] = [Self::Russian, Self::Signs, Self::Latin];

    /// Groups of letters; each begins a new row.
    fn groups(self) -> &'static [&'static str] {
        match self {
            Self::Russian => &["абвгдеёжзийклмнопрстуфхцчшщъыьэюя", "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯ"],
            Self::Signs => &["1234567890.,;:!?-–—()«»\"'/|[]{}+=×÷±*<>≤≥≠≈%№°&@#₽$→~_"],
            Self::Latin => &["abcdefghijklmnopqrstuvwxyz", "ABCDEFGHIJKLMNOPQRSTUVWXYZ"],
        }
    }

    /// The letters of the sheet in the order of the cells.
    #[must_use]
    pub fn characters(self) -> String {
        self.groups().concat()
    }

    /// What the sheet is called.
    #[must_use]
    pub fn title(self, lang: Lang) -> &'static str {
        match self {
            Self::Russian => lang.of("Русские буквы", "Russian letters"),
            Self::Signs => lang.of("Цифры и знаки", "Digits and signs"),
            Self::Latin => lang.of("Латинские буквы", "Latin letters"),
        }
    }

    /// Its number: in the row of squares of the form, or of filled squares in the corner of a squared sheet.
    #[must_use]
    pub fn number(self) -> u8 {
        match self {
            Self::Russian => 1,
            Self::Signs => 2,
            Self::Latin => 3,
        }
    }

    /// How many cells there are in each row.
    pub(crate) fn rows(self) -> Vec<usize> {
        let whole = |n: usize| (0..n.div_ceil(COLUMNS)).map(move |row| (n - row * COLUMNS).min(COLUMNS));
        self.groups().iter().flat_map(|g| whole(g.chars().count())).collect()
    }

    pub(crate) fn cells(self) -> Vec<Cell> {
        let places = self.rows().into_iter().enumerate().flat_map(|(row, n)| (0..n).map(move |column| corner(column, row)));
        self.groups().iter().flat_map(|g| g.chars()).zip(places).map(|(ch, (x, y))| Cell { ch, x, y }).collect()
    }
}

/// The top left corner of a cell.
pub(crate) fn corner(column: usize, row: usize) -> (f64, f64) {
    (GRID.0 + column as f64 * CELL.0, GRID.1 + row as f64 * CELL.1)
}

/// A place for a letter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Cell {
    pub(crate) ch: char,
    /// Its top left corner, that of the strip.
    pub(crate) x: f64,
    pub(crate) y: f64,
}

impl Cell {
    /// The top of the part that is written in.
    pub(crate) fn top(&self) -> f64 {
        self.y + STRIP
    }

    /// The line the letter stands on.
    #[cfg(test)]
    pub(crate) fn line(&self) -> f64 {
        self.top() + LINE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_has_one_cell_within_the_marks() {
        for sheet in Sheet::ALL {
            let cells = sheet.cells();
            let mut letters: Vec<char> = cells.iter().map(|c| c.ch).collect();
            assert_eq!(letters.iter().collect::<String>(), sheet.characters());
            letters.sort_unstable();
            letters.dedup();
            assert_eq!(letters.len(), cells.len(), "{sheet:?} asks for a letter twice");
            for c in &cells {
                assert!(c.x >= MARK_EDGE && c.x + CELL.0 <= PAGE.0 - MARK_EDGE, "{c:?}");
                assert!(c.y >= MARK_EDGE + MARK + 3.0 && c.y + CELL.1 <= PAGE.1 - MARK_EDGE - MARK - 3.0, "{c:?}");
            }
        }
    }

    #[test]
    fn the_russian_sheets_have_all_a_russian_note_needs() {
        let all: String = Characters::Russian.sheets().iter().map(|s| s.characters()).collect();
        for ch in vecscribe_fonts::RUSSIAN.chars().chain("0123456789.,;:!?-–()\"«»'/+=*%№".chars()) {
            assert!(all.contains(ch), "{ch}");
        }
    }
}
