//! Formulas typed in one line.
//!
//! `2x`, `3sin(x)`, `x(x+1)`, `|x|`, `sin^2 x`, `√x`, `root(3; x)`, `log(2; x)`, `x²` and `x^2`, the names of both
//! traditions (`tg` and `tan`), decimal comma and point. `log(x)` is decimal, as on a calculator; `1/2x` is half of `x`.

mod error;
mod function;
mod node;
mod parser;
mod token;
mod written;

pub use error::FormulaError;
pub use parser::{Expression, constant};
pub use written::{DecimalSign, Piece, Place, is_russian, written};
