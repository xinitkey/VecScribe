//! From a text to the codewords of its code.

use std::fmt;

use super::correction;
use super::error::QrError;
use super::matrix;

/// Figures in the largest code, the most any text may have.
pub const MAX_TEXT: usize = 7089;

pub(super) const VERSIONS: std::ops::RangeInclusive<usize> = 1..=40;
const ALPHANUMERIC: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";
/// What fills a code that is not full.
const FILLING: [u8; 2] = [0xec, 0x11];

/// How much of a code may be damaged.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// 7 %.
    L,
    /// 15 %.
    #[default]
    M,
    /// 25 %.
    Q,
    /// 30 %.
    H,
}

impl Level {
    /// All of them, the lowest first.
    pub const ALL: [Self; 4] = [Self::L, Self::M, Self::Q, Self::H];

    /// The level of a letter, large or small.
    #[must_use]
    pub fn from_letter(letter: char) -> Option<Self> {
        Self::ALL.into_iter().find(|level| level.letter() == letter.to_ascii_uppercase())
    }

    /// Its letter.
    #[must_use]
    pub fn letter(self) -> char {
        match self {
            Self::L => 'L',
            Self::M => 'M',
            Self::Q => 'Q',
            Self::H => 'H',
        }
    }

    /// The bytes that fit into the largest code of this level.
    pub(super) fn most_bytes(self) -> usize {
        (8 * correction::capacity(40, self) - 20) / 8
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.letter())
    }
}

/// Whether a level is meant as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LevelChoice {
    /// This level.
    Exactly(Level),
    /// This one, or a higher one if the code gets no larger by it.
    AtLeast(Level),
}

impl LevelChoice {
    fn level(self) -> Level {
        match self {
            Self::Exactly(level) | Self::AtLeast(level) => level,
        }
    }
}

/// The modules of a code: a square of dark and light ones.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Code {
    pub(super) size: usize,
    pub(super) dark: Vec<bool>,
}

impl Code {
    /// Modules along a side, without the quiet zone.
    #[must_use]
    pub fn size(&self) -> usize {
        self.size
    }

    /// Its rows from top to bottom; what is dark is true.
    pub fn rows(&self) -> impl Iterator<Item = &[bool]> {
        self.dark.chunks_exact(self.size)
    }
}

/// The smallest code that has room for the text.
///
/// # Errors
///
/// [`QrError::Empty`] without a text, [`QrError::TooLong`] if it does not fit into the largest code.
///
/// # Examples
///
/// ```
/// use vecscribe_parts::qr::{Level, LevelChoice, encode};
///
/// let code = encode("https://example.org", LevelChoice::AtLeast(Level::M))?;
/// assert_eq!(code.size(), 25);
/// # Ok::<(), vecscribe_parts::qr::QrError>(())
/// ```
pub fn encode(text: &str, choice: LevelChoice) -> Result<Code, QrError> {
    if text.is_empty() {
        return Err(QrError::Empty);
    }
    let level = choice.level();
    let too_long = || QrError::too_long(text.len(), level);
    if text.chars().nth(MAX_TEXT).is_some() {
        return Err(too_long());
    }
    let content = Content::of(text);
    let fits = |version, level| content.length(version).is_some_and(|bits| bits <= 8 * correction::capacity(version, level));
    let version = VERSIONS.into_iter().find(|&version| fits(version, level)).ok_or_else(too_long)?;
    let level = match choice {
        LevelChoice::Exactly(level) => level,
        LevelChoice::AtLeast(least) => {
            Level::ALL.into_iter().rev().find(|&better| better >= least && fits(version, better)).unwrap_or(least)
        }
    };
    let words = content.words(version, correction::capacity(version, level));
    Ok(matrix::drawn(&correction::with_correction(&words, version, level), version, level))
}

/// How the characters of a text are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Figures,
    Alphanumeric,
    Bytes,
}

impl Mode {
    fn number(self) -> usize {
        match self {
            Self::Figures => 1,
            Self::Alphanumeric => 2,
            Self::Bytes => 4,
        }
    }

    /// Bits of the number of characters.
    fn count_bits(self, version: usize) -> usize {
        let [small, middle, large] = match self {
            Self::Figures => [10, 12, 14],
            Self::Alphanumeric => [9, 11, 13],
            Self::Bytes => [8, 16, 16],
        };
        match version {
            ..10 => small,
            10..27 => middle,
            27.. => large,
        }
    }
}

/// A text in the mode that suits it.
#[derive(Debug)]
struct Content {
    mode: Mode,
    count: usize,
    bits: Bits,
}

