//! Writing a file whole or not at all, and the time.

use std::fs;
use std::io;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// Writes beside the file, then puts it in its place, so that a reader never sees half of it.
pub(crate) fn replace(path: &Path, text: &str, part: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(part, text)?;
    fs::rename(part, path)
}

/// Seconds since 1970, as Python's `time.time()`.
pub(crate) fn seconds_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// When a file was last changed, in seconds since 1970.
pub(crate) fn changed_at(path: &Path) -> io::Result<f64> {
    let changed = fs::metadata(path)?.modified()?;
    Ok(changed.duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64()))
}
