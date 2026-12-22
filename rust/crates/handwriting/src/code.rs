//! The row of filled and empty squares at the top of a sheet: which sheet it is, and which way up.

use crate::Sheet;
use crate::sheet::{CODE_AT, CODE_PITCH, CODE_SQUARE};

/// How the cells are laid out; another layout gets another number.
const LAYOUT: u32 = 1;
/// A filled one at either end, three of the layout, four of the sheet, five to check them.
pub(crate) const SQUARES: usize = 14;

/// Which squares are filled.
pub(crate) fn squares(sheet: Sheet) -> [bool; SQUARES] {
    let value = (LAYOUT << 4) | u32::from(sheet.number());
    // a square read wrong changes the value by a power of two, which 31 never divides
    let all = (value << 5) | ((value * 19 + 7) % 31);
    std::array::from_fn(|i| i == 0 || i == SQUARES - 1 || (all >> (SQUARES - 2 - i)) & 1 == 1)
}

/// The sheet with these squares.
pub(crate) fn sheet_of(squares: [bool; SQUARES]) -> Option<Sheet> {
    Sheet::ALL.into_iter().find(|&s| self::squares(s) == squares)
}

/// The top left corner of a square.
pub(crate) fn place(i: usize) -> (f64, f64) {
    (CODE_AT.0 + i as f64 * CODE_PITCH, CODE_AT.1 - CODE_SQUARE / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_or_two_squares_read_wrong_are_no_other_sheet() {
        for sheet in Sheet::ALL {
            let right = squares(sheet);
            assert_eq!(sheet_of(right), Some(sheet));
            for i in 0..SQUARES {
                for j in i..SQUARES {
                    let mut wrong = right;
                    wrong[i] = !wrong[i];
                    wrong[j] = wrong[j] != (i != j);
                    assert_eq!(sheet_of(wrong), None, "{sheet:?} {i} {j}");
                }
            }
            let mut turned = right;
            turned.reverse();
            assert_eq!(sheet_of(turned), None, "{sheet:?} upside down");
        }
        assert_eq!(sheet_of([true; SQUARES]), None);
    }
}
