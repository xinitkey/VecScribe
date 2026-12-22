//! Writing a ZIP file, member after member, so that no more than one of them is in memory.
//!
//! There are no records for large archives: a backup has far less than 4 GB and 65,535 files.

use std::io::{self, Write};
use std::time::{SystemTime, UNIX_EPOCH};

use miniz_oxide::deflate::compress_to_vec;
use vecscribe_text::zip::crc32;

/// How hard is packed, of 10.
const LEVEL: u8 = 6;
const DEFLATED: u16 = 8;
/// The name is UTF-8: said only of names that are not plain ASCII, which every program reads.
const UTF_8: u16 = 0x800;

/// Made on Unix, as an ordinary file that its owner may write: of an archive made on DOS some programs take the names for
/// letters of DOS even when they are said to be UTF-8, and cannot unpack Russian ones.
const UNIX: u8 = 3;
const RIGHTS: u32 = 0o100_644 << 16;

/// How a member is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Packing {
    /// Deflated, unless that makes it longer.
    Smaller,
    /// As it is: photos are packed already.
    Stored,
}

pub(crate) struct Writer<W> {
    out: W,
    written: u64,
    directory: Vec<u8>,
    count: usize,
}

impl<W: Write> Writer<W> {
    pub(crate) fn new(out: W) -> Self {
        Self { out, written: 0, directory: Vec::new(), count: 0 }
    }

    /// Bytes so far, with the directory that is still to be written.
    pub(crate) fn size(&self) -> u64 {
        self.written + self.directory.len() as u64 + 22
    }

    pub(crate) fn count(&self) -> usize {
        self.count
    }

    pub(crate) fn add(&mut self, name: &str, data: &[u8], packing: Packing, changed: SystemTime) -> io::Result<()> {
        let packed = (packing == Packing::Smaller).then(|| compress_to_vec(data, LEVEL));
        let (method, body) = match &packed {
            Some(packed) if packed.len() < data.len() => (DEFLATED, packed.as_slice()),
            _ => (0, data),
        };
        let number = |n: usize| u32::try_from(n).map(u32::to_le_bytes).map_err(io::Error::other);
        let name_length = u16::try_from(name.len()).map_err(io::Error::other)?.to_le_bytes();
        let flags = if name.is_ascii() { 0 } else { UTF_8 };
        let at = u32::try_from(self.written).map_err(io::Error::other)?.to_le_bytes();
        // version 2.0 is needed for deflated members and folders
        let mut common = vec![20, 0];
        common.extend([flags.to_le_bytes(), method.to_le_bytes()].concat());
        common.extend(dos_time(changed));
        common.extend([crc32(data).to_le_bytes(), number(body.len())?, number(data.len())?].concat());
        common.extend(name_length);
        common.extend([0, 0]);
        let header = [b"PK\x03\x04", common.as_slice(), name.as_bytes()].concat();
        self.out.write_all(&header)?;
        self.out.write_all(body)?;
        self.written += (header.len() + body.len()) as u64;
        self.directory.extend([&b"PK\x01\x02\x14"[..], &[UNIX], &common, &[0; 6], &RIGHTS.to_le_bytes(), &at].concat());
        self.directory.extend(name.as_bytes());
        self.count += 1;
        Ok(())
    }

    /// Writes the directory.
    pub(crate) fn finish(mut self) -> io::Result<W> {
        let count = u16::try_from(self.count).map_err(io::Error::other)?.to_le_bytes();
        let size = u32::try_from(self.directory.len()).map_err(io::Error::other)?.to_le_bytes();
        let at = u32::try_from(self.written).map_err(io::Error::other)?.to_le_bytes();
        self.out.write_all(&self.directory)?;
        self.out.write_all(&[&b"PK\x05\x06\0\0\0\0"[..], &count, &count, &size, &at, &[0, 0]].concat())?;
        Ok(self.out)
    }
}

/// The time and the day as DOS wrote them, in Greenwich, to two seconds; its years begin with 1980.
fn dos_time(time: SystemTime) -> [u8; 4] {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let (days, second) = (seconds / 86_400, seconds % 86_400);
    // days since 1 March of the year 0, in eras of 400 years, in years that begin with March
    let days = days + 719_468;
    let (era, day) = (days / 146_097, days % 146_097);
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let (day, month) = (day - (153 * month + 2) / 5 + 1, if month < 10 { month + 3 } else { month - 9 });
    let year = era * 400 + year + u64::from(month < 3);
    let (year, month, day, second) = match year {
        0..1980 => (1980, 1, 1, 0),
        1980..2108 => (year, month, day, second),
        _ => (2107, 12, 31, 0),
    };
    let clock = ((second / 3_600) << 11) | ((second / 60 % 60) << 5) | (second % 60 / 2);
    let date = ((year - 1980) << 9) | (month << 5) | day;
    (((date << 16) | clock) as u32).to_le_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use vecscribe_text::zip::Archive;

    #[test]
    fn what_is_written_is_read_again() {
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let text = "Закон Ома. ".repeat(500);
        let mut zip = Writer::new(Vec::new());
        zip.add("notes/a.json", text.as_bytes(), Packing::Smaller, now).expect("written");
        zip.add("pictures/Фото.jpg", text.as_bytes(), Packing::Stored, now).expect("written");
        zip.add("short", b"a", Packing::Smaller, now).expect("written");
        zip.add("empty", b"", Packing::Smaller, now).expect("written");
        let (size, count) = (zip.size(), zip.count());
        let data = zip.finish().expect("written");
        assert_eq!((data.len() as u64, count), (size, 4));
        let archive = Archive::new(&data).expect("an archive");
        assert_eq!(archive.names().collect::<Vec<_>>(), ["notes/a.json", "pictures/Фото.jpg", "short", "empty"]);
        assert_eq!(archive.read("notes/a.json").as_deref(), Ok(text.as_bytes()));
        assert_eq!(archive.read("pictures/Фото.jpg").as_deref(), Ok(text.as_bytes()));
        assert_eq!((archive.read("short").as_deref(), archive.read("empty").as_deref()), (Ok(&b"a"[..]), Ok(&b""[..])));
        assert!(archive.packed("notes/a.json").expect("a size") < 200);
        assert_eq!(archive.packed("pictures/Фото.jpg"), Ok(text.len() as u64));
        let central = data.windows(4).position(|w| w == b"PK\x01\x02").expect("a directory");
        assert_eq!(data[central + 5], 3, "or unzip does not unpack Russian names");
    }

    #[test]
    fn times_are_those_of_dos() {
        let told = |seconds: u64| {
            let both = u32::from_le_bytes(dos_time(UNIX_EPOCH + Duration::from_secs(seconds)));
            let (date, clock) = (both >> 16, both & 0xFFFF);
            [(date >> 9) + 1980, (date >> 5) & 15, date & 31, clock >> 11, (clock >> 5) & 63, (clock & 31) * 2]
        };
        assert_eq!(told(0), [1980, 1, 1, 0, 0, 0]);
        assert_eq!(told(1_709_210_096), [2024, 2, 29, 12, 34, 56]);
        assert_eq!(told(1_709_251_200), [2024, 3, 1, 0, 0, 0]);
        assert_eq!(told(1_735_689_598), [2024, 12, 31, 23, 59, 58]);
        assert_eq!(told(9_999_999_999), [2107, 12, 31, 0, 0, 0]);
    }
}
