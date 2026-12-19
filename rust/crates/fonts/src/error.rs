//! What can be wrong with a font.

use std::fmt;
use std::io;

/// A font is damaged, unsuitable or not there.
#[derive(Debug)]
#[non_exhaustive]
pub enum FontError {
    /// The file is larger than any font.
    TooLarge(String),
    /// The file is no stroke font.
    NotAFont {
        /// The file.
        file: String,
        /// What is wrong with it.
        why: String,
    },
    /// The file is of a format or version that is not known.
    UnknownFormat(String),
    /// A name that cannot be the name of a font.
    BadName(String),
    /// There is no font of this name.
    NoSuchFont(String),
    /// There is no font at all.
    NoFonts,
    /// A font that comes with the program stays.
    Bundled,
    /// Too few of the small letters the size of a font is measured by.
    NoSmallLetters,
    /// The small letters have no height.
    Unmeasurable,
    /// The data is no TTF or OTF font.
    NotATtf(String),
    /// The font has none of the letters asked for.
    NoGlyphs,
    /// The file cannot be read, written or removed.
    Io {
        /// The file.
        file: String,
        /// What went wrong.
        source: io::Error,
    },
}

impl FontError {
    /// The name of the refusal, the same as in the Python version.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoSmallLetters | Self::Unmeasurable => "TypefaceError",
            Self::Io { .. } => "OSError",
            _ => "FontError",
        }
    }
}

impl fmt::Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge(file) => write!(f, "{file} is too large"),
            Self::NotAFont { file, why } => write!(f, "{file} is not a stroke font: {why}"),
            Self::UnknownFormat(file) => write!(f, "{file}: unknown font format"),
            Self::BadName(name) => write!(f, "bad font name: {name:?}"),
            Self::NoSuchFont(name) => write!(f, "no such font: {name}"),
            Self::NoFonts => write!(f, "no fonts are installed"),
            Self::Bundled => write!(f, "a bundled font cannot be removed"),
            Self::NoSmallLetters => write!(f, "the font has no Cyrillic or Latin small letters"),
            Self::Unmeasurable => write!(f, "cannot measure the font's letters"),
            Self::NotATtf(why) => write!(f, "not a TTF/OTF font: {why}"),
            Self::NoGlyphs => write!(f, "the font has none of the requested characters"),
            Self::Io { file, source } => write!(f, "{file}: {source}"),
        }
    }
}

impl std::error::Error for FontError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            _ => None,
        }
    }
}
