//! The members of a ZIP file, read as Python's `zipfile` reads them: by the central directory, stored or deflated,
//! with their CRC checked. Its errors are worded as Python's, because the page shows them.

use std::collections::HashMap;

/// Why an archive or a member cannot be read: Python's words, and whether `KeyError` said it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipError {
    /// As `str()` of the Python exception.
    pub message: String,
    /// No member of that name: a `KeyError` in Python.
    pub missing: bool,
}

fn bad(message: impl Into<String>) -> ZipError {
    ZipError { message: message.into(), missing: false }
}

/// A member, as the central directory tells it.
#[derive(Debug, Clone)]
struct Member {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    packed: u64,
    /// Bytes when unpacked: `ZipInfo.file_size`.
    pub size: u64,
    at: u64,
}

/// An archive in memory.
#[derive(Debug)]
pub struct Archive<'a> {
    data: &'a [u8],
    members: Vec<Member>,
    /// The last member of every name, as `NameToInfo`.
    by_name: HashMap<String, usize>,
    /// Bytes before the archive, as `concat`.
    before: u64,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    data.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

const END: &[u8] = b"PK\x05\x06";
const CENTRAL: &[u8] = b"PK\x01\x02";
const LOCAL: &[u8] = b"PK\x03\x04";

impl<'a> Archive<'a> {
    /// Reads the directory.
    ///
    /// # Errors
    ///
    /// `File is not a zip file` and the other words of `zipfile`.
    pub fn new(data: &'a [u8]) -> Result<Self, ZipError> {
        let not_zip = || bad("File is not a zip file");
        // the end record: at the very end, or before a comment of at most 64 KiB
        let end = if data.len() >= 22 && &data[data.len() - 22..data.len() - 18] == END && data[data.len() - 2..] == [0, 0] {
            data.len() - 22
        } else {
            let from = data.len().saturating_sub(65_536 + 22);
            let found = data[from..].windows(4).rposition(|w| w == END).ok_or_else(not_zip)? + from;
            if data.len() - found < 22 {
                return Err(not_zip());
            }
            found
        };
        let count = usize::from(u16_at(data, end + 10).ok_or_else(not_zip)?);
        let size = u64::from(u32_at(data, end + 12).ok_or_else(not_zip)?);
        let offset = u64::from(u32_at(data, end + 16).ok_or_else(not_zip)?);
        let before = (end as u64).checked_sub(size + offset).ok_or_else(|| bad("Bad magic number for central directory"))?;
        let mut at = usize::try_from(offset + before).map_err(|_| not_zip())?;
        let mut members = Vec::with_capacity(count.min(65_535));
        let mut by_name = HashMap::new();
        let stop = at.saturating_add(usize::try_from(size).unwrap_or(usize::MAX)).min(data.len());
        while at < stop {
            if data.get(at..at + 4) != Some(CENTRAL) {
                return Err(bad("Bad magic number for central directory"));
            }
            let field = |offset: usize| u16_at(data, at + offset).ok_or_else(|| bad("Truncated central directory"));
            let long = |offset: usize| u32_at(data, at + offset).ok_or_else(|| bad("Truncated central directory"));
            let flags = field(8)?;
            let method = field(10)?;
            let crc = long(16)?;
            let packed = u64::from(long(20)?);
            let unpacked = u64::from(long(24)?);
            let (name_len, extra_len, comment_len) = (usize::from(field(28)?), usize::from(field(30)?), usize::from(field(32)?));
            let header = u64::from(long(42)?);
            let raw = data.get(at + 46..at + 46 + name_len).ok_or_else(|| bad("Truncated central directory"))?;
            let raw = raw.iter().position(|&b| b == 0).map_or(raw, |end| &raw[..end]);
            let name = if flags & 0x800 != 0 {
                String::from_utf8_lossy(raw).into_owned()
            } else {
                raw.iter().map(|&b| cp437(b)).collect()
            };
            by_name.insert(name.clone(), members.len());
            members.push(Member { name, flags, method, crc, packed, size: unpacked, at: header });
            at += 46 + name_len + extra_len + comment_len;
        }
        Ok(Self { data, members, by_name, before })
    }

