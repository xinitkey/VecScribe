//! The fonts that come with the program, and the user's own.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use crate::{EXTENSION, FontError, RUSSIAN, StrokeFont};

/// The font of those who chose none.
pub const DEFAULT_FONT: &str = "caveat";
/// The lettering of drawings; it never stands in for handwriting.
pub const TECHNICAL_FONT: &str = "technical";

/// No font is larger, bytes.
const LARGEST: u64 = 32 * 1024 * 1024;
const LONGEST_NAME: usize = 80;

struct Bundled {
    id: &'static str,
    text: &'static str,
    font: OnceLock<Arc<StrokeFont>>,
}

macro_rules! bundled {
    ($($id:literal),* $(,)?) => {
        [$(Bundled { id: $id, text: include_str!(concat!("../data/", $id, ".strokefont")), font: OnceLock::new() }),*]
    };
}

/// In the order of their names.
static BUNDLED: [Bundled; 10] =
    bundled!("caveat", "klee", "neucha", "pangolin", "playpen", "propis", "shantell", "technical", "vibes", "yomogi",);

impl Bundled {
    fn find(id: &str) -> Option<&'static Self> {
        BUNDLED.iter().find(|b| b.id == id)
    }

    fn load(&self) -> Result<Arc<StrokeFont>, FontError> {
        if let Some(font) = self.font.get() {
            return Ok(Arc::clone(font));
        }
        let font = Arc::new(StrokeFont::from_text(self.text, self.id)?);
        Ok(Arc::clone(self.font.get_or_init(|| font)))
    }
}

/// Where a font comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FontOrigin {
    /// It is part of the program.
    Bundled,
    /// The user added it.
    User,
}

/// What can be told of a font in a list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontInfo {
    /// By what it is asked for.
    pub id: String,
    /// What it is called.
    pub name: String,
    /// How many letters it has.
    pub glyphs: usize,
    /// Whether it has all Russian letters.
    pub russian: bool,
    /// Where it comes from.
    pub origin: FontOrigin,
    /// Under what terms it may be used.
    pub license: String,
    /// Where it was found.
    pub source: String,
}

impl FontInfo {
    fn new(id: &str, font: &StrokeFont, origin: FontOrigin) -> Self {
        Self {
            id: id.to_owned(),
            name: font.name.clone(),
            glyphs: font.glyphs.len(),
            russian: RUSSIAN.chars().all(|ch| font.has(ch)),
            origin,
            license: font.license.clone(),
            source: font.source.clone(),
        }
    }
}

/// When and how large a file was.
type Stamp = (u64, Option<SystemTime>);

/// The fonts that come with the program, and those in a folder of the user.
#[derive(Debug)]
pub struct FontLibrary {
    user_folder: PathBuf,
    cache: Mutex<HashMap<PathBuf, (Stamp, Arc<StrokeFont>)>>,
}

impl FontLibrary {
    /// A library with the user's fonts of a folder, which need not be there.
    #[must_use]
    pub fn new(user_folder: impl Into<PathBuf>) -> Self {
        Self { user_folder: user_folder.into(), cache: Mutex::default() }
    }

    /// All fonts, those of the program first; damaged files are left out.
    #[must_use]
    pub fn list(&self) -> Vec<FontInfo> {
        let bundled = BUNDLED.iter().filter_map(|b| Some(FontInfo::new(b.id, &*b.load().ok()?, FontOrigin::Bundled)));
        let users = self.user_files().into_iter();
        let users = users.filter_map(|(id, path)| Some(FontInfo::new(&id, &*self.load(&path).ok()?, FontOrigin::User)));
        bundled.chain(users).collect()
    }

    /// A font that comes with the program, whatever the user has added.
    ///
    /// # Errors
    ///
    /// When there is none of this name.
    pub fn bundled(id: &str) -> Result<Arc<StrokeFont>, FontError> {
        Bundled::find(id).ok_or_else(|| FontError::NoSuchFont(id.to_owned()))?.load()
    }

    /// The font of a name; one of the user before one of the program.
    ///
    /// # Errors
    ///
    /// When there is none, and when it is damaged.
    pub fn get(&self, id: &str) -> Result<Arc<StrokeFont>, FontError> {
        match self.user_file(id)? {
            Some(path) => self.load(&path),
            None => Self::bundled(id),
        }
    }

    /// The chosen font, then those of the program that fill in missing letters.
    ///
    /// # Errors
    ///
    /// When one of them is not there or damaged.
    pub fn chain(&self, chosen: Option<&str>) -> Result<Vec<Arc<StrokeFont>>, FontError> {
        let bundled = BUNDLED.iter().map(|b| b.id).filter(|&id| id != DEFAULT_FONT && id != TECHNICAL_FONT);
        let others = [DEFAULT_FONT].into_iter().chain(bundled).filter(|&id| Some(id) != chosen);
        chosen.into_iter().chain(others).map(|id| self.get(id)).collect()
    }

