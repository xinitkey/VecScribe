//! Signs that are common in notes and rare in fonts: their shapes, and what stands in for what.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::LazyLock;

use serde_json::Value;
use vecscribe_geometry::Stroke;

use crate::strokefont::points;

/// What is looked up for every letter of a note.
pub type ByChar<T> = HashMap<char, T, BuildHasherDefault<CharHasher>>;

/// A quick hash of characters. The keys are the letters of a note, of which there are only so many: nobody can make the
/// map slow by choosing them.
#[derive(Debug, Default)]
pub struct CharHasher(u64);

impl Hasher for CharHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u32(byte.into());
        }
    }

    fn write_u32(&mut self, n: u32) {
        let mixed = (self.0 ^ u64::from(n)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = mixed ^ mixed >> 32;
    }

    fn finish(&self) -> u64 {
        self.0
    }
}

struct Signs {
    /// Small letters are 1 high, the baseline is 0, up is negative.
    shapes: ByChar<Vec<Stroke>>,
    /// What to try when the font has no glyph of its own.
    instead: ByChar<char>,
    written_out: ByChar<String>,
    superscripts: ByChar<char>,
    subscripts: ByChar<char>,
}

static SIGNS: LazyLock<Signs> = LazyLock::new(|| {
    let data: Value = serde_json::from_str(include_str!("../data/signs.json")).expect("signs.json is JSON");
    fn part<T>(data: &Value, name: &str, read: impl Fn(&Value) -> Option<T>) -> ByChar<T> {
        let entry = |(ch, value): (&String, &Value)| Some((only_char(ch)?, read(value)?));
        data[name].as_object().and_then(|o| o.iter().map(entry).collect()).expect("signs.json has every part")
    }
    let letter = |v: &Value| only_char(v.as_str()?);
    Signs {
        shapes: part(&data, "signs", |v| v.as_array()?.iter().map(points).collect()),
        instead: part(&data, "instead", letter),
        written_out: part(&data, "written_out", |v| v.as_str().map(str::to_owned)),
        superscripts: part(&data, "superscripts", letter),
        subscripts: part(&data, "subscripts", letter),
    }
});

fn only_char(text: &str) -> Option<char> {
    let mut chars = text.chars();
    chars.next().filter(|_| chars.next().is_none())
}

/// The shape of a sign that is drawn when no font has it.
pub(crate) fn shape(ch: char) -> Option<&'static [Stroke]> {
    SIGNS.shapes.get(&ch).map(Vec::as_slice)
}

/// What is written when no font has a letter.
pub(crate) fn instead(ch: char) -> Option<char> {
    SIGNS.instead.get(&ch).copied()
}

/// What some characters are written as: an ellipsis as three points, a soft hyphen as nothing.
#[must_use]
pub fn written_out(ch: char) -> Option<&'static str> {
    SIGNS.written_out.get(&ch).map(String::as_str)
}

/// The character that is written small and high for this one.
#[must_use]
pub fn superscript(ch: char) -> Option<char> {
    SIGNS.superscripts.get(&ch).copied()
}

/// The character that is written small and low for this one.
#[must_use]
pub fn subscript(ch: char) -> Option<char> {
    SIGNS.subscripts.get(&ch).copied()
}
