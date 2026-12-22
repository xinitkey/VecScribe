//! Looking into a backup, and putting back what is in it.
//!
//! Both take the same way, one of them without writing, so that what is told beforehand is what is done.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::Path;

use serde_json::{Map, Value};
use vecscribe_fonts::{EXTENSION, StrokeFont};
use vecscribe_machine::profile::{MachineProfile, ProfileStore};
use vecscribe_store::notes::{Brought, Format, MAX_NOTES, NoteError, NoteFile, NoteStore, Place, default_title, with_pictures};
use vecscribe_store::{Preferences, PreferencesError};

use crate::archive::{Opened, load, shown};
use crate::names::{DRAFT, FONTS, LONGEST_NAME, MACHINE, NOTES, PICTURES, Part};
use crate::write::{small, without_agreements};
use crate::{BackupError, Lang, Refused, Why};

/// Whether the calibration is taken from a backup. That of another plotter can break a sheet or a pen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Calibration {
    /// Only when this computer has none.
    #[default]
    IfMissing,
    /// Also instead of the one that is here, which is kept beside it: the person asked for it.
    Replace,
}

/// What a backup has of one kind, or what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tally {
    /// Not here before: the titles of the notes, the names of the files.
    pub new: Vec<String>,
    /// Another one is here in its place and stays; these are added beside it: the titles or names they get.
    pub different: Vec<String>,
    /// Here already.
    pub same: usize,
}

/// What a backup has of the calibration, or what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Machine {
    /// There is none in the backup.
    #[default]
    None,
    /// This computer had none.
    New,
    /// It is here already.
    Same,
    /// Another one is here, and stays.
    Kept,
    /// Another one was here; it is in the file of this name now, in the program's folder.
    Replaced(String),
}

/// What a backup has of the text being written, or what became of it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Draft {
    /// There is none in the backup.
    #[default]
    None,
    /// Nothing was being written here: it is the text being written again.
    New,
    /// It is here already, as the text being written or as a note.
    Same,
    /// Another text is being written here, and stays; this one becomes a note with this title.
    Note(String),
}

/// What is in a backup and how it compares with this computer ([`look`]), or what became of it ([`restore`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Report {
    /// When the backup was made, in seconds since 1970; 0 when it does not say.
    pub made: u64,
    /// The version of the program that made it.
    pub version: String,
    /// Notes in use.
    pub notes: Tally,
    /// Notes in the trash. Their month there begins anew.
    pub trash: Tally,
    /// Notes in use in the backup that lie in the trash here: they stay there, and can be taken out of it.
    pub thrown_away: Vec<String>,
    /// Pictures of the notes.
    pub pictures: Tally,
    /// The person's own fonts.
    pub fonts: Tally,
    /// Whether the choices of the window are in the backup.
    pub settings: bool,
    /// Names of the choices that this computer does not have; those it has stay.
    pub preferences: Vec<String>,
    /// The text being written.
    pub draft: Draft,
    /// The calibration of the plotter.
    pub machine: Machine,
    /// What is not restored, and why.
    pub refused: Vec<Refused>,
    /// Why it was not gone on with; what was added until then stays and is whole.
    pub stopped: Option<BackupError>,
}

/// Tells what is in a backup and what [`restore`] would do with it, without changing anything.
///
/// # Errors
///
/// When it is no backup, a damaged one, or one that is not safe to open.
pub fn look(file: &Path, home: &Path, lang: Lang, calibration: Calibration) -> Result<Report, BackupError> {
    walk(file, home, lang, calibration, false)
}

/// Adds what is in a backup to what is in the program's folder. Nothing that is there is deleted or written over, but for
/// the calibration when that is asked for. Done twice, it adds everything once.
///
/// The program must read its files again afterwards: a [`ProfileStore`] and a window keep what they have read.
///
/// # Errors
///
/// As [`look`]; nothing was changed then. A failure later on is in [`Report::stopped`].
pub fn restore(file: &Path, home: &Path, lang: Lang, calibration: Calibration) -> Result<Report, BackupError> {
    walk(file, home, lang, calibration, true)
}

