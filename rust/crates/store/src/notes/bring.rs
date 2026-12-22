//! Notes that leave for a backup and come back from one, perhaps on another computer.

use std::collections::HashMap;
use std::fs;

use super::{
    Format, LONGEST_TITLE, MAX_NOTES, MAX_TEXT, Note, NoteError, NoteStore, Place, clean_title, file_of, files, io, is_id,
    parsed, picture_places, read, summary, write_file,
};

/// No number of a version or a revision is larger: beyond it whole numbers are no longer exact in every program.
const LARGEST_NUMBER: i64 = 1 << 53;

/// The file of a note, which was looked at and can be read, but need not be among the notes.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteFile {
    note: Note,
    text: String,
}

/// What became of a note that was brought.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Brought {
    /// It was not here and is now, under its own id.
    Added,
    /// Another note is here under its id, so it was added beside it under this id and title.
    Copied(String, String),
    /// It was here already, under this id and at this place.
    Same(String, Place),
}

impl NoteFile {
    /// Looks at the bytes of a file.
    ///
    /// # Errors
    ///
    /// When it is not the note of this id, and when one of its texts is longer than a note may be.
    pub fn new(id: &str, bytes: Vec<u8>) -> Result<Self, NoteError> {
        if !is_id(id) {
            return Err(NoteError::NoNote);
        }
        let damaged = || NoteError::Damaged(id.to_owned());
        let text = String::from_utf8(bytes).map_err(|_| damaged())?;
        let note = parsed(&text, id).ok_or_else(damaged)?;
        let numbers = note.versions.iter().map(|v| v.n).chain([note.rev, note.next]);
        let times = note.versions.iter().map(|v| v.at).chain([note.created, note.changed]);
        // such a note could be read once and would be spoiled by the next save, or fill the whole list with its title
        if note.title.chars().count() > LONGEST_TITLE
            || numbers.into_iter().any(|n| !(0..=LARGEST_NUMBER).contains(&n))
            || times.into_iter().any(|at| !at.is_finite())
        {
            return Err(damaged());
        }
        if note.versions.iter().map(|v| &v.text).chain([&note.text]).any(|text| text.len() > MAX_TEXT) {
            return Err(NoteError::TooLong);
        }
        Ok(Self { note, text })
    }

    /// A text that is no note yet, as one; `changed` in seconds since 1970.
    ///
    /// # Errors
    ///
    /// When it is longer than a note may be.
    pub fn of_text(title: &str, text: &str, format: Format, changed: f64) -> Result<Self, NoteError> {
        if text.len() > MAX_TEXT {
            return Err(NoteError::TooLong);
        }
        let mut note = Note {
            id: String::new(),
            title: clean_title(title),
            text: text.to_owned(),
            format,
            created: changed,
            changed,
            rev: 1,
            versions: Vec::new(),
            next: 1,
        };
        note.id = id_of(&note, 0);
        Ok(Self { text: file_of(&note), note })
    }

    /// By what it is asked for.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.note.id
    }

    /// Its title, or the first words of it.
    #[must_use]
    pub fn title(&self) -> String {
        summary(&self.note, None).title
    }

    /// Its text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.note.text
    }

    /// The file, byte for byte.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.text.as_bytes()
    }

    /// The same note with other names of the pictures that its texts mention.
    #[must_use]
    pub fn with_pictures(&self, names: &HashMap<String, String>) -> Self {
        let mut note = self.note.clone();
        note.text = with_pictures(&note.text, names);
        for version in &mut note.versions {
            version.text = with_pictures(&version.text, names);
        }
        if note == self.note { self.clone() } else { Self { text: file_of(&note), note } }
    }
}

impl NoteStore {
    /// The ids of the notes of a place, in order; also of those that are damaged.
    #[must_use]
    pub fn ids(&self, place: Place) -> Vec<String> {
        let _one = self.lock();
        let mut ids: Vec<String> = files(self.folder_of(place)).into_iter().map(|(id, _)| id).collect();
        ids.sort_unstable();
        ids
    }

