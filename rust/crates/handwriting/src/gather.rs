//! The letters of all sheets, and the font they make.

use std::collections::{BTreeMap, BTreeSet};

use vecscribe_fonts::StrokeFont;
use vecscribe_geometry::{Point, Stroke};

use crate::{HandwritingError, Letter, Sheet, SheetRead};

/// Units of the font.
const UNITS: i64 = 1000;
/// Units to a millimetre of the form: capitals get about as high as those of other fonts.
const PER_MM: f64 = 75.0;
/// Room to the left of the ink. Where letters stand in a word is worked out from their ink when a text is laid out.
const BESIDE: f64 = 40.0;
/// Small letters by which a font is measured when a text is laid out; it takes three.
const MEASURED: &str = "аеинопстмхкшгяaceimnorsuvwxz";
const LEAST_MEASURED: usize = 3;

/// The letters a person has written, from one photo or many.
#[derive(Debug, Clone, Default)]
pub struct Handwriting {
    sheets: BTreeSet<Sheet>,
    letters: BTreeMap<char, Letter>,
    left_out: BTreeSet<char>,
}

impl Handwriting {
    /// Nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the letters of a sheet.
    ///
    /// # Errors
    ///
    /// When this sheet has been read already: nothing is changed then, see [`replace`](Self::replace).
    pub fn add(&mut self, read: SheetRead) -> Result<(), HandwritingError> {
        if self.sheets.contains(&read.sheet) {
            return Err(HandwritingError::SheetTwice(read.sheet));
        }
        self.replace(read);
        Ok(())
    }

    /// Takes the letters of another photo of a sheet, or of the same sheet filled in again, perhaps with only a few
    /// letters: each takes the place of the one there is unless it is worse.
    pub fn replace(&mut self, read: SheetRead) {
        self.sheets.insert(read.sheet);
        for letter in read.letters {
            let better = self.letters.get(&letter.ch).is_none_or(|old| letter.state.rank() >= old.state.rank());
            if better {
                self.left_out.remove(&letter.ch);
                if !letter.state.usable() {
                    self.left_out.insert(letter.ch);
                }
                self.letters.insert(letter.ch, letter);
            }
        }
    }

    /// The sheets read so far.
    #[must_use]
    pub fn sheets(&self) -> Vec<Sheet> {
        self.sheets.iter().copied().collect()
    }

    /// The letters of the sheets read so far in the order of their cells, and whether each goes into the font.
    #[must_use]
    pub fn letters(&self) -> Vec<(&Letter, bool)> {
        let chars = self.sheets.iter().flat_map(|s| s.characters().chars().collect::<Vec<_>>());
        chars.filter_map(|ch| self.letters.get(&ch)).map(|l| (l, self.takes(l))).collect()
    }

    /// Puts a letter into the font or leaves it out; one without strokes stays out.
    pub fn set_taken(&mut self, ch: char, taken: bool) {
        if taken {
            self.left_out.remove(&ch);
        } else {
            self.left_out.insert(ch);
        }
    }

    fn takes(&self, letter: &Letter) -> bool {
        !letter.strokes.is_empty() && !self.left_out.contains(&letter.ch)
    }

    /// The font: ready for [`FontLibrary::add_font`](vecscribe_fonts::FontLibrary::add_font). Letters it has not are
    /// written with those of the program's own fonts, as with any other font.
    ///
    /// # Errors
    ///
    /// When there are too few small letters to tell how large the writing is.
    pub fn font(&self, name: &str) -> Result<StrokeFont, HandwritingError> {
        let taken = self.letters.values().filter(|l| self.takes(l));
        let glyphs: BTreeMap<String, Vec<Stroke>> = taken.map(|l| (l.ch.to_string(), glyph(&l.strokes))).collect();
        if glyphs.keys().filter(|ch| MEASURED.contains(ch.as_str())).count() < LEAST_MEASURED {
            return Err(HandwritingError::FewLetters);
        }
        let source = "handwriting".to_owned();
        Ok(StrokeFont { name: name.trim().to_owned(), glyphs, units: UNITS, license: String::new(), source })
    }
}

/// The strokes of a letter in units of the font.
fn glyph(strokes: &[Stroke]) -> Vec<Stroke> {
    let left = strokes.iter().flatten().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let place = |p: &Point| Point::new((BESIDE + (p.x - left) * PER_MM).round(), (p.y * PER_MM).round());
    strokes
        .iter()
        .map(|s| {
            let mut points: Stroke = s.iter().map(place).collect();
            points.dedup();
            points
        })
        .collect()
}