impl Content {
    fn of(text: &str) -> Self {
        let mut bits = Bits::default();
        if text.bytes().all(|b| b.is_ascii_digit()) {
            for part in text.as_bytes().chunks(3) {
                bits.push(part.iter().fold(0, |value, b| 10 * value + usize::from(b - b'0')), 3 * part.len() + 1);
            }
            return Self { mode: Mode::Figures, count: text.len(), bits };
        }
        if let Some(places) = text.chars().map(|c| ALPHANUMERIC.find(c)).collect::<Option<Vec<_>>>() {
            for pair in places.chunks(2) {
                match *pair {
                    [a, b] => bits.push(a * 45 + b, 11),
                    [a] => bits.push(a, 6),
                    _ => {}
                }
            }
            return Self { mode: Mode::Alphanumeric, count: text.len(), bits };
        }
        for b in text.bytes() {
            bits.push(usize::from(b), 8);
        }
        Self { mode: Mode::Bytes, count: text.len(), bits }
    }

    /// Bits with their head, if so many characters can be counted.
    fn length(&self, version: usize) -> Option<usize> {
        let width = self.mode.count_bits(version);
        (self.count < 1 << width).then_some(4 + width + self.bits.0.len())
    }

    /// `capacity` codewords: the head, the text and the filling.
    fn words(&self, version: usize, capacity: usize) -> Vec<u8> {
        let mut stream = Bits::default();
        stream.push(self.mode.number(), 4);
        stream.push(self.count, self.mode.count_bits(version));
        stream.0.extend(&self.bits.0);
        let end = (8 * capacity).min(stream.0.len() + 4).next_multiple_of(8);
        stream.0.resize(end, false);
        let mut words: Vec<u8> =
            stream.0.chunks(8).map(|bits| bits.iter().fold(0, |word, &bit| word << 1 | u8::from(bit))).collect();
        let missing = capacity.saturating_sub(words.len());
        words.extend(FILLING.into_iter().cycle().take(missing));
        words
    }
}

/// Bits, the highest first.
#[derive(Debug, Default)]
struct Bits(Vec<bool>);

impl Bits {
    fn push(&mut self, value: usize, width: usize) {
        self.0.extend((0..width).rev().map(|i| value >> i & 1 == 1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(text: &str, choice: LevelChoice) -> usize {
        encode(text, choice).expect("the text fits").size()
    }

    #[test]
    fn the_mode_follows_from_the_characters() {
        assert_eq!(Content::of("0123").mode, Mode::Figures);
        assert_eq!(Content::of("A-1 $").mode, Mode::Alphanumeric);
        for text in ["a", "A\n", "٣", "Я"] {
            assert_eq!(Content::of(text).mode, Mode::Bytes, "{text}");
        }
        assert_eq!(Content::of("Я").count, 2);
    }

    #[test]
    fn the_example_of_the_standard() {
        // 01234567 in version 1, level M
        let words = Content::of("01234567").words(1, 16);
        let expected = [0x10, 0x20, 0x0c, 0x56, 0x61, 0x80, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11, 0xec, 0x11];
        assert_eq!(words, expected);
    }

    #[test]
    fn a_better_level_makes_no_larger_code() {
        let most_of_h = "A".repeat(10);
        assert_eq!(
            encode(&most_of_h, LevelChoice::AtLeast(Level::L)).expect("it fits"),
            encode(&most_of_h, LevelChoice::Exactly(Level::H)).expect("it fits")
        );
        for level in Level::ALL {
            for count in [1, 11, 17, 40, 300, 1200] {
                let text = "a".repeat(count);
                assert_eq!(size(&text, LevelChoice::AtLeast(level)), size(&text, LevelChoice::Exactly(level)), "{count} {level}");
            }
        }
    }

    #[test]
    fn the_largest_codes() {
        for (level, most) in Level::ALL.into_iter().zip([2953, 2331, 1663, 1273]) {
            assert_eq!(size(&"a".repeat(most), LevelChoice::Exactly(level)), 177);
            assert_eq!(
                encode(&"a".repeat(most + 1), LevelChoice::Exactly(level)),
                Err(QrError::TooLong { size: most + 1, most }),
                "{level}"
            );
        }
        assert_eq!(size(&"7".repeat(7089), LevelChoice::Exactly(Level::L)), 177);
        assert_eq!(size(&"A".repeat(4296), LevelChoice::Exactly(Level::L)), 177);
        for text in ["7".repeat(7090), "A".repeat(4297), "я".repeat(100_000)] {
            assert!(matches!(encode(&text, LevelChoice::Exactly(Level::L)), Err(QrError::TooLong { most: 2953, .. })));
        }
    }

    #[test]
    fn letters_of_levels() {
        for level in Level::ALL {
            assert_eq!(Level::from_letter(level.letter()), Some(level));
            assert_eq!(Level::from_letter(level.letter().to_ascii_lowercase()), Some(level));
        }
        assert_eq!(Level::from_letter('X'), None);
    }

    #[test]
    fn errors_have_the_codes_of_the_page() {
        assert_eq!(encode("", LevelChoice::Exactly(Level::M)).map_err(|e| e.code()), Err("qr_empty"));
        let long = QrError::too_long(3000, Level::L);
        assert_eq!((long.code(), long.to_string()), ("qr_long", "too much text for a QR code: 3000 bytes, 2953 fit".to_owned()));
        assert_eq!(QrError::TooSmall { least: 21 }.code(), "qr_small");
    }
}
