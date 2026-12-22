//! My notes: texts kept by name, each with its earlier versions.
//!
//! One JSON file per note, so a damaged file loses one note and never the rest. A note that is removed waits in a trash
//! folder for a month.

mod bring;
mod search;

use std::cmp::Ordering;
use std::fmt;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Map, Value, json};

use crate::files::{changed_at, replace_for_good, seconds_now, touch};
pub use bring::{Brought, NoteFile, with_pictures};
pub use search::{Found, Snippet};

/// Bytes of one text.
pub const MAX_TEXT: usize = 2 * 1024 * 1024;
/// Notes outside the trash.
pub const MAX_NOTES: usize = 500;
/// Versions of a note.
pub const MAX_VERSIONS: usize = 30;
/// How seldom typing makes a version, seconds.
const VERSION_EVERY: f64 = 600.0;
/// Two windows typing into one note must not make a version at each key, seconds.
const CLASH_EVERY: f64 = 60.0;
const TRASH_DAYS: f64 = 30.0;
const TITLE_LENGTH: usize = 60;
const LONGEST_TITLE: usize = 120;
/// Characters of the start of a version that a list shows.
const START: usize = 200;

/// A refused request; its code is the same as in the Python version, for the window to translate.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NoteError {
    /// No note of this name, or no name of a note.
    NoNote,
    /// The note has no such version.
    NoVersion,
    /// The file of the note cannot be read.
    Damaged(String),
    /// The text is longer than any note may be.
    TooLong,
    /// There are as many notes as there may be.
    TooMany,
    /// The disk refused.
    Io(String),
}

impl NoteError {
    /// The name of the refusal.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoNote => "no_note",
            Self::NoVersion => "no_version",
            Self::Damaged(_) => "note_damaged",
            Self::TooLong => "note_too_long",
            Self::TooMany => "too_many_notes",
            Self::Io(_) => "note",
        }
    }
}

impl fmt::Display for NoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoNote => write!(f, "no such note"),
            Self::NoVersion => write!(f, "no such version"),
            Self::Damaged(id) => write!(f, "the note {id} is damaged"),
            Self::TooLong => write!(f, "the note is too long"),
            Self::TooMany => write!(f, "too many notes"),
            Self::Io(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for NoteError {}

fn io(e: impl fmt::Display) -> NoteError {
    NoteError::Io(e.to_string())
}

/// How a text is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Format {
    /// Marks for headings, lists, formulas and pictures.
    #[default]
    Markdown,
    /// Plain text.
    Plain,
}

impl Format {
    /// Anything that is not known is Markdown.
    #[must_use]
    pub fn named(name: Option<&str>) -> Self {
        if name == Some("plain") { Self::Plain } else { Self::Markdown }
    }

    /// Its name in the files.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Plain => "plain",
        }
    }
}

/// An earlier text of a note.
#[derive(Debug, Clone, PartialEq)]
pub struct Version {
    /// Its number, never used twice in a note.
    pub n: i64,
    /// When it was kept, seconds since 1970.
    pub at: f64,
    /// The text.
    pub text: String,
    /// How it is written.
    pub format: Format,
}

/// What a list shows of a version.
#[derive(Debug, Clone, PartialEq)]
pub struct VersionSummary {
    /// Its number.
    pub n: i64,
    /// When it was kept.
    pub at: f64,
    /// Characters of its text.
    pub size: usize,
    /// Its first 200 characters.
    pub start: String,
    /// How it is written.
    pub format: Format,
}

#[derive(Debug, Clone, PartialEq)]
struct Note {
    id: String,
    title: String,
    text: String,
    format: Format,
    created: f64,
    changed: f64,
    rev: i64,
    versions: Vec<Version>,
    next: i64,
}