    /// The names, in the order of the directory: `namelist()`.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.members.iter().map(|m| m.name.as_str())
    }

    /// Whether there is a member of that name.
    pub fn has(&self, name: &str) -> bool {
        self.by_name.contains_key(name)
    }

    /// Its size when unpacked: `getinfo(name).file_size`.
    ///
    /// # Errors
    ///
    /// When there is none, as `KeyError`.
    pub fn size(&self, name: &str) -> Result<u64, ZipError> {
        Ok(self.member(name)?.size)
    }

    fn member(&self, name: &str) -> Result<&Member, ZipError> {
        self.by_name
            .get(name)
            .map(|&i| &self.members[i])
            .ok_or_else(|| ZipError { message: format!("\"There is no item named '{name}' in the archive\""), missing: true })
    }

    /// The bytes of a member: `read(name)`.
    ///
    /// # Errors
    ///
    /// As `zipfile`: no such member, a bad header, an unknown packing, a bad CRC.
    pub fn read(&self, name: &str) -> Result<Vec<u8>, ZipError> {
        let m = self.member(name)?;
        let at = usize::try_from(m.at + self.before).map_err(|_| bad("Bad magic number for file header"))?;
        let header = self.data.get(at..at + 30).ok_or_else(|| bad("Truncated file header"))?;
        if &header[..4] != LOCAL {
            return Err(bad("Bad magic number for file header"));
        }
        let name_len = usize::from(u16_at(header, 26).unwrap_or(0));
        let extra_len = usize::from(u16_at(header, 28).unwrap_or(0));
        let own = self.data.get(at + 30..at + 30 + name_len).ok_or_else(|| bad("Truncated file header"))?;
        let own: String = if m.flags & 0x800 != 0 {
            String::from_utf8_lossy(own).into_owned()
        } else {
            own.iter().map(|&b| cp437(b)).collect()
        };
        if own != m.name {
            return Err(bad(format!("File name in directory {:?} and header {:?} differ.", m.name, own)));
        }
        if m.flags & 1 != 0 {
            return Err(bad(format!("File {:?} is encrypted, password required for extraction", m.name)));
        }
        let begin = at + 30 + name_len + extra_len;
        let packed = usize::try_from(m.packed).unwrap_or(usize::MAX);
        let raw =
            self.data.get(begin..begin.saturating_add(packed)).unwrap_or_else(|| self.data.get(begin..).unwrap_or_default());
        let bytes = match m.method {
            0 => raw.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(raw, usize::try_from(m.size).unwrap_or(usize::MAX))
                .map_err(|_| bad("Error -3 while decompressing data: invalid stored block lengths"))?,
            _ => return Err(bad("That compression method is not supported")),
        };
        if crc32(&bytes) != m.crc {
            return Err(bad(format!("Bad CRC-32 for file {:?}", m.name)));
        }
        Ok(bytes)
    }
}

/// The DOS code page that names are in unless they say UTF-8.
fn cp437(b: u8) -> char {
    const HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
    if b < 0x80 { char::from(b) } else { HIGH.chars().nth(usize::from(b - 0x80)).unwrap_or('?') }
}

/// CRC-32 of zlib.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A ZIP file of stored members, as `zipfile.writestr` makes it.
    pub(crate) fn zip_of(files: &[(&str, &str)]) -> Vec<u8> {
        let (mut out, mut central) = (Vec::new(), Vec::new());
        for (name, data) in files {
            let (name, data) = (name.as_bytes(), data.as_bytes());
            let at = u32::try_from(out.len()).expect("small");
            let size = u32::try_from(data.len()).expect("small").to_le_bytes();
            let name_len = u16::try_from(name.len()).expect("short").to_le_bytes();
            let common =
                [&[20, 0, 0, 8, 0, 0, 0, 0, 0x21, 0][..], &crc32(data).to_le_bytes(), &size, &size, &name_len, &[0, 0]].concat();
            out.extend([&b"PK\x03\x04"[..], &common, name, data].concat());
            central.extend([&b"PK\x01\x02\x14\x00"[..], &common, &[0; 10], &at.to_le_bytes(), name].concat());
        }
        let (offset, size) = (u32::try_from(out.len()).expect("small"), u32::try_from(central.len()).expect("small"));
        let count = u16::try_from(files.len()).expect("few").to_le_bytes();
        let end = [&b"PK\x05\x06\0\0\0\0"[..], &count, &count, &size.to_le_bytes(), &offset.to_le_bytes(), &[0, 0]].concat();
        [out, central, end].concat()
    }

    #[test]
    fn the_crc_is_that_of_zlib() {
        assert_eq!(crc32(b""), 0);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn what_is_no_archive_is_told_as_python_tells_it() {
        assert_eq!(Archive::new(b"plain text").err().map(|e| e.message), Some("File is not a zip file".to_owned()));
        assert_eq!(cp437(0x80), 'Ç');
        assert_eq!(cp437(0xFF), '\u{a0}');
    }
}
