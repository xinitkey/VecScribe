//! A font of a person's own handwriting.
//!
//! They draw a frame on a sheet of a squared notebook and write the letters into it as [`sample_page`] shows, or print a
//! form, or let the plotter draw it ([`form`], [`form_pdf`]) and write a letter into each cell. Then they take a photo.
//! [`read_sheet`] finds the sheet in the photo, straightens it and turns the ink of every cell into pen strokes;
//! [`Handwriting`] gathers the sheets, several of the same letters too, and makes a [`StrokeFont`](vecscribe_fonts::StrokeFont) of them.
//!
//! Lengths on the form are millimetres from its top left corner.

mod alike;
mod area;
mod bend;
mod blobs;
mod code;
#[cfg(test)]
mod crowd;
mod error;
mod find;
mod fit;
mod form;
mod frame;
mod gather;
#[cfg(test)]
mod hands;
mod hidden;
mod ink;
mod judge;
mod light;
mod looks;
mod pdf;
mod plane;
mod read;
mod rows;
mod sheet;
#[cfg(test)]
mod simulated;
mod squared;
mod trace;

pub use area::Room;
pub use error::{Corner, HandwritingError};
pub use form::{FormFill, FormLine, FormPage, Tone, Way, form, form_page, sample_page};
pub use gather::{Handwriting, Shown};
pub use judge::{Doubt, State};
pub use pdf::{form_pdf, sample_pdf};
pub use read::{Letter, PICTURE_PX, SheetRead, Straight, Unclear, read_sheet, straightened};
pub use sheet::{Characters, Paper, Sheet};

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