/// What a list shows of a note.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// By what it is asked for.
    pub id: String,
    /// Its title, or the first words of it.
    pub title: String,
    /// Whether the title was given.
    pub custom: bool,
    /// When the text was last changed.
    pub changed: f64,
    /// Characters of its text.
    pub size: usize,
    /// How often the text was changed.
    pub rev: i64,
    /// How it is written.
    pub format: Format,
    /// How many versions it has.
    pub versions: usize,
    /// When it was put in the trash.
    pub deleted: Option<f64>,
}

/// A note with its text.
#[derive(Debug, Clone, PartialEq)]
pub struct FullNote {
    /// What a list shows of it.
    pub summary: Summary,
    /// The text.
    pub text: String,
}

/// A clock, seconds since 1970; tests use their own.
pub type Clock = Arc<dyn Fn() -> f64 + Send + Sync>;

/// The notes in a folder; may be used from several threads.
pub struct NoteStore {
    folder: PathBuf,
    trash: PathBuf,
    clock: Clock,
    lock: Mutex<()>,
    texts: Mutex<search::Texts>,
}

impl fmt::Debug for NoteStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NoteStore").field("folder", &self.folder).finish_non_exhaustive()
    }
}

/// What a save is asked to do besides keeping the text.
#[derive(Debug, Clone, Default)]
pub struct Save {
    /// None keeps the title; an empty one gives the first words.
    pub title: Option<String>,
    /// The text is also kept as a version.
    pub snapshot: bool,
    /// The revision the writer saw; when the note has moved on, the text that is overwritten is kept as a version.
    pub seen: Option<i64>,
}

