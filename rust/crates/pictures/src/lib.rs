//! Pictures written in a note: graphs of functions, and the lettering of drawings.
//!
//! The answers are those of VecScribe in Python 3.13 with numpy 2, to the last bit on Apple arm64.

pub mod graph;
pub mod lettering;
#[doc(hidden)]
pub mod numpy;

use std::fmt;

use serde_json::{Map, Value};

/// Why a picture is not drawn; code and values are for translations.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawError {
    /// The word the page finds its translation by.
    pub code: String,
    /// What the translation fills in.
    pub values: Map<String, Value>,
    /// In English.
    pub message: String,
}

impl DrawError {
    /// An error with its code, the values its translation fills in, and its English text.
    #[must_use]
    pub fn new(code: &str, values: Map<String, Value>, message: impl Into<String>) -> Self {
        Self { code: code.to_owned(), values, message: message.into() }
    }
}

impl fmt::Display for DrawError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for DrawError {}
