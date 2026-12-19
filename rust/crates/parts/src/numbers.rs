//! Numbers the way a spreadsheet shows them.

mod date;
mod decimal;
mod format;
mod section;

pub use date::DateSystem;
pub use format::{FormatNumberError, format_number};