impl NoteStore {
    /// The notes of a folder, which need not be there.
    #[must_use]
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self::with_clock(folder, Arc::new(seconds_now))
    }

    /// The same with a clock of its own.
    #[must_use]
    pub fn with_clock(folder: impl Into<PathBuf>, clock: Clock) -> Self {
        let folder = folder.into();
        Self { trash: folder.join("trash"), folder, clock, lock: Mutex::new(()), texts: Mutex::default() }
    }

    fn lock(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().expect("no thread panics while it holds the notes")
    }

    /// Newest first; damaged files are left out.
    #[must_use]
    pub fn list(&self, trash: Place) -> Vec<Summary> {
        let _one = self.lock();
        let mut found: Vec<Summary> = files(self.folder_of(trash))
            .into_iter()
            .filter_map(|(_, path)| {
                let note = read(&path).ok()?;
                let deleted = if trash == Place::Trash { Some(changed_at(&path).ok()?) } else { None };
                Some(summary(&note, deleted))
            })
            .collect();
        found.sort_by(newest_first);
        found
    }

    fn folder_of(&self, place: Place) -> &Path {
        if place == Place::Trash { &self.trash } else { &self.folder }
    }

    /// A note with its text.
    ///
    /// # Errors
    ///
    /// When there is none, and when it is damaged.
    pub fn get(&self, id: &str) -> Result<FullNote, NoteError> {
        let _one = self.lock();
        let note = read(&self.path(id, Place::Notes)?)?;
        Ok(FullNote { summary: summary(&note, None), text: note.text })
    }

    /// The versions, newest first, with a short start of each text.
    ///
    /// # Errors
    ///
    /// When there is no such note, and when it is damaged.
    pub fn versions(&self, id: &str) -> Result<Vec<VersionSummary>, NoteError> {
        let _one = self.lock();
        let note = read(&self.path(id, Place::Notes)?)?;
        let list = note.versions.iter().rev().map(|v| VersionSummary {
            n: v.n,
            at: v.at,
            size: v.text.chars().count(),
            start: v.text.chars().take(START).collect(),
            format: v.format,
        });
        Ok(list.collect())
    }

    /// One version.
    ///
    /// # Errors
    ///
    /// When there is no such note or version, and when the note is damaged.
    pub fn version(&self, id: &str, n: i64) -> Result<Version, NoteError> {
        let _one = self.lock();
        let note = read(&self.path(id, Place::Notes)?)?;
        note.versions.into_iter().find(|v| v.n == n).ok_or(NoteError::NoVersion)
    }

    /// The names of the pictures that any note, version or note in the trash mentions, one to a line.
    #[must_use]
    pub fn pictures(&self) -> String {
        let _one = self.lock();
        let notes = [&self.folder, &self.trash].into_iter().flat_map(|f| files(f)).filter_map(|(_, p)| read(&p).ok());
        let texts: Vec<String> =
            notes.flat_map(|n| std::iter::once(n.text).chain(n.versions.into_iter().map(|v| v.text))).collect();
        let names: Vec<&str> = texts.iter().flat_map(|t| picture_names(t)).collect();
        names.join("\n")
    }

    /// Makes a note (no id) or replaces its text.
    ///
    /// # Errors
    ///
    /// For a text too long, too many notes, a note that is not there or damaged, and when it cannot be written.
    pub fn save(&self, id: Option<&str>, text: &str, format: Format, asked: Save) -> Result<Summary, NoteError> {
        if text.len() > MAX_TEXT {
            return Err(NoteError::TooLong);
        }
        let _one = self.lock();
        let stamp = (self.clock)();
        let (mut note, fresh) = match id {
            None => {
                if files(&self.folder).len() >= MAX_NOTES {
                    return Err(NoteError::TooMany);
                }
                let note = Note {
                    id: self.new_id()?,
                    title: String::new(),
                    text: String::new(),
                    format,
                    created: stamp,
                    changed: stamp,
                    rev: 0,
                    versions: Vec::new(),
                    next: 1,
                };
                (note, true)
            }
            Some(id) => (read(&self.path(id, Place::Notes)?)?, false),
        };
        let changes = text != note.text;
        if changes && !fresh {
            let since = note.versions.last().map_or(VERSION_EVERY + 1.0, |v| stamp - v.at);
            let moved = asked.seen.is_some_and(|seen| seen != note.rev);
            if since > VERSION_EVERY || (moved && since > CLASH_EVERY) {
                let (old, old_format) = (note.text.clone(), note.format);
                keep(&mut note, old, old_format, stamp);
            }
        }
        note.text = text.to_owned();
        note.format = format;
        if let Some(title) = &asked.title {
            note.title = clean_title(title);
        }
        if changes {
            note.rev += 1;
            note.changed = stamp;
        }
        if asked.snapshot {
            keep(&mut note, text.to_owned(), format, stamp);
        }
        write(&self.folder, &note)?;
        self.empty_trash(stamp);
        Ok(summary(&note, None))
    }

    /// Gives a note another title.
    ///
    /// # Errors
    ///
    /// When there is no such note, it is damaged, or it cannot be written.
    pub fn rename(&self, id: &str, title: &str) -> Result<Summary, NoteError> {
        let _one = self.lock();
        let mut note = read(&self.path(id, Place::Notes)?)?;
        note.title = clean_title(title);
        write(&self.folder, &note)?;
        Ok(summary(&note, None))
    }

    /// A note of its own with the same text; the versions stay with the first.
    ///
    /// # Errors
    ///
    /// As [`Self::save`].
    pub fn duplicate(&self, id: &str, title: Option<&str>) -> Result<Summary, NoteError> {
        let note = {
            let _one = self.lock();
            read(&self.path(id, Place::Notes)?)?
        };
        let title = title.map_or(note.title, str::to_owned);
        self.save(None, &note.text, note.format, Save { title: Some(title), ..Save::default() })
    }

    /// To the trash; [`Self::restore`] brings it back.
    ///
    /// # Errors
    ///
    /// When there is no such note, and when it cannot be moved.
    pub fn remove(&self, id: &str) -> Result<(), NoteError> {
        let _one = self.lock();
        let path = self.path(id, Place::Notes)?;
        if !path.is_file() {
            return Err(NoteError::NoNote);
        }
        fs::create_dir_all(&self.trash).map_err(io)?;
        let target = self.trash.join(format!("{id}.json"));
        // the month in the trash begins now; before the move, or an old note could be taken for one long in the trash
        touch(&path).map_err(io)?;
        fs::rename(&path, &target).map_err(io)
    }

    /// Out of the trash.
    ///
    /// # Errors
    ///
    /// When there is no such note in the trash, there are too many notes, or it cannot be moved.
    pub fn restore(&self, id: &str) -> Result<Summary, NoteError> {
        let _one = self.lock();
        let path = self.path(id, Place::Trash)?;
        if !path.is_file() {
            return Err(NoteError::NoNote);
        }
        if files(&self.folder).len() >= MAX_NOTES {
            return Err(NoteError::TooMany);
        }
        let note = read(&path)?;
        fs::create_dir_all(&self.folder).map_err(io)?;
        fs::rename(&path, self.folder.join(format!("{id}.json"))).map_err(io)?;
        Ok(summary(&note, None))
    }

    fn path(&self, id: &str, place: Place) -> Result<PathBuf, NoteError> {
        if !is_id(id) {
            return Err(NoteError::NoNote);
        }
        Ok(self.folder_of(place).join(format!("{id}.json")))
    }

    fn new_id(&self) -> Result<String, NoteError> {
        loop {
            let mut bytes = [0u8; 8];
            getrandom::fill(&mut bytes).map_err(io)?;
            let id: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
            let name = format!("{id}.json");
            if !self.folder.join(&name).exists() && !self.trash.join(&name).exists() {
                return Ok(id);
            }
        }
    }

    fn empty_trash(&self, stamp: f64) {
        for (_, path) in files(&self.trash) {
            if changed_at(&path).is_ok_and(|at| at < stamp - TRASH_DAYS * 86_400.0) {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// Notes or the trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The notes in use.
    Notes,
    /// Those that were removed.
    Trash,
}

/// The order of the lists: the note changed last comes first.
fn newest_first(a: &Summary, b: &Summary) -> Ordering {
    b.changed.total_cmp(&a.changed).then_with(|| a.id.cmp(&b.id))
}

/// Sixteen small hexadecimal digits, so that no name leads out of the folder.
fn is_id(id: &str) -> bool {
    id.len() == 16 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn files(folder: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let ids = entries.filter_map(|e| {
        let path = e.ok()?.path();
        let id = path.file_name()?.to_str()?.strip_suffix(".json")?.to_owned();
        is_id(&id).then_some((id, path))
    });
    ids.collect()
}

fn read(path: &Path) -> Result<Note, NoteError> {
    let id = path.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
    let damaged = || NoteError::Damaged(id.clone());
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(NoteError::NoNote),
        Err(_) => return Err(damaged()),
    };
    parsed(&text, &id).ok_or_else(damaged)
}

/// The note in the text of a file.
fn parsed(text: &str, id: &str) -> Option<Note> {
    let data: Value = serde_json::from_str(text).ok()?;
    note_of(data.as_object()?, id)
}

/// As the Python version reads them; a whole number may also be written as a fraction or a word.
fn note_of(data: &Map<String, Value>, id: &str) -> Option<Note> {
    let number = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok());
    let whole = |v: &Value| v.as_i64().or_else(|| number(v).filter(|v| v.is_finite()).map(|v| v.trunc() as i64));
    let format = |v: &Map<String, Value>| Format::named(v.get("format").and_then(Value::as_str));
    if data.get("id")?.as_str()? != id {
        return None;
    }
    let text = data.get("text")?.as_str()?.to_owned();
    let versions = match data.get("versions") {
        None => Vec::new(),
        Some(list) => list
            .as_array()?
            .iter()
            .map(|v| {
                let v = v.as_object()?;
                Some(Version {
                    n: whole(v.get("n")?)?,
                    at: number(v.get("at")?)?,
                    text: v.get("text")?.as_str()?.to_owned(),
                    format: format(v),
                })
            })
            .collect::<Option<Vec<_>>>()?,
    };
    let or = |name: &str, default: f64| data.get(name).map_or(Some(default), number);
    let next = data.get("next").map_or(Some(1), whole)?;
    Some(Note {
        id: id.to_owned(),
        title: data.get("title").map_or(Some(String::new()), |t| t.as_str().map(str::to_owned))?,
        text,
        format: format(data),
        created: or("created", 0.0)?,
        changed: or("changed", 0.0)?,
        rev: data.get("rev").map_or(Some(0), whole)?,
        next: versions.iter().map(|v| v.n.saturating_add(1)).fold(next, i64::max),
        versions,
    })
}

fn write(folder: &Path, note: &Note) -> Result<(), NoteError> {
    write_file(folder, &note.id, &file_of(note))
}

/// The text of a note's file.
fn file_of(note: &Note) -> String {
    let versions: Vec<Value> =
        note.versions.iter().map(|v| json!({"n": v.n, "at": v.at, "text": v.text, "format": v.format.name()})).collect();
    let data = json!({"id": note.id, "title": note.title, "text": note.text, "format": note.format.name(),
                      "created": note.created, "changed": note.changed, "rev": note.rev, "versions": versions,
                      "next": note.next});
    data.to_string()
}

fn write_file(folder: &Path, id: &str, text: &str) -> Result<(), NoteError> {
    replace_for_good(&folder.join(format!("{id}.json")), text, &folder.join(format!("{id}.part"))).map_err(io)
}

/// A version, unless the same text is the last one or there is nothing in it.
fn keep(note: &mut Note, text: String, format: Format, stamp: f64) {
    if text.trim().is_empty() || note.versions.last().is_some_and(|v| v.text == text) {
        return;
    }
    note.versions.push(Version { n: note.next, at: stamp, text, format });
    note.next += 1;
    let extra = note.versions.len().saturating_sub(MAX_VERSIONS);
    note.versions.drain(..extra);
}

fn summary(note: &Note, deleted: Option<f64>) -> Summary {
    Summary {
        id: note.id.clone(),
        title: if note.title.is_empty() { default_title(&note.text) } else { note.title.clone() },
        custom: !note.title.is_empty(),
        changed: note.changed,
        size: note.text.chars().count(),
        rev: note.rev,
        format: note.format,
        versions: note.versions.len(),
        deleted,
    }
}

fn clean_title(title: &str) -> String {
    words(title).join(" ").chars().take(LONGEST_TITLE).collect()
}

/// Words as Python's `str.split()` finds them.
fn words(text: &str) -> Vec<&str> {
    text.split(is_space).filter(|w| !w.is_empty()).collect()
}

/// Python's whitespace, which also has the separators of files, groups, records and units.
fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// Python's line ends.
fn is_line_end(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Lines as Python's `str.splitlines()` gives them.
fn lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        match rest.char_indices().find(|&(_, c)| is_line_end(c)) {
            Some((at, c)) => {
                out.push(&rest[..at]);
                let skip = if rest[at..].starts_with("\r\n") { 2 } else { c.len_utf8() };
                rest = &rest[at + skip..];
            }
            None => {
                out.push(rest);
                break;
            }
        }
    }
    out
}

