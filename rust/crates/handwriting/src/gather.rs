//! The letters of all sheets, and the font they make.

use std::collections::{BTreeMap, BTreeSet};

use vecscribe_fonts::StrokeFont;
use vecscribe_geometry::{Point, Stroke};

use crate::alike::{height, same};
use crate::sheet::X_HEIGHT;
use crate::squared::SQUARE;
use crate::{HandwritingError, Letter, Paper, Sheet, SheetRead, State};

/// Units of the font.
const UNITS: i64 = 1000;
/// Units to a millimetre of the form: capitals get about as high as those of other fonts.
const PER_MM: f64 = 75.0;
/// Room to the left of the ink. Where letters stand in a word is worked out from their ink when a text is laid out.
const BESIDE: f64 = 40.0;
/// Small letters by which a font is measured when a text is laid out; it takes three.
const MEASURED: &str = "аеинопстмхкшгяaceimnorsuvwxz";
const LEAST_MEASURED: usize = 3;
/// No more ways to write a letter than this are kept.
const WAYS: usize = 4;
/// So many letters two sheets have in common tell how much larger one is written than the other.
const COMMON: usize = 6;

/// One way a person has written a letter.
#[derive(Debug, Clone)]
struct Way {
    letter: Letter,
    /// The letter is made so much larger to be of the size of the others.
    scale: f64,
    /// Whether the person wants it in the font, if they have said so.
    wanted: Option<bool>,
}

/// A way to write a letter, as it is shown.
#[derive(Debug, Clone, Copy)]
pub struct Shown<'a> {
    /// What was read.
    pub letter: &'a Letter,
    /// Which one of the ways to write this letter it is, from 0.
    pub way: usize,
    /// Whether it goes into the font.
    pub taken: bool,
}

/// The letters a person has written, from one photo or many. A letter written on several sheets has several ways to be
/// written, and a text takes them in turn.
#[derive(Debug, Clone, Default)]
pub struct Handwriting {
    sheets: BTreeSet<Sheet>,
    letters: BTreeMap<char, Vec<Way>>,
}

impl Handwriting {
    /// Nothing yet.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the letters of a sheet: one read before may be photographed again, or filled in again as a whole or in
    /// part. Of two photos of the same writing the better one stays; a letter written anew is another way to write it.
    pub fn add(&mut self, read: SheetRead) {
        self.sheets.insert(read.sheet);
        let scale = self.scale(&read);
        for letter in read.letters {
            let ways = self.letters.entry(letter.ch).or_default();
            let new = Way { letter, scale, wanted: None };
            if !new.letter.state.usable() {
                if ways.is_empty() {
                    ways.push(new);
                }
                continue;
            }
            ways.retain(|way| way.letter.state.usable());
            match ways.iter_mut().find(|way| same(&way.letter.strokes, &new.letter.strokes)) {
                Some(old) if new.letter.state.rank() > old.letter.state.rank() => *old = Way { wanted: old.wanted, ..new },
                Some(_) => {}
                None => ways.push(new),
            }
            // the best first; of equals the one that came first
            ways.sort_by_key(|way| std::cmp::Reverse(way.letter.state.rank()));
            ways.truncate(WAYS);
        }
    }

    /// How much larger the letters of a sheet must be made to be of the size of those read before.
    fn scale(&self, read: &SheetRead) -> f64 {
        // small letters of the form are as high as its guide lines are apart, on squared paper as high as a square
        let usual = if read.paper == Paper::Squared { X_HEIGHT / SQUARE } else { 1.0 };
        let times = |of: &dyn Fn(char) -> bool| -> Option<f64> {
            let good = read.letters.iter().filter(|l| l.state == State::Good && of(l.ch));
            let times = good.filter_map(|l| {
                let way = self.letters.get(&l.ch)?.first().filter(|way| way.letter.state == State::Good)?;
                Some(height(&way.letter.strokes)? * way.scale / height(&l.strokes).filter(|&h| h > 1.0)?)
            });
            let mut times: Vec<f64> = times.collect();
            times.sort_by(f64::total_cmp);
            (times.len() >= COMMON).then(|| times[times.len() / 2].clamp(0.5 * usual, 2.0 * usual))
        };
        // small letters are measured best; capitals are written larger or smaller beside them
        times(&|ch| MEASURED.contains(ch)).or_else(|| times(&char::is_alphanumeric)).unwrap_or(usual)
    }

    /// The sheets read so far.
    #[must_use]
    pub fn sheets(&self) -> Vec<Sheet> {
        self.sheets.iter().copied().collect()
    }

    /// The letters of a sheet in the order of their places, every way each was written.
    #[must_use]
    pub fn letters(&self, sheet: Sheet) -> Vec<Shown<'_>> {
        let chars = sheet.characters();
        chars.chars().filter_map(|ch| self.letters.get(&ch)).flat_map(|ways| shown(ways)).collect()
    }

    /// Puts a way to write a letter into the font or leaves it out; one without strokes stays out.
    pub fn set_taken(&mut self, ch: char, way: usize, taken: bool) {
        if let Some(way) = self.letters.get_mut(&ch).and_then(|ways| ways.get_mut(way)) {
            way.wanted = Some(taken);
        }
    }

    /// The font: ready for [`FontLibrary::add_font`](vecscribe_fonts::FontLibrary::add_font). Letters it has not are
    /// written with those of the program's own fonts, as with any other font.
    ///
    /// # Errors
    ///
    /// When there are too few small letters to tell how large the writing is.
    pub fn font(&self, name: &str) -> Result<StrokeFont, HandwritingError> {
        let mut font = StrokeFont { name: name.trim().to_owned(), units: UNITS, ..StrokeFont::default() };
        "handwriting".clone_into(&mut font.source);
        for (ch, ways) in &self.letters {
            let taken = shown(ways).filter(|s| s.taken).map(|s| glyph(&s.letter.strokes, ways[s.way].scale));
            let mut taken: Vec<Vec<Stroke>> = taken.collect();
            if taken.is_empty() {
                continue;
            }
            let others = taken.split_off(1);
            font.glyphs.insert(ch.to_string(), taken.swap_remove(0));
            if !others.is_empty() {
                font.more.insert(ch.to_string(), others);
            }
        }
        if font.glyphs.keys().filter(|ch| MEASURED.contains(ch.as_str())).count() < LEAST_MEASURED {
            return Err(HandwritingError::FewLetters);
        }
        Ok(font)
    }
}

