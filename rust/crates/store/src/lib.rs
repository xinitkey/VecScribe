//! What is kept on the disk: the user's notes, the draft, the window's choices, a sheet not finished.
//!
//! The files are those of the Python version, so that both can be used one after the other.

mod files;
pub mod notes;
mod preferences;
mod unfinished;

pub use files::touch;
pub use preferences::{MAX_DRAFT, MAX_PREFERENCES, Preferences, PreferencesError};
pub use unfinished::{Keep, SheetPlan, Unfinished};
