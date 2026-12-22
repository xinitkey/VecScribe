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

/// What [`Archive::within`] says of an archive with more members than it may have.
pub const TOO_MANY: &str = "Too many files in the archive";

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

fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    let low = u32_at(data, at)?;
    Some(u64::from(u32_at(data, at + 4)?) << 32 | u64::from(low))
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

const END: &[u8] = b"PK\x05\x06";
const END_64: &[u8] = b"PK\x06\x06";
const LOCATOR_64: &[u8] = b"PK\x06\x07";
const CENTRAL: &[u8] = b"PK\x01\x02";
const LOCAL: &[u8] = b"PK\x03\x04";

impl<'a> Archive<'a> {
    /// Reads the directory.
    ///
    /// # Errors
    ///
    /// `File is not a zip file` and the other words of `zipfile`.
    pub fn new(data: &'a [u8]) -> Result<Self, ZipError> {
        Self::within(data, usize::MAX)
    }

    /// As [`Self::new`], for an archive that may be hostile: the directory of one with more than `most` members is not read
    /// to its end.
    ///
    /// # Errors
    ///
    /// As [`Self::new`], and [`TOO_MANY`].
    pub fn within(data: &'a [u8], most: usize) -> Result<Self, ZipError> {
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
        let mut size = u64::from(u32_at(data, end + 12).ok_or_else(not_zip)?);
        let mut offset = u64::from(u32_at(data, end + 16).ok_or_else(not_zip)?);
        let mut end = end;
        if let Some((at, large)) = end_64(data, end) {
            // some programs write it for small files too
            size = u64_at(large, 40).ok_or_else(not_zip)?;
            offset = u64_at(large, 48).ok_or_else(not_zip)?;
            end = at;
        }
        let before = size
            .checked_add(offset)
            .and_then(|taken| (end as u64).checked_sub(taken))
            .ok_or_else(|| bad("Bad magic number for central directory"))?;
        let mut at = usize::try_from(offset + before).map_err(|_| not_zip())?;
        let mut members = Vec::with_capacity(count.min(65_535));
        let mut by_name = HashMap::new();
        let stop = at.saturating_add(usize::try_from(size).unwrap_or(usize::MAX)).min(data.len());
        while at < stop {
            if data.get(at..at + 4) != Some(CENTRAL) {
                return Err(bad("Bad magic number for central directory"));
            }
            if members.len() == most {
                return Err(bad(TOO_MANY));
            }
            let field = |offset: usize| u16_at(data, at + offset).ok_or_else(|| bad("Truncated central directory"));
            let long = |offset: usize| u32_at(data, at + offset).ok_or_else(|| bad("Truncated central directory"));
            let flags = field(8)?;
            let method = field(10)?;
            let crc = long(16)?;
            let mut packed = u64::from(long(20)?);
            let mut unpacked = u64::from(long(24)?);
            let (name_len, extra_len, comment_len) = (usize::from(field(28)?), usize::from(field(30)?), usize::from(field(32)?));
            let mut header = u64::from(long(42)?);
            let extra = data.get(at + 46 + name_len..at + 46 + name_len + extra_len).unwrap_or_default();
            large_values(extra, [&mut unpacked, &mut packed, &mut header])?;
            let raw = data.get(at + 46..at + 46 + name_len).ok_or_else(|| bad("Truncated central directory"))?;
            let raw = raw.iter().position(|&b| b == 0).map_or(raw, |end| &raw[..end]);
            let name = member_name(raw, flags);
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

    /// The bytes it takes in the archive.
    ///
    /// # Errors
    ///
    /// When there is none, as `KeyError`.
    pub fn packed(&self, name: &str) -> Result<u64, ZipError> {
        Ok(self.member(name)?.packed)
    }

    /// Whether any member asks for a password.
    pub fn is_encrypted(&self) -> bool {
        self.members.iter().any(|m| m.flags & 1 != 0)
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
        let at = m.at.checked_add(self.before).ok_or_else(|| bad("Bad magic number for file header"))?;
        let at = usize::try_from(at).map_err(|_| bad("Bad magic number for file header"))?;
        let header = self.data.get(at..at + 30).ok_or_else(|| bad("Truncated file header"))?;
        if &header[..4] != LOCAL {
            return Err(bad("Bad magic number for file header"));
        }
        let name_len = usize::from(u16_at(header, 26).unwrap_or(0));
        let extra_len = usize::from(u16_at(header, 28).unwrap_or(0));
        let own = self.data.get(at + 30..at + 30 + name_len).ok_or_else(|| bad("Truncated file header"))?;
        let own = member_name(own, m.flags);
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

/// The end record of large archives (ZIP64) and where it starts, when there is one before the usual end record.
fn end_64(data: &[u8], end: usize) -> Option<(usize, &[u8])> {
    let locator = data.get(end.checked_sub(20)?..end).filter(|l| l.starts_with(LOCATOR_64))?;
    let record = |at: usize| data.get(at..at.checked_add(56)?).filter(|r| r.starts_with(END_64)).map(|r| (at, r));
    // right before its locator, else where the locator says
    end.checked_sub(76).and_then(record).or_else(|| record(usize::try_from(u64_at(locator, 8)?).ok()?))
}

/// The sizes and the place of a member that do not fit into 32 bits stand in its extra field 1, in this order.
fn large_values(extra: &[u8], values: [&mut u64; 3]) -> Result<(), ZipError> {
    let mut rest = extra;
    while let (Some(kind), Some(length)) = (u16_at(rest, 0), u16_at(rest, 2)) {
        let end = 4 + usize::from(length);
        let body = rest.get(4..end).ok_or_else(|| bad(format!("Corrupt extra field {kind:04x} (size={length})")))?;
        if kind == 1 {
            let mut at = 0;
            for value in values {
                if *value == 0xFFFF_FFFF {
                    *value = u64_at(body, at).ok_or_else(|| bad("Corrupt zip64 extra field."))?;
                    at += 8;
                }
            }
            return Ok(());
        }
        rest = &rest[end..];
    }
    Ok(())
}

/// A name, with `/` between its folders also where a program of Windows wrote `\`.
fn member_name(raw: &[u8], flags: u16) -> String {
    let name =
        if flags & 0x800 != 0 { String::from_utf8_lossy(raw).into_owned() } else { raw.iter().map(|&b| cp437(b)).collect() };
    name.replace('\\', "/")
}

/// The DOS code page that names are in unless they say UTF-8.
fn cp437(b: u8) -> char {
    const HIGH: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
    if b < 0x80 { char::from(b) } else { HIGH.chars().nth(usize::from(b - 0x80)).unwrap_or('?') }
}

/// What a byte does to the CRC.
const CRC: [u32; 256] = {
    let mut table = [0; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut crc = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            bit += 1;
        }
        table[byte] = crc;
        byte += 1;
    }
    table
};

/// CRC-32 of zlib.
pub fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, &byte| (crc >> 8) ^ CRC[usize::from(crc as u8 ^ byte)])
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

    /// The same archive with the records of large ones; `full` leaves the usual fields for nothing but "look there".
    fn large(small: &[u8], full: bool) -> Vec<u8> {
        let end = small.len() - 22;
        let offset = u32_at(small, end + 16).expect("a place");
        let count = u64::from(u16_at(small, end + 10).expect("a count")).to_le_bytes();
        let wide = |v: u32| u64::from(v).to_le_bytes();
        let mut out = small[..end].to_vec();
        if full {
            // one member: its sizes and place go into an extra field
            let at = offset as usize;
            let sizes = [wide(u32_at(small, at + 24).expect("a size")), wide(u32_at(small, at + 20).expect("a size"))].concat();
            let extra = [&[1, 0, 24, 0][..], &sizes, &wide(u32_at(small, at + 42).expect("a place"))].concat();
            for field in [20, 24, 42] {
                out[at + field..at + field + 4].fill(0xFF);
            }
            out[at + 30] = 28;
            out.extend(extra);
        }
        let size = u32::try_from(out.len()).expect("small") - offset;
        let record_at = wide(u32::try_from(out.len()).expect("small"));
        out.extend(
            [END_64, &44_u64.to_le_bytes(), &[45, 0, 45, 0], &[0; 8], &count, &count, &wide(size), &wide(offset)].concat(),
        );
        out.extend([LOCATOR_64, &[0; 4], &record_at, &[1, 0, 0, 0]].concat());
        out.extend(&small[end..]);
        if full {
            let end = out.len() - 22;
            out[end + 8..end + 20].fill(0xFF);
        }
        out
    }

    #[test]
    fn archives_with_the_records_of_large_ones_are_read() {
        let small = zip_of(&[("xl/book.xml", "<a>Ом</a>")]);
        for data in [large(&small, false), large(&small, true), [b"junk", large(&small, true).as_slice()].concat()] {
            let archive = Archive::new(&data).expect("an archive");
            assert_eq!(archive.names().collect::<Vec<_>>(), ["xl/book.xml"]);
            assert_eq!(archive.size("xl/book.xml"), Ok(11));
            assert_eq!(archive.read("xl/book.xml").as_deref(), Ok("<a>Ом</a>".as_bytes()));
        }
        // damaged anywhere, it is refused or read, and nothing breaks
        let whole = large(&small, true);
        for at in 0..whole.len() {
            for wrong in [0, 0x7F, 0xFF] {
                let mut data = whole.clone();
                data[at] = wrong;
                let _ = Archive::new(&data).map(|a| a.names().filter(|name| a.read(name).is_ok()).count());
            }
            let _ = Archive::new(&whole[at..]).map(|a| a.names().filter(|name| a.read(name).is_ok()).count());
        }
    }

    #[test]
    fn an_archive_tells_what_reading_it_would_cost() {
        let data = zip_of(&[("a", "one"), ("b", "three")]);
        assert_eq!(Archive::within(&data, 1).err().map(|e| e.message), Some(TOO_MANY.to_owned()));
        let archive = Archive::within(&data, 2).expect("an archive");
        assert_eq!((archive.packed("b"), archive.is_encrypted()), (Ok(5), false));
        let mut locked = data.clone();
        let central = locked.windows(4).position(|w| w == CENTRAL).expect("a directory");
        locked[central + 8] |= 1;
        assert!(Archive::new(&locked).expect("an archive").is_encrypted());
    }

    #[test]
    fn folders_written_with_backslashes_are_found() {
        let data = zip_of(&[("word\\document.xml", "<a/>")]);
        let archive = Archive::new(&data).expect("an archive");
        assert_eq!(archive.read("word/document.xml").as_deref(), Ok(&b"<a/>"[..]));
    }

    #[test]
    fn what_is_no_archive_is_told_as_python_tells_it() {
        assert_eq!(Archive::new(b"plain text").err().map(|e| e.message), Some("File is not a zip file".to_owned()));
        assert_eq!(cp437(0x80), 'Ç');
        assert_eq!(cp437(0xFF), '\u{a0}');
    }
}