fn walk(file: &Path, home: &Path, lang: Lang, calibration: Calibration, act: bool) -> Result<Report, BackupError> {
    let data = load(file)?;
    let backup = Opened::new(&data)?;
    let store = NoteStore::new(home.join(NOTES));
    let mut walk = Walk {
        home,
        lang,
        act,
        room: MAX_NOTES.saturating_sub(store.ids(Place::Notes).len()),
        store,
        report: Report { made: backup.made, version: backup.version.clone(), ..Report::default() },
        pictures: HashMap::new(),
        fonts: HashMap::new(),
        notes: HashMap::new(),
        draft: backup.read(DRAFT).ok().and_then(|data| object(&data)).and_then(|draft| text_of(&draft)),
        draft_is_a_note: false,
    };
    walk.report.stopped = walk.all(&backup, calibration).err();
    Ok(walk.report)
}

struct Walk<'a> {
    home: &'a Path,
    lang: Lang,
    /// Whether anything is written.
    act: bool,
    store: NoteStore,
    /// How many notes still fit in.
    room: usize,
    report: Report,
    /// Pictures that got another name here.
    pictures: HashMap<String, String>,
    /// Fonts that got another name here.
    fonts: HashMap<String, String>,
    /// The notes in use of the backup, and what they are called here.
    notes: HashMap<String, String>,
    /// The text that was being written, and whether a note of the backup has it.
    draft: Option<String>,
    draft_is_a_note: bool,
}

/// Where a file goes in a folder in which nothing is written over.
enum Spot {
    /// It is here under this name.
    Here(String),
    /// It may be written under this name.
    Free(String),
}