/// The ways to write a letter. Unless the person decides otherwise those go into the font that nothing is wrong with,
/// and if there are none, the best of the others.
fn shown(ways: &[Way]) -> impl Iterator<Item = Shown<'_>> {
    let good = ways.iter().any(|way| way.letter.state == State::Good);
    ways.iter().enumerate().map(move |(i, way)| {
        let usual = if good { way.letter.state == State::Good } else { i == 0 && way.letter.state.usable() };
        Shown { letter: &way.letter, way: i, taken: !way.letter.strokes.is_empty() && way.wanted.unwrap_or(usual) }
    })
}

/// The strokes of a letter in units of the font.
fn glyph(strokes: &[Stroke], scale: f64) -> Vec<Stroke> {
    let k = PER_MM * scale;
    let left = strokes.iter().flatten().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let place = |p: &Point| Point::new((BESIDE + (p.x - left) * k).round(), (p.y * k).round());
    strokes
        .iter()
        .map(|s| {
            let mut points: Stroke = s.iter().map(place).collect();
            points.dedup();
            points
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use vecscribe_imaging::Grey;

    use super::*;
    use crate::Room;
    use crate::simulated::{Written, in_squares, written_at};

    /// A sheet as if its photo had been read, small letters so high.
    fn sheet(font: &str, high: f64, seed: u64, state: State) -> SheetRead {
        let places = in_squares(Sheet::Russian);
        let room = Room { across: 15.0, above: 15.0, below: 5.0 };
        let letter = |(w, &(ch, x, line)): (Written, &(char, f64, f64))| {
            let own = |p: &Point| Point::new(p.x - x, p.y - line);
            let strokes = w.strokes.iter().map(|s| s.iter().map(own).collect()).collect();
            Letter { ch, state, strokes, room, picture: Grey::filled(1, 1, 255) }
        };
        let letters = written_at(&places, 15.0, high, font, seed).into_iter().zip(&places).map(letter).collect();
        SheetRead { sheet: Sheet::Russian, paper: Paper::Squared, letters, unclear: None }
    }

    #[test]
    fn a_sheet_filled_in_again_gives_other_ways_to_write_and_the_same_photo_none() {
        let mut all = Handwriting::new();
        all.add(sheet("pangolin", 5.0, 1, State::Good));
        let once = all.font("Мой").expect("there are letters enough");
        assert!(once.more.is_empty());
        all.add(sheet("pangolin", 5.0, 1, State::Good));
        assert_eq!(all.font("Мой").as_ref(), Ok(&once), "the same writing in another photo");

        // another hand, much smaller: it is brought to the size of the first
        all.add(sheet("caveat", 3.8, 2, State::Good));
        let font = all.font("Мой").expect("there are letters enough");
        assert_eq!(font.glyphs, once.glyphs, "what was read first stays the first");
        assert!(font.more.len() > 60, "{}", font.more.len());
        let ratio = |ch: char| height(&font.others(ch)[0]).expect("it has ink") / height(font.strokes(ch)).expect("it has ink");
        let mut ratios: Vec<f64> = MEASURED.chars().filter(|&ch| !font.others(ch).is_empty()).map(ratio).collect();
        ratios.sort_by(f64::total_cmp);
        assert!((0.93..1.07).contains(&ratios[ratios.len() / 2]), "{ratios:?}");

        for (seed, font) in ["neucha", "shantell", "propis"].into_iter().enumerate() {
            all.add(sheet(font, 5.0, 3 + seed as u64, State::Good));
        }
        assert!(all.font("Мой").expect("there are letters enough").more.values().all(|ways| ways.len() < WAYS));
    }

    #[test]
    fn an_odd_letter_is_taken_only_while_there_is_no_better_one() {
        use crate::Doubt::Size;
        let mut all = Handwriting::new();
        let taken = |all: &Handwriting, ch: char| -> Vec<bool> {
            all.letters(Sheet::Russian).iter().filter(|s| s.letter.ch == ch).map(|s| s.taken).collect()
        };
        all.add(sheet("pangolin", 5.0, 1, State::TooLittle));
        assert_eq!(taken(&all, 'а'), [false]);
        all.add(sheet("pangolin", 5.0, 1, State::Doubtful(Size)));
        assert_eq!(taken(&all, 'а'), [true], "it takes the place of one that will not do");
        all.add(sheet("caveat", 5.0, 2, State::Good));
        assert_eq!(taken(&all, 'а'), [true, false], "the good one is the first now");
        all.set_taken('а', 1, true);
        all.set_taken('б', 0, false);
        assert_eq!((taken(&all, 'а'), taken(&all, 'б')), (vec![true, true], vec![false, false]));
        let font = all.font("Мой").expect("there are letters enough");
        assert!(font.others('а').len() == 1 && !font.has('б'));
    }
}
