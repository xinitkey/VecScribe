//! Parts that stand alone: random numbers, hyphens, QR codes, expressions, number formats and the text of photos.
//!
//! Each answers as the Python version of VecScribe does; where Python fails, they refuse with an error of their own.

pub mod expression;
pub mod hyphenation;
pub mod numbers;
mod python_text;
pub mod qr;
pub mod random;
pub mod scan_text;
