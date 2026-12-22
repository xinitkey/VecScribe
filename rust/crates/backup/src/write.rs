//! Making a backup.

use std::fs::{self, File};
use std::io::{BufWriter, Write as _};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};
use vecscribe_fonts::StrokeFont;
use vecscribe_machine::profile::ProfileStore;
use vecscribe_store::Preferences;
use vecscribe_store::notes::{NoteError, NoteStore, Place};
use vecscribe_text::picture::is_photo;

use crate::archive::{FORMAT, Opened, load, shown};
use crate::names::{ABOUT, DRAFT, FONTS, MACHINE, NOTES, PICTURES, PREFERENCES, TRASH, is_font, is_picture};
use crate::zip::{Packing, Writer};
use crate::{BackupError, MAX_FILE, MAX_FILES, MAX_ONE, MAX_SMALL, MAX_UNPACKED};

/// What was agreed to stands among the preferences, but is asked on every computer anew.
pub(crate) const AGREED: [&str; 3] = ["terms", "stats", "statsEdition"];

/// What a backup was made of.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Written {
    /// Notes in use.
    pub notes: usize,
    /// Notes in the trash.
    pub trash: usize,
    /// Pictures of the notes.
    pub pictures: usize,
    /// The person's own fonts.
    pub fonts: usize,
    /// Whether the calibration is in it.
    pub machine: bool,
    /// Bytes of the file.
    pub size: u64,
    /// Files that are not in it, by their names in the program's folder: damaged, too large, or not named by the program.
    pub left_out: Vec<String>,
}

/// Writes everything a person made into `target`. It is written beside it, read again, and only then put in its place: when
/// anything fails, an older backup of that name is still there and whole.
///
/// # Errors
///
/// When there is more than a backup may hold, and when the disk refuses.
pub fn write(home: &Path, target: &Path) -> Result<Written, BackupError> {
    write_within(home, target, MAX_FILE)
}

fn write_within(home: &Path, target: &Path, most: u64) -> Result<Written, BackupError> {
    let Some(name) = target.file_name().filter(|_| !target.is_dir()) else {
        return Err(BackupError::Io(format!("{} is no file", target.display())));
    };
    let mut part = name.to_owned();
    part.push(".part");
    let part = target.with_file_name(part);
    let done = fill(home, &part, most).and_then(|written| {
        // a backup that cannot be read is found out now, not when it is needed
        if !Opened::new(&load(&part)?)?.is_whole() {
            return Err(BackupError::Damaged);
        }
        fs::rename(&part, target)?;
        Ok(written)
    });
    if done.is_err() && part.is_file() {
        let _ = fs::remove_file(&part);
    }
    done
}

/// The file being written and how much may still go into it.
struct Filling {
    zip: Writer<BufWriter<File>>,
    unpacked: u64,
    most: u64,
}

impl Filling {
    fn add(&mut self, name: &str, data: &[u8], packing: Packing, changed: SystemTime) -> Result<(), BackupError> {
        self.unpacked += data.len() as u64;
        // looked at before, so that no more than this goes to the disk in vain, and after, as the name takes room too
        let fits = self.zip.count() < MAX_FILES && self.unpacked <= MAX_UNPACKED && self.zip.size() <= self.most;
        if !fits {
            return Err(BackupError::TooLarge);
        }
        self.zip.add(name, data, packing, changed)?;
        if self.zip.size() > self.most { Err(BackupError::TooLarge) } else { Ok(()) }
    }
}

fn fill(home: &Path, part: &Path, most: u64) -> Result<Written, BackupError> {
    let now = SystemTime::now();
    let mut filling = Filling { zip: Writer::new(BufWriter::new(File::create(part)?)), unpacked: 0, most };
    let mut written = Written::default();
    let made = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let about = json!({"program": "VecScribe", "format": FORMAT, "version": env!("CARGO_PKG_VERSION"), "made": made});
    filling.add(ABOUT, format!("{about:#}\n").as_bytes(), Packing::Smaller, now)?;

    let store = NoteStore::new(home.join(NOTES));
    // the trash after the notes: one that is thrown away meanwhile is found there
    for (place, folder) in [(Place::Notes, NOTES), (Place::Trash, TRASH)] {
        for id in store.ids(place) {
            let name = format!("{folder}/{id}.json");
            match store.file(&id, place) {
                Ok(note) if note.bytes().len() as u64 <= MAX_ONE => {
                    filling.add(&name, note.bytes(), Packing::Smaller, changed(&home.join(&name)))?;
                    *if place == Place::Notes { &mut written.notes } else { &mut written.trash } += 1;
                }
                Err(NoteError::NoNote) => {}
                _ => written.left_out.push(name),
            }
        }
    }
    let picture = |file: &str| is_picture(file);
    written.pictures = add_folder(&mut filling, home, PICTURES, picture, |_| true, &mut written.left_out)?;
    let font = |data: &[u8]| std::str::from_utf8(data).is_ok_and(|text| StrokeFont::from_text(text, "").is_ok());
    written.fonts = add_folder(&mut filling, home, FONTS, is_font, font, &mut written.left_out)?;

    let preferences = without_agreements(Preferences::new(home).get());
    for (name, values) in [(PREFERENCES, preferences), (DRAFT, Preferences::draft(home).get())] {
        if !values.is_empty() {
            let text = format!("{:#}\n", Value::Object(values));
            filling.add(name, text.as_bytes(), Packing::Smaller, changed(&home.join(name)))?;
        }
    }
    let machine = home.join(MACHINE);
    if machine.exists() {
        let data = small(&machine).filter(|data| std::str::from_utf8(data).is_ok_and(|t| ProfileStore::check(t).is_ok()));
        match data {
            Some(data) => {
                filling.add(MACHINE, &data, Packing::Smaller, changed(&machine))?;
                written.machine = true;
            }
            None => written.left_out.push(MACHINE.to_owned()),
        }
    }
    let mut out = filling.zip.finish()?;
    out.flush()?;
    let file = out.into_inner().map_err(|e| BackupError::from(e.into_error()))?;
    // on the disk itself before it takes the place of an older one
    file.sync_all()?;
    written.size = file.metadata()?.len();
    Ok(written)
}

