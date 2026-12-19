use std::error::Error;
use std::fmt;

/// Why lines do not become a text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ScanError {
    /// There are none.
    Empty,
    /// There are more than [`MAX_LINES`](super::MAX_LINES).
    Many,
    /// Their places cannot be those of a text: a line has no width, or an end of it is no number.
    Places,
}

impl ScanError {
    /// The word the page finds its translation by.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Empty => "text_none",
            Self::Many | Self::Places => "text_failed",
        }
    }

    /// The reason `text_failed` is followed by, or nothing.
    #[must_use]
    pub fn why(&self) -> &'static str {
        match self {
            Self::Empty => "",
            Self::Many => "there are too many lines",
            Self::Places => "the lines have no places",
        }
    }
}

impl fmt::Display for ScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("no text was found in the photo"),
            Self::Many | Self::Places => write!(f, "the text could not be read: {}", self.why()),
        }
    }
}

impl Error for ScanError {}
