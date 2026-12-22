//! Writing a file whole or not at all, and the time.

use std::fs;
use std::io::{self, Write as _};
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

/// As [`replace`], and on the disk itself before it takes its place: when the power goes, the one before is still there.
pub(crate) fn replace_for_good(path: &Path, text: &str, part: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut file = fs::File::create(part)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(part, path)
}

/// A file counts as changed now, also one that may only be read: `os.utime(path)`.
///
/// # Errors
///
/// When there is no such file, and when its times may not be changed.
pub fn touch(path: &Path) -> io::Result<()> {
    let mut options = fs::File::options();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        /// The right to change the times and nothing else, which a file that may only be read gives too.
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        options.access_mode(FILE_WRITE_ATTRIBUTES);
    }
    #[cfg(not(windows))]
    options.read(true);
    options.open(path)?.set_modified(SystemTime::now())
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
