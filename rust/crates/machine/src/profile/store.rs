//! The profile on the disk.

use std::env;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde_json::{Map, Value};

use super::data::MachineProfile;
use super::plain::{ProfileError, merge, split};

/// 0.3.10 refuses a whole file for a field it does not know: what it lacks is written once it was changed.
const LATER: [&str; 1] = ["go_home"];

/// The profile could not be loaded or saved.
#[derive(Debug)]
#[non_exhaustive]
pub enum StoreError {
    /// The values are wrong.
    Profile(ProfileError),
    /// The file is no JSON.
    NotJson {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        source: serde_json::Error,
    },
    /// The file cannot be read or written.
    Io {
        /// The file.
        path: PathBuf,
        /// What went wrong.
        source: io::Error,
    },
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Profile(e) => e.fmt(f),
            Self::NotJson { path, source } => write!(f, "{} is not valid JSON: {source}", path.display()),
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
        }
    }
}

impl std::error::Error for StoreError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Profile(e) => Some(e),
            Self::NotJson { source, .. } => Some(source),
            Self::Io { source, .. } => Some(source),
        }
    }
}

impl From<ProfileError> for StoreError {
    fn from(e: ProfileError) -> Self {
        Self::Profile(e)
    }
}

/// Where the profile and the user's own fonts live; none when the system does not say where the user lives.
#[must_use]
pub fn home_dir() -> Option<PathBuf> {
    match env::var_os("VECSCRIBE_HOME").filter(|h| !h.is_empty()) {
        Some(home) => Some(home.into()),
        None => env::home_dir().map(|user| own_home(&user)),
    }
}

/// `~/.vecscribe`; the first time with what PlotScribe, the former name, kept.
///
/// A calibration must not be lost, so until the copy is complete the old folder is used.
fn own_home(user: &Path) -> PathBuf {
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _copying = ONE_AT_A_TIME.lock().expect("no thread panics while it copies the former home");
    let (home, former) = (user.join(".vecscribe"), user.join(".plotscribe"));
    if home.exists() || !former.is_dir() {
        return home;
    }
    let part = user.join(".vecscribe.part");
    let copied = fs::remove_dir_all(&part)
        .or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) })
        .and_then(|()| copy_folder(&former, &part))
        .and_then(|()| fs::rename(&part, &home));
    if copied.is_ok() { home } else { former }
}

fn copy_folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        // what a link leads to is copied, as a folder or a file
        if fs::metadata(entry.path())?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

#[derive(Debug, Default)]
struct Kept {
    profile: Option<MachineProfile>,
    /// Of a newer version: goes back into the file as it was.
    unknown: Map<String, Value>,
}

/// The profile in the text of a file, and the fields of a newer version.
fn read(text: &str, path: &Path) -> Result<(MachineProfile, Map<String, Value>), StoreError> {
    let value = serde_json::from_str(text).map_err(|source| StoreError::NotJson { path: path.to_owned(), source })?;
    let (known, unknown) = match value {
        Value::Object(fields) => {
            let (known, unknown) = split(fields);
            (Value::Object(known), unknown)
        }
        other => (other, Map::new()),
    };
    Ok((MachineProfile::from_json(known)?, unknown))
}

/// Loads and saves the profile; may be used from several threads.
#[derive(Debug)]
pub struct ProfileStore {
    path: PathBuf,
    kept: Mutex<Kept>,
}

impl ProfileStore {
    /// A store over a file, which need not be there.
    #[must_use]
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into(), kept: Mutex::default() }
    }

    /// The file; its folder is the program's.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The profile in a text that is not in its place yet, read as the file is.
    ///
    /// # Errors
    ///
    /// When it is not a profile.
    pub fn check(text: &str) -> Result<MachineProfile, StoreError> {
        Ok(read(text, Path::new("profile.json"))?.0)
    }

    /// The profile; a file that is not there means the default one.
    ///
    /// # Errors
    ///
    /// When the file cannot be read, or is not a profile.
    pub fn get(&self) -> Result<MachineProfile, StoreError> {
        self.loaded(&mut self.lock())
    }

    /// The file was written by somebody else: it is read anew when the profile is asked for next.
    pub fn read_again(&self) {
        *self.lock() = Kept::default();
    }

    /// Replaces (nested) values and saves the result.
    ///
    /// # Errors
    ///
    /// When the result is no valid profile, or cannot be saved; the one before stays.
    pub fn update(&self, patch: &Value) -> Result<MachineProfile, StoreError> {
        let mut kept = self.lock();
        let profile = self.loaded(&mut kept)?.patched(patch)?;
        self.write(&profile, &kept.unknown)?;
        kept.profile = Some(profile.clone());
        Ok(profile)
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().expect("no thread panics while it holds the profile")
    }

    fn loaded(&self, kept: &mut Kept) -> Result<MachineProfile, StoreError> {
        if let Some(profile) = &kept.profile {
            return Ok(profile.clone());
        }
        let text = match fs::read_to_string(&self.path) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let fresh = MachineProfile::default();
                kept.profile = Some(fresh.clone());
                return Ok(fresh);
            }
            Err(source) => return Err(StoreError::Io { path: self.path.clone(), source }),
        };
        let (profile, unknown) = read(&text, &self.path)?;
        *kept = Kept { profile: Some(profile.clone()), unknown };
        Ok(profile)
    }

    fn write(&self, profile: &MachineProfile, unknown: &Map<String, Value>) -> Result<(), StoreError> {
        let (mut plain, fresh) = (profile.to_json(), MachineProfile::default().to_json());
        if let Some(fields) = plain.as_object_mut() {
            fields.retain(|name, value| !(LATER.contains(&name.as_str()) && fresh.get(name) == Some(value)));
        }
        let plain = merge(plain, &Value::Object(unknown.clone()));
        let part = self.path.with_extension("json.part");
        let saved = (|| {
            if let Some(folder) = self.path.parent() {
                fs::create_dir_all(folder)?;
            }
            let mut file = fs::File::create(&part)?;
            file.write_all(format!("{plain:#}\n").as_bytes())?;
            // on the disk itself before it takes its place: a calibration must outlive a power cut
            file.sync_all()?;
            drop(file);
            fs::rename(&part, &self.path)
        })();
        saved.map_err(|source| StoreError::Io { path: self.path.clone(), source })
    }
}
