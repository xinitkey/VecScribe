//! Everything a person made, in one ordinary ZIP file that any system opens, and back from it.
//!
//! In it are, by the names they have in the program's folder, so that it can also be unpacked by hand:
//! - `notes/` and `notes/trash/`: the notes with their earlier versions, byte for byte;
//! - `pictures/`: the pictures the notes mention;
//! - `fonts/`: the person's own fonts;
//! - `preferences.json`, `draft.json`: the choices of the window, and the text being written;
//! - `profile.json`: the calibration of the plotter;
//! - `about.json`: the number of this format, the version of the program and the time.
//!
//! Left out on purpose:
//! - what was agreed to (`terms`, `stats`, `statsEdition` of the preferences): it is asked on every computer anew;
//! - `usage.json`, the statistics not sent yet, and `crash.json`, the report of an error: they are about this computer;
//! - `unfinished.json` and `unfinished.count`: that sheet lies on the table of this plotter, and nowhere else can it be gone
//!   on with;
//! - `window.lock`, `window.json`, `window.send.lock`: they belong to the window that is open;
//! - `lib/`: a part of the program, which unpacks it itself;
//! - calibrations put aside (`profile.damaged.json`, `profile.before.json`), files half written (`*.part`) and all that the
//!   program does not know;
//! - damaged notes, fonts and calibrations: they could not be restored. [`Written::left_out`] names them.
//!
//! A backup is read as if a stranger had made it: see [`MAX_FILE`] and the other limits, and `names.rs` for the names. What
//! is in it is written only after the program's own loaders have accepted it. Pictures alone are not opened: they are
//! looked at when a note is laid out, as any picture is.

mod archive;
mod error;
mod names;
mod restore;
mod write;
mod zip;

pub use error::{BackupError, Lang, Refused, Why};
pub use restore::{Calibration, Draft, Machine, Report, Tally, look, restore};
pub use write::{Written, write};

/// Bytes of a backup.
pub const MAX_FILE: u64 = 1 << 30;
/// Bytes of all that is in it, unpacked.
pub const MAX_UNPACKED: u64 = 2 << 30;
/// Files in it.
pub const MAX_FILES: usize = 20_000;
/// Bytes of one note with its versions, one picture or one font, unpacked.
pub const MAX_ONE: u64 = 32 << 20;
/// Bytes of the calibration, unpacked, and of what is told about the backup.
pub const MAX_SMALL: u64 = 64 << 10;