/// The first heading, else the first words, without the marks of Markdown; at most 60 characters.
#[must_use]
pub fn default_title(text: &str) -> String {
    let all = lines(text);
    let heading = all.iter().filter(|l| l.trim_start_matches(is_space).starts_with('#')).map(|l| plain(l));
    let title = heading.into_iter().find(|h| !h.is_empty());
    let title = title.or_else(|| all.iter().map(|l| plain(l)).find(|l| !l.is_empty())).unwrap_or_default();
    let length = title.chars().count();
    if length <= TITLE_LENGTH {
        return title;
    }
    let cut: String = title.chars().take(TITLE_LENGTH - 1).collect();
    let later: String = cut.chars().skip(TITLE_LENGTH / 2).collect();
    let cut = if later.contains(' ') { cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head) } else { &cut };
    format!("{}…", cut.trim_end_matches([' ', ',', '.', ';', ':', '-']))
}

/// A line of Markdown as words.
fn plain(line: &str) -> String {
    let line = without_pictures(line);
    let line = links_as_words(&line);
    let line = without_mark(&line);
    let line: String = line.chars().filter(|c| !matches!(c, '*' | '_' | '`' | '~' | '$' | '|' | '\\')).collect();
    words(&line).join(" ")
}

/// `![...](...)` with `{...}` after it: a picture is no words.
fn without_pictures(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find("![") {
        out.push_str(&rest[..at]);
        match picture_at(&rest[at..]) {
            Some(length) => rest = &rest[at + length..],
            None => {
                out.push('!');
                rest = &rest[at + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// How long the picture is that begins here, if one does.
fn picture_at(text: &str) -> Option<usize> {
    let caption = text.strip_prefix("![")?;
    let end = caption.find(']')?;
    let after = caption[end + 1..].strip_prefix('(')?;
    let close = after.find(')')?;
    let mut length = 2 + end + 2 + close + 1;
    let settings = &text[length..];
    if let Some(inner) = settings.strip_prefix('{')
        && let Some(close) = inner.find('}')
    {
        length += close + 2;
    }
    Some(length)
}

/// `[words](address)` as its words.
fn links_as_words(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find('[') {
        out.push_str(&rest[..at]);
        let inner = &rest[at + 1..];
        let link = inner.find(']').and_then(|end| {
            let after = inner[end + 1..].strip_prefix('(')?;
            Some((end, end + 2 + after.find(')')? + 1))
        });
        match link {
            Some((end, length)) => {
                out.push_str(&inner[..end]);
                rest = &inner[length..];
            }
            None => {
                out.push('[');
                rest = inner;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The mark of a heading, a quote, a list or a numbered item at the beginning, with the space after it.
fn without_mark(line: &str) -> String {
    let body = line.trim_start_matches(is_space);
    for chars in mark_lengths(body) {
        let after = body.char_indices().nth(chars).map_or("", |(i, _)| &body[i..]);
        let rest = after.trim_start_matches(is_space);
        if after.is_empty() || rest.len() < after.len() {
            return rest.to_owned();
        }
    }
    line.to_owned()
}

/// The lengths a mark at the beginning may have, in the order Python's expression tries them.
fn mark_lengths(body: &str) -> Vec<usize> {
    let run = |mark: char| body.chars().take_while(|&c| c == mark).count();
    let mut out: Vec<usize> = (1..=run('#').min(6)).rev().collect();
    out.extend((1..=run('>')).rev());
    if body.starts_with(['-', '*', '+']) {
        out.push(1);
    }
    let digits = body.chars().take_while(|&c| is_decimal(c)).count();
    if digits > 0 && matches!(body.chars().nth(digits), Some('.' | ')')) {
        out.push(digits + 1);
    }
    out
}

/// What `\d` of Python finds, for the scripts that are common: decimal digits come in runs of ten from a zero.
fn is_decimal(c: char) -> bool {
    const ZEROS: [u32; 25] = [
        0x30, 0x660, 0x6F0, 0x7C0, 0x966, 0x9E6, 0xA66, 0xAE6, 0xB66, 0xBE6, 0xC66, 0xCE6, 0xD66, 0xDE6, 0xE50, 0xED0, 0xF20,
        0x1040, 0x1090, 0x17E0, 0x1810, 0x1946, 0x19D0, 0xFF10, 0x1D7CE,
    ];
    let code = u32::from(c);
    ZEROS.iter().any(|&zero| (zero..zero + 10).contains(&code))
}

/// The names in `](name)` that have no space or bracket in them.
fn picture_names(text: &str) -> impl Iterator<Item = &str> {
    picture_places(text).map(|place| &text[place])
}

/// Where those names stand.
fn picture_places(text: &str) -> impl Iterator<Item = Range<usize>> {
    text.match_indices("](").filter_map(move |(at, _)| {
        let rest = &text[at + 2..];
        let end = rest.find(|c: char| c == ')' || c == '(' || is_space(c))?;
        (end > 0 && rest[end..].starts_with(')')).then_some(at + 2..at + 2 + end)
    })
}