impl Walk<'_> {
    fn all(&mut self, backup: &Opened, calibration: Calibration) -> Result<(), BackupError> {
        let mut parts = Vec::new();
        for name in backup.names() {
            match Part::named(name) {
                Some(part) => parts.push((order(part), name, part)),
                None => self.refuse(name, Why::Unknown),
            }
        }
        // the pictures before the notes that mention them, the notes before the draft that belongs to one of them
        parts.sort_by_key(|&(order, ..)| order);
        for (_, name, part) in parts {
            let Ok(data) = backup.read(name) else {
                self.refuse(name, Why::Damaged);
                continue;
            };
            match part {
                Part::About => {}
                Part::Font(file) => self.font(name, file, &data)?,
                Part::Picture(file) => self.picture(file, &data)?,
                Part::Note(id) => self.note(name, id, data, Place::Notes)?,
                Part::Trash(id) => self.note(name, id, data, Place::Trash)?,
                Part::Draft => self.draft(name, &data)?,
                Part::Preferences => self.preferences(name, &data)?,
                Part::Machine => self.machine(name, &data, calibration)?,
            }
        }
        Ok(())
    }

    fn refuse(&mut self, name: &str, why: Why) {
        self.report.refused.push(Refused { name: shown(name), why });
    }

    fn font(&mut self, name: &str, file: &str, data: &[u8]) -> Result<(), BackupError> {
        let fit = std::str::from_utf8(data).is_ok_and(|text| StrokeFont::from_text(text, file).is_ok());
        if !fit {
            self.refuse(name, Why::Damaged);
            return Ok(());
        }
        if let Some(other) = add_file(&self.home.join(FONTS), file, data, self.act, &mut self.report.fonts)? {
            let id = |file: &str| file.strip_suffix(EXTENSION).unwrap_or(file).to_owned();
            self.fonts.insert(id(file), id(&other));
        }
        Ok(())
    }

    fn picture(&mut self, file: &str, data: &[u8]) -> Result<(), BackupError> {
        if let Some(other) = add_file(&self.home.join(PICTURES), file, data, self.act, &mut self.report.pictures)? {
            self.pictures.insert(file.to_owned(), other);
        }
        Ok(())
    }

    fn note(&mut self, name: &str, id: &str, data: Vec<u8>, place: Place) -> Result<(), BackupError> {
        let file = match NoteFile::new(id, data) {
            Ok(file) => file,
            Err(e) => {
                self.refuse(name, if e == NoteError::TooLong { Why::TooLong } else { Why::Damaged });
                return Ok(());
            }
        };
        let title = shown(&file.title());
        // as it was in the backup it may be here already, though a picture it mentions has another name now
        let brought = match self.store.would_bring(&file, self.lang.mark()) {
            same @ Brought::Same(..) => same,
            _ => match self.bring(&file.with_pictures(&self.pictures), place)? {
                Some(brought) => brought,
                None => {
                    self.refuse(&title, Why::TooMany);
                    return Ok(());
                }
            },
        };
        let tally = if place == Place::Notes { &mut self.report.notes } else { &mut self.report.trash };
        let here = match brought {
            Brought::Added => {
                tally.new.push(title);
                id.to_owned()
            }
            Brought::Copied(id, title) => {
                tally.different.push(title);
                id
            }
            Brought::Same(_, Place::Trash) if place == Place::Notes => {
                self.report.thrown_away.push(title);
                return Ok(());
            }
            Brought::Same(id, _) => {
                tally.same += 1;
                id
            }
        };
        if place == Place::Notes {
            self.notes.insert(id.to_owned(), here);
            self.draft_is_a_note |= self.draft.as_deref() == Some(file.text());
        }
        Ok(())
    }

    /// Adds a note, or tells what would become of it; none when there is no room for it.
    fn bring(&mut self, file: &NoteFile, place: Place) -> Result<Option<Brought>, BackupError> {
        let expected = self.store.would_bring(file, self.lang.mark());
        if matches!(expected, Brought::Same(..)) {
            return Ok(Some(expected));
        }
        if place == Place::Notes {
            if self.room == 0 {
                return Ok(None);
            }
            self.room -= 1;
        }
        if !self.act {
            return Ok(Some(expected));
        }
        match self.store.bring(file, place, self.lang.mark()) {
            Ok(brought) => Ok(Some(brought)),
            Err(NoteError::TooMany) => Ok(None),
            Err(e) => Err(BackupError::Io(e.to_string())),
        }
    }

    fn draft(&mut self, name: &str, data: &[u8]) -> Result<(), BackupError> {
        let Some(mut draft) = object(data) else {
            self.refuse(name, Why::Damaged);
            return Ok(());
        };
        let Some(text) = text_of(&draft) else { return Ok(()) };
        let renamed = with_pictures(&text, &self.pictures);
        let kept = Preferences::draft(self.home);
        let here = kept.get();
        let here = here.get("text").and_then(Value::as_str).unwrap_or_default();
        if here.trim().is_empty() {
            // the note of its id may be another one here, and the text would be written over it
            let note = draft.get("note").and_then(Value::as_str).and_then(|id| self.notes.get(id));
            draft.insert("note".to_owned(), note.map_or(Value::Null, |id| id.as_str().into()));
            draft.insert("text".to_owned(), renamed.into());
            if self.update(&kept, name, draft)? {
                self.report.draft = Draft::New;
            }
            return Ok(());
        }
        let is_it = |other: &str| other == text || other == renamed;
        let mut notes = self.store.ids(Place::Notes).into_iter().filter_map(|id| self.store.file(&id, Place::Notes).ok());
        if is_it(here) || self.draft_is_a_note || notes.any(|note| is_it(note.text())) {
            self.report.draft = Draft::Same;
            return Ok(());
        }
        let title = format!("{}{}", default_title(&renamed), self.lang.mark());
        let format = Format::named(draft.get("format").and_then(Value::as_str));
        let Ok(file) = NoteFile::of_text(&title, &renamed, format, self.report.made as f64) else {
            // no note is as long as a draft may be
            self.refuse(name, Why::TooLong);
            return Ok(());
        };
        match self.bring(&file, Place::Notes)? {
            Some(Brought::Same(..)) => self.report.draft = Draft::Same,
            Some(_) => self.report.draft = Draft::Note(shown(title.trim())),
            None => self.refuse(name, Why::TooMany),
        }
        Ok(())
    }

    fn preferences(&mut self, name: &str, data: &[u8]) -> Result<(), BackupError> {
        let Some(mut patch) = object(data).map(without_agreements) else {
            self.refuse(name, Why::Damaged);
            return Ok(());
        };
        self.report.settings = true;
        let kept = Preferences::new(self.home);
        let here = kept.get();
        patch.retain(|key, _| !here.contains_key(key));
        if let Some(font) = patch.get_mut("font")
            && let Some(other) = font.as_str().and_then(|id| self.fonts.get(id))
        {
            *font = other.as_str().into();
        }
        let names: Vec<String> = patch.keys().map(|key| shown(key)).collect();
        if !patch.is_empty() && self.update(&kept, name, patch)? {
            self.report.preferences = names;
        }
        Ok(())
    }

    /// Remembers values, or would; false when they are refused.
    fn update(&mut self, kept: &Preferences, name: &str, patch: Map<String, Value>) -> Result<bool, BackupError> {
        if !self.act {
            return Ok(true);
        }
        match kept.update(patch) {
            Ok(_) => Ok(true),
            Err(PreferencesError::Io(e)) => Err(e.into()),
            Err(_) => {
                self.refuse(name, Why::TooMuch);
                Ok(false)
            }
        }
    }

    fn machine(&mut self, name: &str, data: &[u8], calibration: Calibration) -> Result<(), BackupError> {
        let Some(profile) = profile(data) else {
            self.refuse(name, Why::Damaged);
            return Ok(());
        };
        let path = self.home.join(MACHINE);
        self.report.machine = if !is_there(&path) {
            if self.act {
                put(&path, data)?;
            }
            Machine::New
        } else if small(&path).and_then(|here| self::profile(&here)) == Some(profile) {
            Machine::Same
        } else if calibration == Calibration::IfMissing {
            Machine::Kept
        } else {
            let free = (1..1000)
                .map(|n| if n == 1 { "profile.before.json".to_owned() } else { format!("profile.before-{n}.json") })
                .find(|name| !is_there(&self.home.join(name)))
                .ok_or_else(|| BackupError::Io("too many calibrations put aside".to_owned()))?;
            if self.act {
                // a copy and not a move, so that there is a calibration at any moment
                put(&self.home.join(&free), &fs::read(&path)?)?;
                put(&path, data)?;
            }
            Machine::Replaced(free)
        };
        Ok(())
    }
}