    /// The file of a note.
    ///
    /// # Errors
    ///
    /// When there is none, and as [`NoteFile::new`].
    pub fn file(&self, id: &str, place: Place) -> Result<NoteFile, NoteError> {
        let _one = self.lock();
        let bytes = fs::read(self.path(id, place)?).map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => NoteError::NoNote,
            _ => io(e),
        })?;
        NoteFile::new(id, bytes)
    }

    /// What [`Self::bring`] would do with a note, unless there are too many of them. Notes are the same when their titles and
    /// texts are: how often they were changed and what they were before makes no difference.
    #[must_use]
    pub fn would_bring(&self, file: &NoteFile, mark: &str) -> Brought {
        let _one = self.lock();
        self.plan(file, mark).0
    }

    /// Puts a note among those of a place. Nothing that is here is changed: when another note has its id, it is added with
    /// `mark` after its title. Brought twice, it is added once.
    ///
    /// # Errors
    ///
    /// When there are too many notes, and when it cannot be written.
    pub fn bring(&self, file: &NoteFile, place: Place, mark: &str) -> Result<Brought, NoteError> {
        let _one = self.lock();
        let (what, copy) = self.plan(file, mark);
        let (id, text) = match &what {
            Brought::Added => (&file.note.id, &file.text),
            Brought::Copied(id, _) => (id, &copy),
            Brought::Same(..) => return Ok(what),
        };
        if place == Place::Notes && files(&self.folder).len() >= MAX_NOTES {
            return Err(NoteError::TooMany);
        }
        write_file(self.folder_of(place), id, text)?;
        Ok(what)
    }

    /// What becomes of a note, and the file of the copy if there is to be one.
    fn plan(&self, file: &NoteFile, mark: &str) -> (Brought, String) {
        match self.here(&file.note) {
            None => return (Brought::Added, String::new()),
            Some((at, true)) => return (Brought::Same(file.note.id.clone(), at), String::new()),
            Some((_, false)) => {}
        }
        let mut copy = file.note.clone();
        let room = LONGEST_TITLE.saturating_sub(mark.chars().count());
        let title: String = file.title().chars().take(room).collect();
        copy.title = clean_title(&format!("{}{mark}", title.trim_end()));
        let mut attempt = 0;
        loop {
            copy.id = id_of(&copy, attempt);
            match self.here(&copy) {
                None => {
                    let text = file_of(&copy);
                    return (Brought::Copied(copy.id, copy.title), text);
                }
                Some((at, true)) => return (Brought::Same(copy.id, at), String::new()),
                Some((_, false)) => attempt += 1,
            }
        }
    }

    /// Looks in both places: a note that goes to the trash and back must not meet another of its id.
    fn here(&self, note: &Note) -> Option<(Place, bool)> {
        [Place::Notes, Place::Trash].into_iter().find_map(|place| {
            let path = self.folder_of(place).join(format!("{}.json", note.id));
            let alike = |kept: Note| (&kept.title, &kept.text, kept.format) == (&note.title, &note.text, note.format);
            path.symlink_metadata().is_ok().then(|| (place, read(&path).is_ok_and(alike)))
        })
    }
}

/// An id made of what is in the note, so that the same copy has the same one each time (FNV-1a).
fn id_of(note: &Note, attempt: u32) -> String {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for part in [note.title.as_bytes(), note.text.as_bytes(), note.format.name().as_bytes(), &attempt.to_le_bytes()] {
        // the length keeps "a" and "bc" apart from "ab" and "c"
        for byte in (part.len() as u64).to_le_bytes().iter().chain(part) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// A text with other names of the pictures it mentions.
#[must_use]
pub fn with_pictures(text: &str, names: &HashMap<String, String>) -> String {
    let (mut out, mut done) = (String::new(), 0);
    for place in picture_places(text) {
        if let Some(name) = names.get(&text[place.clone()]) {
            out.push_str(&text[done..place.start]);
            out.push_str(name);
            done = place.end;
        }
    }
    out.push_str(&text[done..]);
    out
}
