//! What the window remembers: font, sheet, style, the text being written. What it is, is the window's matter.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Map, Value};

use crate::files::replace;

/// The most the choices of the window may take, bytes.
pub const MAX_PREFERENCES: usize = 64 * 1024;
/// The most the draft may take, bytes.
pub const MAX_DRAFT: usize = 8 * 1024 * 1024;

/// What was asked to be remembered cannot be.
#[derive(Debug)]
#[non_exhaustive]
pub enum PreferencesError {
    /// More than the limit.
    TooMuch,
    /// The file cannot be written.
    Io(io::Error),
}

impl PreferencesError {
    /// The name of the refusal, the same as in the Python version.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::TooMuch => "PreferencesError",
            Self::Io(_) => "OSError",
        }
    }
}

impl fmt::Display for PreferencesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooMuch => write!(f, "too much to remember"),
            Self::Io(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for PreferencesError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::TooMuch => None,
            Self::Io(e) => Some(e),
        }
    }
}

/// A file of named values; may be used from several threads.
#[derive(Debug)]
pub struct Preferences {
    path: PathBuf,
    limit: usize,
    lock: Mutex<()>,
}

impl Preferences {
    /// The choices of the window, `preferences.json` in a folder.
    #[must_use]
    pub fn new(folder: &Path) -> Self {
        Self { path: folder.join("preferences.json"), limit: MAX_PREFERENCES, lock: Mutex::new(()) }
    }

    /// The unfinished text, in a file of its own: it may be long and is written often.
    #[must_use]
    pub fn draft(folder: &Path) -> Self {
        Self { path: folder.join("draft.json"), limit: MAX_DRAFT, lock: Mutex::new(()) }
    }

    /// What is remembered; a damaged file remembers nothing, because losing it must never stop a sheet.
    #[must_use]
    pub fn get(&self) -> Map<String, Value> {
        let _one = self.lock.lock().expect("no thread panics while it holds the preferences");
        self.read().unwrap_or_default()
    }

    /// Remembers values besides the others, and gives back all.
    ///
    /// # Errors
    ///
    /// When it would be more than the limit, when it cannot be written, and when what is there cannot be read just now
    /// (no right to, or another program holds it): it would be lost. The file stays as it was.
    pub fn update(&self, patch: Map<String, Value>) -> Result<Map<String, Value>, PreferencesError> {
        let _one = self.lock.lock().expect("no thread panics while it holds the preferences");
        let mut data = self.read().map_err(PreferencesError::Io)?;
        data.extend(patch);
        let text = serde_json::to_string_pretty(&data).map_err(|e| PreferencesError::Io(e.into()))?;
        if text.len() > self.limit {
            return Err(PreferencesError::TooMuch);
        }
        replace(&self.path, &format!("{text}\n"), &self.path.with_extension("part")).map_err(PreferencesError::Io)?;
        Ok(data)
    }

    /// What the file holds: nothing when there is none or it is damaged.
    fn read(&self) -> io::Result<Map<String, Value>> {
        let mut read = fs::read(&self.path);
        // Windows: a program that looks at the file for a moment, as antivirus and sync programs do, keeps others out
        for _ in 0..10 {
            if !(cfg!(windows) && read.as_ref().is_err_and(|e| matches!(e.raw_os_error(), Some(32 | 33)))) {
                break;
            }
            std::thread::sleep(Duration::from_millis(30));
            read = fs::read(&self.path);
        }
        let text = match read {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Map::new()),
            Err(e) => return Err(e),
        };
        Ok(match serde_json::from_slice(&text) {
            Ok(Value::Object(data)) => data,
            _ => Map::new(),
        })
    }
}
