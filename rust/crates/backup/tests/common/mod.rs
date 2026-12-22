//! Folders and archives for the tests.
#![allow(dead_code, reason = "not every test uses all of it")]

use std::collections::BTreeMap;
use std::fs;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use vecscribe_backup::Why;
use vecscribe_text::zip::{Archive, crc32};

/// The id of a note.
pub const ID: &str = "0123456789abcdef";

fn free() -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let name = format!("vecscribe-backup-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
    std::env::temp_dir().join(name)
}

/// The program's folder, not there yet; taken away at the end.
pub struct Home(pub PathBuf);

impl Home {
    pub fn new() -> Self {
        Self(free())
    }

    pub fn write(&self, name: &str, data: &[u8]) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        fs::write(path, data).expect("written");
    }

    /// All files but backups, by their names.
    pub fn files(&self) -> BTreeMap<String, Vec<u8>> {
        let (mut out, mut folders) = (BTreeMap::new(), vec![self.0.clone()]);
        while let Some(folder) = folders.pop() {
            for entry in fs::read_dir(folder).expect("a folder") {
                let path = entry.expect("a file").path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_none_or(|e| e != "zip") {
                    let name = path.strip_prefix(&self.0).expect("inside").to_str().expect("a name").replace('\\', "/");
                    out.insert(name, fs::read(&path).expect("a file"));
                }
            }
        }
        out
    }
}

impl Deref for Home {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A file that is taken away at the end.
pub struct Temporary(pub PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// A note as the Python version writes it, with a field that is not known here.
pub fn note_text(id: &str, title: &str, text: &str) -> String {
    format!(
        "{{\"id\": \"{id}\", \"title\": \"{title}\", \"text\": \"{text}\", \"format\": \"markdown\", \"created\": 1.5, \
         \"changed\": 1700000000.25, \"rev\": 1, \"versions\": [], \"next\": 1, \"color\": \"red\"}}"
    )
}

pub fn font(name: &str) -> Vec<u8> {
    format!("{{\"format\": \"strokefont\", \"version\": 1, \"name\": \"{name}\", \"units\": 1000, \"glyphs\": {{\"a\": [[0, 0, 10, -20]]}}}}")
        .into_bytes()
}

pub fn others<'a>(names: &[&'a str], why: Why) -> Vec<(&'a str, Why)> {
    names.iter().map(|name| (*name, why)).collect()
}

/// The names in an archive and all that is in it.
pub fn archive(data: &[u8]) -> (Vec<String>, Vec<u8>) {
    let archive = Archive::new(data).expect("an archive");
    let names: Vec<String> = archive.names().map(str::to_owned).collect();
    let all = names.iter().flat_map(|name| archive.read(name).expect("a member")).collect();
    (names, all)
}

/// A member as anybody may write it.
#[derive(Clone, Default)]
pub struct Member {
    pub name: String,
    /// What is in the archive.
    pub body: Vec<u8>,
    /// 0 stored, 8 deflated.
    pub method: u16,
    pub flags: u16,
    pub crc: u32,
    /// How long the directory says it is unpacked.
    pub size: u32,
    /// How long the directory says it is packed; the length of the body unless given.
    pub packed: Option<u32>,
    /// The rights of Unix, with the kind of the file.
    pub mode: u32,
    /// Where the directory says it begins, when not where it does.
    pub at: Option<u32>,
}

impl Member {
    pub fn stored(name: &str, data: &[u8]) -> Self {
        let size = u32::try_from(data.len()).expect("small");
        // names of all kinds: the flag says that they are UTF-8
        Self { name: name.to_owned(), body: data.to_vec(), crc: crc32(data), size, flags: 0x800, ..Self::default() }
    }
}

pub fn zip(members: &[Member]) -> Vec<u8> {
    let (mut out, mut directory) = (Vec::new(), Vec::new());
    for m in members {
        let at = m.at.unwrap_or(u32::try_from(out.len()).expect("small"));
        let packed = m.packed.unwrap_or(u32::try_from(m.body.len()).expect("small"));
        let mut common = [&[20, 0][..], &m.flags.to_le_bytes(), &m.method.to_le_bytes(), &[0, 0, 0x21, 0]].concat();
        common.extend([m.crc.to_le_bytes(), packed.to_le_bytes(), m.size.to_le_bytes()].concat());
        common.extend(u16::try_from(m.name.len()).expect("short").to_le_bytes());
        common.extend([0, 0]);
        out.extend([&b"PK\x03\x04"[..], &common, m.name.as_bytes(), &m.body].concat());
        // made on Unix, so that the rights count
        directory.extend([&b"PK\x01\x02\x14\x03"[..], &common, &[0; 6], &(m.mode << 16).to_le_bytes()].concat());
        directory.extend([&at.to_le_bytes()[..], m.name.as_bytes()].concat());
    }
    let count = (members.len() as u16).to_le_bytes();
    let (size, at) = (u32::try_from(directory.len()).expect("small"), u32::try_from(out.len()).expect("small"));
    let end = [&b"PK\x05\x06\0\0\0\0"[..], &count, &count, &size.to_le_bytes(), &at.to_le_bytes(), &[0, 0]].concat();
    [out, directory, end].concat()
}

pub fn file_of(data: &[u8]) -> Temporary {
    let path = free().with_extension("zip");
    fs::write(&path, data).expect("written");
    Temporary(path)
}

/// An archive of these files.
pub fn file(files: &[(&str, &[u8])]) -> Temporary {
    file_of(&zip(&files.iter().map(|(name, data)| Member::stored(name, data)).collect::<Vec<_>>()))
}