/// The parts that others refer to come first.
fn order(part: Part) -> u8 {
    match part {
        Part::About | Part::Font(_) | Part::Picture(_) => 0,
        Part::Note(_) => 1,
        Part::Trash(_) => 2,
        Part::Draft => 3,
        Part::Preferences => 4,
        Part::Machine => 5,
    }
}

fn object(data: &[u8]) -> Option<Map<String, Value>> {
    match serde_json::from_slice(data) {
        Ok(Value::Object(values)) => Some(values),
        _ => None,
    }
}

/// The text of a draft, unless there is nothing in it.
fn text_of(draft: &Map<String, Value>) -> Option<String> {
    draft.get("text").and_then(Value::as_str).filter(|text| !text.trim().is_empty()).map(str::to_owned)
}

fn profile(data: &[u8]) -> Option<MachineProfile> {
    ProfileStore::check(std::str::from_utf8(data).ok()?).ok()
}

/// Adds a file to a folder unless it is there, and tells its name when it had to get another one.
fn add_file(folder: &Path, file: &str, data: &[u8], act: bool, tally: &mut Tally) -> Result<Option<String>, BackupError> {
    let name = match spot(folder, file, data)? {
        Spot::Here(name) => {
            tally.same += 1;
            name
        }
        Spot::Free(name) => {
            if act {
                put(&folder.join(&name), data)?;
            }
            if name == file { &mut tally.new } else { &mut tally.different }.push(name.clone());
            name
        }
    };
    Ok((name != file).then_some(name))
}

/// The file's own name, else the next one with a number, as the program itself names pictures.
fn spot(folder: &Path, file: &str, data: &[u8]) -> Result<Spot, BackupError> {
    let (stem, ending) = file.split_at(file.rfind('.').unwrap_or(file.len()));
    for n in 1..1000 {
        let name = if n == 1 {
            file.to_owned()
        } else {
            let number = format!("-{n}");
            let stem: String = stem.chars().take(LONGEST_NAME - number.len()).collect();
            format!("{stem}{number}{ending}")
        };
        let path = folder.join(&name);
        if !is_there(&path) {
            return Ok(Spot::Free(name));
        }
        // no need to read a file of another length
        let as_long = fs::metadata(&path).is_ok_and(|about| about.is_file() && about.len() == data.len() as u64);
        if as_long && fs::read(&path).is_ok_and(|here| here == data) {
            return Ok(Spot::Here(name));
        }
    }
    Err(BackupError::Io(format!("too many files named {}", shown(file))))
}

/// Also when it is a link that leads nowhere.
fn is_there(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Writes a file beside its place and then into it, so that it is there whole or not at all.
fn put(path: &Path, data: &[u8]) -> Result<(), BackupError> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = Path::new(&part);
    let written = File::create(part).and_then(|mut file| {
        file.write_all(data)?;
        file.sync_all()
    });
    let placed = written.and_then(|()| fs::rename(part, path));
    if placed.is_err() {
        let _ = fs::remove_file(part);
    }
    Ok(placed?)
}
