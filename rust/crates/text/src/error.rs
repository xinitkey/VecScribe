//! Why a source cannot be read as a note.

use std::fmt;

/// The source cannot be read as a note.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum DocumentError {
    /// Neither plain text nor Markdown was asked for.
    UnknownFormat(String),
    /// A QR code was given a setting it does not have.
    QrSetting {
        /// The setting and its value.
        what: String,
    },
    /// More text than the largest QR code holds.
    QrLong {
        /// Bytes that were given.
        size: usize,
        /// Bytes that fit.
        most: usize,
    },
    /// The tables of a text have more cells than anybody writes.
    TableLarge,
    /// A file that cannot be read, in the words of the Python version.
    File {
        /// In English.
        message: String,
        /// For the translations; `DocumentError` when there is none.
        code: &'static str,
        /// What the translations mention.
        values: Vec<(&'static str, ErrorValue)>,
    },
}

impl DocumentError {
    /// A file that cannot be read.
    pub fn file(message: impl Into<String>, code: &'static str) -> Self {
        Self::File { message: message.into(), code, values: Vec::new() }
    }
}

/// A value of an error, for its translations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorValue {
    /// A piece of the source.
    Text(String),
    /// A count.
    Number(usize),
}

impl DocumentError {
    /// The name translations know the error by.
    pub fn code(&self) -> &'static str {
        match self {
            Self::UnknownFormat(_) => "DocumentError",
            Self::QrSetting { .. } => "qr_setting",
            Self::QrLong { .. } => "qr_long",
            Self::TableLarge => "sheet_large",
            Self::File { code, .. } => code,
        }
    }

    /// The values a translation mentions, by name.
    pub fn values(&self) -> Vec<(&'static str, ErrorValue)> {
        match self {
            Self::QrSetting { what } => vec![("what", ErrorValue::Text(what.clone()))],
            Self::QrLong { size, most } => {
                vec![("size", ErrorValue::Number(*size)), ("most", ErrorValue::Number(*most))]
            }
            Self::File { values, .. } => values.clone(),
            Self::UnknownFormat(_) | Self::TableLarge => Vec::new(),
        }
    }
}

impl fmt::Display for DocumentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat(name) => write!(f, "unknown text format: {name}"),
            Self::QrSetting { what } => write!(f, "QR code: unknown setting: {what}"),
            Self::QrLong { size, most } => write!(f, "too much text for a QR code: {size} bytes, {most} fit"),
            Self::TableLarge => f.write_str("the table has too many cells"),
            Self::File { message, .. } => f.write_str(message),
        }
    }
}

impl std::error::Error for DocumentError {}