    /// `add_ttf`: a TTF or OTF font traced into the user's folder, under a name made of the file's; `name` and `chars`
    /// as [`convert_ttf`](crate::convert_ttf).
    ///
    /// # Errors
    ///
    /// When the data is no font or has none of the letters, and when the file cannot be written.
    pub fn add_ttf(&self, data: &[u8], filename: &str, name: &str, chars: &str) -> Result<FontInfo, FontError> {
        let stem = Path::new(filename).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        self.add_font(&crate::convert_ttf(data, name, chars, filename)?, &stem)
    }

    /// A font that is ready, put into the user's folder under [`id_of`](Self::id_of) `name`; one of the same id is
    /// replaced.
    ///
    /// # Errors
    ///
    /// When it has no letters, and when the file cannot be written.
    pub fn add_font(&self, font: &StrokeFont, name: &str) -> Result<FontInfo, FontError> {
        if font.glyphs.is_empty() {
            return Err(FontError::NoGlyphs);
        }
        let id = Self::id_of(name);
        let path = self.user_folder.join(format!("{id}{EXTENSION}"));
        let part = self.user_folder.join(format!("{id}.part"));
        let failed = |source: io::Error| FontError::Io { file: name_of(&path), source };
        fs::create_dir_all(&self.user_folder).map_err(failed)?;
        fs::write(&part, font.to_text()).map_err(failed)?;
        fs::rename(&part, &path).map_err(failed)?;
        Ok(FontInfo::new(&id, font, FontOrigin::User))
    }

    /// The id a font of the user gets by its name or the name of its file.
    #[must_use]
    pub fn id_of(name: &str) -> String {
        let (mut id, mut other) = (String::new(), false);
        for c in name.chars() {
            let kept = c.is_alphanumeric() || c == '_' || c == '-';
            if kept {
                id.push(c);
            } else if !other {
                // a run of other signs becomes one dash, as `re.sub(r"[^\w\-]+", "-", ...)`
                id.push('-');
            }
            other = !kept;
        }
        let mut id = id.trim_matches('-').to_lowercase();
        if id.is_empty() {
            id = "font".to_owned();
        }
        if Bundled::find(&id).is_some() {
            id.push_str("-mine");
        }
        id.chars().take(60).collect()
    }

    /// Removes a font of the user.
    ///
    /// # Errors
    ///
    /// For a font of the program, when there is none of this name, and when the file cannot be removed.
    pub fn remove(&self, id: &str) -> Result<(), FontError> {
        match self.user_file(id)? {
            Some(path) => fs::remove_file(&path).map_err(|source| FontError::Io { file: name_of(&path), source }),
            None if Bundled::find(id).is_some() => Err(FontError::Bundled),
            None => Err(FontError::NoSuchFont(id.to_owned())),
        }
    }

    /// The file of a font of the user, if there is one.
    fn user_file(&self, id: &str) -> Result<Option<PathBuf>, FontError> {
        let plain = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
        if id.is_empty() || id.chars().count() > LONGEST_NAME || !id.chars().all(plain) {
            return Err(FontError::BadName(id.to_owned()));
        }
        let path = self.user_folder.join(format!("{id}{EXTENSION}"));
        Ok(path.is_file().then_some(path))
    }

    /// Names and files, in the order of the files' names.
    fn user_files(&self) -> Vec<(String, PathBuf)> {
        let Ok(entries) = fs::read_dir(&self.user_folder) else { return Vec::new() };
        let mut paths: Vec<PathBuf> = entries.filter_map(|e| Some(e.ok()?.path())).collect();
        paths.sort();
        let id = |path: &Path| Some(path.file_name()?.to_str()?.strip_suffix(EXTENSION)?.to_owned());
        paths.into_iter().filter_map(|path| Some((id(&path)?, path))).collect()
    }

    fn load(&self, path: &Path) -> Result<Arc<StrokeFont>, FontError> {
        let file = name_of(path);
        let failed = |source: io::Error| FontError::Io { file: file.clone(), source };
        let about = fs::metadata(path).map_err(failed)?;
        let stamp = (about.len(), about.modified().ok());
        let mut cache = self.cache.lock().expect("no thread panics while it loads a font");
        if let Some((kept, font)) = cache.get(path)
            && *kept == stamp
        {
            return Ok(Arc::clone(font));
        }
        if about.len() > LARGEST {
            return Err(FontError::TooLarge(file));
        }
        let data = fs::read(path).map_err(failed)?;
        let text = String::from_utf8(data).map_err(|e| FontError::NotAFont { file: file.clone(), why: e.to_string() })?;
        let font = Arc::new(StrokeFont::from_text(&text, &file)?);
        cache.insert(path.to_owned(), (stamp, Arc::clone(&font)));
        Ok(font)
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}
