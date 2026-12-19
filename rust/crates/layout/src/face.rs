//! The letters a note is written with, and what of it could not be drawn.

use std::collections::BTreeSet;
use std::sync::Arc;

use vecscribe_fonts::{GlyphShape, Typeface};

/// A typeface that also remembers what was asked of it in vain.
#[derive(Debug, Clone)]
pub(crate) struct Face {
    typeface: Typeface,
    /// Of formulas and pictures: not a letter, or more than one.
    lost: BTreeSet<String>,
}

impl Face {
    pub(crate) fn new(typeface: Typeface) -> Self {
        Self { typeface, lost: BTreeSet::new() }
    }

    pub(crate) fn glyph(&mut self, ch: char) -> Option<Arc<GlyphShape>> {
        self.typeface.glyph(ch)
    }

    /// The shape of a sign that may be written with more than one character; such a sign is never found.
    pub(crate) fn glyph_of(&mut self, sign: &str) -> Option<Arc<GlyphShape>> {
        let mut chars = sign.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            return self.glyph(ch);
        }
        self.lose(sign);
        None
    }

    /// Something that cannot be drawn.
    pub(crate) fn lose(&mut self, name: &str) {
        if !self.lost.contains(name) {
            self.lost.insert(name.to_owned());
        }
    }

    /// All that could not be drawn, in order.
    pub(crate) fn missing(&self) -> Vec<String> {
        let letters = self.typeface.missing().iter().map(char::to_string);
        let all: BTreeSet<String> = letters.chain(self.lost.iter().cloned()).collect();
        all.into_iter().collect()
    }
}
