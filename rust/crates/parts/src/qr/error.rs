use std::error::Error;
use std::fmt;

use super::code::Level;

/// Why there is no code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum QrError {
    /// There is no text.
    Empty,
    /// The text does not fit into the largest code.
    TooLong {
        /// Bytes of the text.
        size: usize,
        /// Bytes that fit at this level.
        most: usize,
    },
    /// The modules would run into each other.
    TooSmall {
        /// The least side that can be drawn, in mm.
        least: u32,
    },
    /// The side of the code is not a number, or no sheet is that large.
    Side,
}

impl QrError {
    /// The refusal of a text of `size` bytes.
    #[must_use]
    pub fn too_long(size: usize, level: Level) -> Self {
        Self::TooLong { size, most: level.most_bytes() }
    }

    /// The word the page finds its translation by.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Empty => "qr_empty",
            Self::TooLong { .. } => "qr_long",
            Self::TooSmall { .. } => "qr_small",
            Self::Side => "qr_side",
        }
    }
}

impl fmt::Display for QrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the QR code has nothing to say"),
            Self::TooLong { size, most } => write!(f, "too much text for a QR code: {size} bytes, {most} fit"),
            Self::TooSmall { least } => {
                write!(f, "the squares of this QR code would be too small for a pen: it has to be at least {least} mm wide")
            }
            Self::Side => f.write_str("the QR code cannot be that wide"),
        }
    }
}

impl Error for QrError {}
