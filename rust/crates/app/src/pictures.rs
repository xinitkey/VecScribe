//! `PictureStore`: the pictures of the texts, in the folder `pictures` beside the settings, found by their names.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use vecscribe_drawings::is_drawing;
use vecscribe_notes::is_photo;
use vecscribe_photos::open_photo;
use vecscribe_text::error::DocumentError;
use vecscribe_text::is_alnum;

/// Bytes of one picture.
const MAX_PICTURE: usize = 32 * 1024 * 1024;

pub struct PictureStore {
    folder: PathBuf,
}

impl PictureStore {
    pub fn new(home: &Path) -> Self {
        Self { folder: home.join("pictures") }
    }

    /// The picture a text mentions by this name.
    pub fn get(&self, name: &str) -> Option<Vec<u8>> {
        let base = Path::new(name).file_name()?.to_str()?;
        (base == name).then(|| fs::read(self.folder.join(base)).ok()).flatten()
    }

    /// Keeps a picture and tells the name it is mentioned by; the same picture is kept once.
    pub fn add(&self, name: &str, data: &[u8]) -> Result<String, DocumentError> {
        if data.len() > MAX_PICTURE {
            return Err(DocumentError::file("the picture is too large", "DocumentError"));
        }
        let (stem, ext) = split(name);
        let ext = ext.to_lowercase();
        if !(is_photo(&ext) || is_drawing(&ext, false)) {
            return Err(DocumentError::file(format!("not a picture: {name}"), "not_a_picture"));
        }
        if is_photo(&ext) {
            // refuses what it cannot read
            open_photo(data).map_err(|e| DocumentError::file(e.message, "DocumentError"))?;
        }
        let stem = clean(stem);
        let failed = |e: std::io::Error| DocumentError::file(e.to_string(), "DocumentError");
        fs::create_dir_all(&self.folder).map_err(failed)?;
        for n in 1..1000 {
            let candidate = if n == 1 { format!("{stem}{ext}") } else { format!("{stem}-{n}{ext}") };
            match self.get(&candidate) {
                None => {
                    let part = self.folder.join(format!("{candidate}.part"));
                    fs::write(&part, data).map_err(failed)?;
                    fs::rename(&part, self.folder.join(&candidate)).map_err(failed)?;
                    return Ok(candidate);
                }
                Some(kept) if kept == data => {
                    let touched = fs::File::options().append(true).open(self.folder.join(&candidate));
                    // as `os.utime`: kept as long as a new one
                    touched.and_then(|file| file.set_modified(SystemTime::now())).map_err(failed)?;
                    return Ok(candidate);
                }
                Some(_) => {}
            }
        }
        Err(DocumentError::file("too many pictures of one name", "DocumentError"))
    }
}

/// `os.path.splitext(os.path.basename(name.replace("\\", "/")))`.
fn split(name: &str) -> (&str, &str) {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(dot) if base[..dot].chars().any(|c| c != '.') => base.split_at(dot),
        _ => (base, ""),
    }
}

/// `re.sub(r"[^\w-]+", "-", stem).strip("-")[:40] or "picture"`.
fn clean(stem: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in stem.chars() {
        if is_alnum(c) || c == '_' || c == '-' {
            out.push(c);
            gap = false;
        } else if !gap {
            out.push('-');
            gap = true;
        }
    }
    let kept: String = out.trim_matches('-').chars().take(40).collect();
    if kept.is_empty() { "picture".to_owned() } else { kept }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned_as_python_cleans_them() {
        assert_eq!(split("dir\\Фото 1.JPG"), ("Фото 1", ".JPG"));
        assert_eq!(split(".hidden"), (".hidden", ""));
        assert_eq!(split("..a.svg"), ("..a", ".svg"));
        assert_eq!(clean("Фото 1 (копия)!"), "Фото-1-копия");
        assert_eq!(clean("--a--b__c--"), "a--b__c");
        assert_eq!(clean("!!!"), "picture");
        assert_eq!(clean(&"я".repeat(50)).chars().count(), 40);
    }

    #[test]
    fn a_picture_is_kept_once_and_found_by_its_name() {
        let home = std::env::temp_dir().join(format!("vecscribe-pictures-{}", std::process::id()));
        let store = PictureStore::new(&home);
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><path d='M0 0L10 10'/></svg>";
        assert_eq!(store.add("a plan.svg", svg).ok(), Some("a-plan.svg".to_owned()));
        assert_eq!(store.add("a plan.svg", svg).ok(), Some("a-plan.svg".to_owned()));
        assert_eq!(store.add("a plan.svg", b"<svg/>").ok(), Some("a-plan-2.svg".to_owned()));
        assert_eq!(store.get("a-plan.svg").as_deref(), Some(&svg[..]));
        assert_eq!(store.get("../a-plan.svg"), None);
        assert_eq!(store.add("a.txt", b"x").map_err(|e| e.code()), Err("not_a_picture"));
        assert!(store.add("a.png", b"not a png").is_err());
        let _ = fs::remove_dir_all(&home);
    }
}