/// Adds the files of a folder that the program named and that are fit, and tells how many.
fn add_folder(
    filling: &mut Filling,
    home: &Path,
    folder: &str,
    named: impl Fn(&str) -> bool,
    fit: impl Fn(&[u8]) -> bool,
    left_out: &mut Vec<String>,
) -> Result<usize, BackupError> {
    let entries = match fs::read_dir(home.join(folder)) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(e) => return Err(e.into()),
    };
    let mut files: Vec<String> = entries.filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned())).collect();
    files.sort_unstable();
    let mut count = 0;
    // hidden files are the system's, parts are those of a write that was cut short
    for file in files.into_iter().filter(|file| !file.starts_with('.') && !file.ends_with(".part")) {
        let (name, path) = (format!("{folder}/{file}"), home.join(folder).join(&file));
        let is_small = fs::metadata(&path).is_ok_and(|about| about.is_file() && about.len() <= MAX_ONE);
        let data = if named(&file) && is_small { fs::read(&path).ok() } else { None };
        match data.filter(|data| data.len() as u64 <= MAX_ONE && fit(data)) {
            Some(data) => {
                let packing = if is_photo(&file) { Packing::Stored } else { Packing::Smaller };
                filling.add(&name, &data, packing, changed(&path))?;
                count += 1;
            }
            None => left_out.push(shown(&name)),
        }
    }
    Ok(count)
}

/// The bytes of a file, unless there are more than a small one has.
pub(crate) fn small(path: &Path) -> Option<Vec<u8>> {
    let is_small = fs::metadata(path).is_ok_and(|about| about.is_file() && about.len() <= MAX_SMALL);
    is_small.then(|| fs::read(path).ok()).flatten()
}

pub(crate) fn without_agreements(mut preferences: Map<String, Value>) -> Map<String, Value> {
    preferences.retain(|key, _| !AGREED.contains(&key.as_str()));
    preferences
}

/// When a file was changed; one that does not tell counts as changed now.
fn changed(path: &Path) -> SystemTime {
    fs::metadata(path).and_then(|about| about.modified()).unwrap_or_else(|_| SystemTime::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_write_that_does_not_come_to_its_end_leaves_the_older_backup() {
        let home = std::env::temp_dir().join(format!("vecscribe-backup-cut-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(PICTURES)).expect("a folder");
        let target = home.join("backup.zip");
        let old = write(&home, &target).expect("written");
        assert_eq!((old.size, old.pictures), (fs::metadata(&target).expect("a file").len(), 0));
        let before = fs::read(&target).expect("a file");
        // the disk is full half way: here, no more may be written
        for n in 0..4 {
            fs::write(home.join(PICTURES).join(format!("a{n}.png")), vec![n; 3_000]).expect("written");
        }
        assert_eq!(write_within(&home, &target, 8_000), Err(BackupError::TooLarge));
        assert_eq!(fs::read(&target).expect("a file"), before);
        assert!(!home.join("backup.zip.part").exists(), "nothing half written stays");
        // the power went while one was written: its rest is in the way of nothing
        fs::write(home.join("backup.zip.part"), &before[..before.len() / 2]).expect("written");
        assert_eq!(fs::read(&target).expect("a file"), before);
        assert_eq!(write(&home, &target).expect("written").pictures, 4);
        assert!(!home.join("backup.zip.part").exists());
        assert!(Opened::new(&fs::read(&target).expect("a file")).is_ok_and(|o| o.is_whole()));
        // no place to write to
        fs::create_dir(home.join("other.zip.part")).expect("a folder");
        fs::write(home.join("other.zip"), b"older").expect("written");
        assert!(matches!(write(&home, &home.join("other.zip")), Err(BackupError::Io(_))));
        assert_eq!(fs::read(home.join("other.zip")).expect("a file"), b"older");
        assert!(matches!(write(&home, &home.join(PICTURES)), Err(BackupError::Io(_))), "a folder is not replaced");
        assert!(matches!(write(&home, &home.join("nowhere/a.zip")), Err(BackupError::Io(_))));
        let _ = fs::remove_dir_all(&home);
    }
}
