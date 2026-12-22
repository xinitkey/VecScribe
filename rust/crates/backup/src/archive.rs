//! Opening a backup: nothing of it is unpacked before its directory was found to be harmless.

use std::collections::HashSet;
use std::fs::File;
use std::io::Read as _;
use std::path::Path;

use serde_json::Value;
use vecscribe_text::zip::{Archive, TOO_MANY};

use crate::names::{ABOUT, Part, is_noise, leads_out};
use crate::{BackupError, MAX_FILE, MAX_FILES, MAX_UNPACKED};

/// The number of the format that this program writes.
pub(crate) const FORMAT: u64 = 1;
/// Letters of a name, a title or a version that somebody else wrote and that is shown.
const SHOWN: usize = 120;

/// The bytes of a file that may be a backup.
pub(crate) fn load(file: &Path) -> Result<Vec<u8>, BackupError> {
    let file = File::open(file)?;
    if file.metadata()?.len() > MAX_FILE {
        return Err(BackupError::TooLarge);
    }
    let mut data = Vec::new();
    // it may grow meanwhile
    file.take(MAX_FILE + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE { Err(BackupError::TooLarge) } else { Ok(data) }
}

/// A backup whose directory was looked at.
pub(crate) struct Opened<'a> {
    archive: Archive<'a>,
    /// The version of the program that made it.
    pub(crate) version: String,
    /// When, in seconds since 1970; 0 when it does not say.
    pub(crate) made: u64,
}

impl<'a> Opened<'a> {
    pub(crate) fn new(data: &'a [u8]) -> Result<Self, BackupError> {
        if !data.starts_with(b"PK") {
            return Err(BackupError::NotABackup);
        }
        let archive = Archive::within(data, MAX_FILES)
            .map_err(|e| if e.message == TOO_MANY { BackupError::TooLarge } else { BackupError::Damaged })?;
        if let Some(name) = archive.names().find(|name| leads_out(name)) {
            return Err(BackupError::Unsafe(shown(name)));
        }
        if !archive.has(ABOUT) {
            return Err(BackupError::NotABackup);
        }
        if archive.is_encrypted() {
            return Err(BackupError::Encrypted);
        }
        let mut seen = HashSet::new();
        if !archive.names().all(|name| seen.insert(name)) {
            return Err(BackupError::Damaged);
        }
        let (mut packed, mut unpacked) = (0_u64, 0_u64);
        for name in archive.names() {
            let sizes = archive.size(name).and_then(|size| Ok((size, archive.packed(name)?)));
            let (size, taken) = sizes.map_err(|_| BackupError::Damaged)?;
            unpacked = unpacked.saturating_add(size);
            packed = packed.saturating_add(taken);
            if unpacked > MAX_UNPACKED || Part::named(name).is_some_and(|part| size.max(taken) > part.limit()) {
                return Err(BackupError::TooLarge);
            }
        }
        // members that lie over one another make much of little
        if packed > data.len() as u64 {
            return Err(BackupError::Damaged);
        }
        let mut opened = Self { archive, version: String::new(), made: 0 };
        let about: Value = serde_json::from_slice(&opened.read(ABOUT)?).map_err(|_| BackupError::Damaged)?;
        match about.get("format").and_then(Value::as_u64) {
            Some(1..=FORMAT) => {}
            Some(later) if later > FORMAT => return Err(BackupError::Newer),
            _ => return Err(BackupError::Damaged),
        }
        opened.version = shown(about.get("version").and_then(Value::as_str).unwrap_or_default());
        // no later than the year 9999, so that a date can be made of it
        opened.made = about.get("made").and_then(Value::as_u64).filter(|&made| made < 253_402_300_800).unwrap_or(0);
        Ok(opened)
    }

    /// The names of all but folders and what systems add by themselves, in order.
    pub(crate) fn names(&self) -> Vec<&str> {
        let mut names: Vec<&str> = self.archive.names().filter(|name| !is_noise(name)).collect();
        names.sort_unstable();
        names
    }

    /// The bytes of a member.
    pub(crate) fn read(&self, name: &str) -> Result<Vec<u8>, BackupError> {
        let data = self.archive.read(name).map_err(|_| BackupError::Damaged)?;
        let whole = self.archive.size(name).is_ok_and(|size| size == data.len() as u64);
        if whole { Ok(data) } else { Err(BackupError::Damaged) }
    }

    /// Whether every member can be read.
    pub(crate) fn is_whole(&self) -> bool {
        self.archive.names().all(|name| self.read(name).is_ok())
    }
}

/// Words that somebody else wrote, fit to be shown.
pub(crate) fn shown(words: &str) -> String {
    words.chars().filter(|c| !c.is_control()).take(SHOWN).collect()
}
