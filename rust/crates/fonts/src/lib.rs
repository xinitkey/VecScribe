//! Letters as pen strokes: font files, the fonts there are, and shapes ready to be laid out.

mod convert;
mod error;
mod library;
mod signs;
mod strokefont;
mod typeface;

pub use convert::convert_ttf;
pub use error::FontError;
pub use library::{DEFAULT_FONT, FontInfo, FontLibrary, FontOrigin, TECHNICAL_FONT};
pub use signs::{ByChar, CharHasher, subscript, superscript, written_out};
pub use strokefont::{EXTENSION, StrokeFont};
pub use typeface::{GlyphShape, LOOSE_KERN, MAX_KERN, Typeface, kern};

/// The Russian letters, large and small.
pub const RUSSIAN: &str = "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдеёжзийклмнопрстуфхцчшщъыьэюя";
