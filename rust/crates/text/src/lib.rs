//! What is written: blocks of plain text, Markdown, tables and formulas.
//!
//! [`parse_text`] reads a note, [`writer::to_markdown`] writes one.  A formula is a tree
//! ([`formula::Node`]) whatever it was written in; [`latex::parse_latex`] reads one.
//!
//! The answers are those of VecScribe in Python, down to the spaces; characters are classed as
//! Python 3.10 classes them (Unicode 13).
//!
//! # Examples
//!
//! ```
//! use vecscribe_text::model::Kind;
//! use vecscribe_text::{Format, parse_text, writer};
//!
//! # fn main() -> Result<(), vecscribe_text::error::DocumentError> {
//! let blocks = parse_text("# Notes\n\n- [x] **bold** and $x^2$", Format::Markdown)?;
//! assert_eq!(blocks[0].kind, Kind::Heading { level: 1 });
//! assert_eq!(blocks[2].text(), "bold and x^2");
//! assert_eq!(writer::to_markdown(&blocks), "# Notes\n\n&nbsp;\n\n- [x] **bold** and $x^2$\n");
//! # Ok(())
//! # }
//! ```

mod chars;
pub mod docx;
pub mod error;
pub mod files;
pub mod formula;
pub mod golden;
mod inline;
pub mod latex;
pub mod markdown;
pub mod mathtext;
pub mod model;
mod omml;
mod omml_tables;
pub mod picture;
pub mod plain;
pub mod qr;
pub mod spreadsheet;
pub mod tables;
mod unicode;
pub mod writer;
pub mod xml;
pub mod zip;

use std::ops::Range;
use std::str::FromStr;

use error::DocumentError;
use model::Block;

/// `str.isalpha` of Python 3.10.
#[must_use]
pub fn is_alpha(c: char) -> bool {
    chars::is_letter(c)
}

/// `str.isalnum` of Python 3.10.
#[must_use]
pub fn is_alnum(c: char) -> bool {
    c != '_' && chars::is_word(c)
}

/// `\d` of Python 3.10: a decimal figure of any script.
#[must_use]
pub fn is_decimal(c: char) -> bool {
    chars::is_decimal(c)
}

/// `str.isspace` of Python 3.10.
#[must_use]
pub fn is_space(c: char) -> bool {
    chars::is_space(c)
}

/// How a text is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Format {
    /// Every line is a paragraph.
    Plain,
    /// Markdown.
    #[default]
    Markdown,
}

impl FromStr for Format {
    type Err = DocumentError;

    fn from_str(name: &str) -> Result<Self, DocumentError> {
        match name {
            "plain" => Ok(Self::Plain),
            "markdown" => Ok(Self::Markdown),
            _ => Err(DocumentError::UnknownFormat(name.to_owned())),
        }
    }
}

/// `repr()` of a text, as Python writes it in its messages.
#[must_use]
pub fn repr(text: &str) -> String {
    let quote = if text.contains('\'') && !text.contains('"') { '"' } else { '\'' };
    let mut out = String::from(quote);
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == quote => {
                out.push('\\');
                out.push(c);
            }
            c if u32::from(c) < 0x20 || (0x7f..0xa0).contains(&u32::from(c)) => out.push_str(&format!("\\x{:02x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push(quote);
    out
}

/// `int(text)` of Python, for whole numbers of 64 bits.
///
/// # Errors
///
/// Python's message for a text that is no whole number; for one too large, the message of a C index.
pub fn int(text: &str) -> Result<i64, String> {
    let invalid = || format!("invalid literal for int() with base 10: {}", repr(text));
    let body = chars::trim(text);
    let (negative, digits) = match body.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, body.strip_prefix('+').unwrap_or(body)),
    };
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') || digits.contains("__") {
        return Err(invalid());
    }
    let mut value: i64 = 0;
    for c in digits.chars().filter(|&c| c != '_') {
        let digit = chars::decimal_value(c).ok_or_else(invalid)?;
        value = value
            .checked_mul(10)
            .and_then(|v| v.checked_add(i64::from(digit)))
            .ok_or_else(|| "Python int too large to convert to C ssize_t".to_owned())?;
    }
    Ok(if negative { -value } else { value })
}

/// The lines a block comes from, counted from 0: the first one and the one after the last.
pub type Lines = Range<usize>;

/// Reads a note.
///
/// # Errors
///
/// [`DocumentError::TableLarge`] for tables nobody could draw.
pub fn parse_text(text: &str, format: Format) -> Result<Vec<Block>, DocumentError> {
    match format {
        Format::Plain => plain::parse_plain(text),
        Format::Markdown => markdown::parse_markdown(text),
    }
}

/// Reads a note and tells where every block stands in the text; places of plain text are not known.
///
/// # Errors
///
/// As [`parse_text`].
pub fn parse_text_with_places(text: &str, format: Format) -> Result<(Vec<Block>, Vec<Lines>), DocumentError> {
    match format {
        Format::Plain => Ok((plain::parse_plain(text)?, Vec::new())),
        Format::Markdown => markdown::parse_with_places(text),
    }
}
