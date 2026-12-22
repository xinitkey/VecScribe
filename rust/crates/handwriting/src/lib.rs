//! A font of a person's own handwriting.
//!
//! They print a form or let the plotter draw it ([`form`], [`form_pdf`]), write a letter into each cell and take a photo.
//! [`read_sheet`] finds the sheet in the photo, straightens it and turns the ink of every cell into pen strokes;
//! [`Handwriting`] gathers the sheets and makes a [`StrokeFont`](vecscribe_fonts::StrokeFont) of them.
//!
//! Lengths on the form are millimetres from its top left corner.

mod bend;
mod blobs;
mod code;
mod error;
mod find;
mod form;
mod gather;
mod ink;
mod judge;
mod light;
mod pdf;
mod plane;
mod read;
mod sheet;
#[cfg(test)]
mod simulated;
mod trace;

pub use error::{Corner, HandwritingError};
pub use form::{FormFill, FormLine, FormPage, Tone, Way, form, form_page};
pub use gather::Handwriting;
pub use judge::{Doubt, State};
pub use pdf::form_pdf;
pub use read::{Letter, PICTURE_LINE, PICTURE_PX, SheetRead, read_sheet, straightened};
pub use sheet::{Characters, Sheet};

/// The language of the form and of what is said about a photo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    /// Russian.
    #[default]
    Ru,
    /// English.
    En,
}

impl Lang {
    /// The one of two texts, Russian and English, that is in this language.
    pub(crate) fn of(self, ru: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::Ru => ru,
            Self::En => en,
        }
    }
}
