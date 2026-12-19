//! A stroke font made ready for laying out notes.
//!
//! Fonts differ in units, baseline and size of the letters, and store no advance widths. A [`Typeface`] measures the font
//! itself and serves glyphs with the baseline at y = 0, up negative, small letters 1 high, the ink beginning at x = 0.
//! Signs that are common in notes and missing in a font are replaced or drawn.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use vecscribe_geometry::{Point, Stroke};

use crate::{FontError, StrokeFont, signs};

/// Horizontal bands by which the sides of neighbouring letters are compared, in heights of small letters.
const BAND_TOP: f64 = -2.4;
const BAND_HEIGHT: f64 = 0.15;
const BANDS: usize = 24;

/// The most two letters are moved together when ink of both faces each other.
pub const MAX_KERN: f64 = 0.9;
/// The most they are moved together when they only pass above or below one another.
pub const LOOSE_KERN: f64 = 0.45;

/// Small letters by which the size of a font is measured.
const MEASURED: &str = "аеинопстмхкшгяaceimnorsuvwxz";
/// Fewer of them tell too little.
const LEAST_MEASURED: usize = 3;

type Side = [Option<f64>; BANDS];

/// A letter, ready to be placed.
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphShape {
    /// What is drawn.
    pub strokes: Vec<Stroke>,
    /// Width of the ink.
    pub width: f64,
    /// Where the ink of each band begins and ends.
    left: Side,
    right: Side,
}

impl GlyphShape {
    /// Something without ink that takes up room.
    #[must_use]
    pub const fn room(width: f64) -> Self {
        Self { strokes: Vec::new(), width, left: [None; BANDS], right: [None; BANDS] }
    }

    /// None without any ink.
    fn new<'s>(strokes: impl Iterator<Item = &'s Stroke> + Clone) -> Option<Self> {
        let strokes = strokes.filter(|s| !s.is_empty());
        let xs = || strokes.clone().flatten().map(|p| p.x);
        let left = xs().reduce(f64::min)?;
        let right = xs().reduce(f64::max)?;
        let moved: Vec<Stroke> = strokes.clone().map(|s| s.iter().map(|p| Point::new(p.x - left, p.y)).collect()).collect();
        let (begins, ends) = sides(&moved);
        Some(Self { strokes: moved, width: right - left, left: begins, right: ends })
    }
}

/// How much closer b may stand to a than their widths suggest.
///
/// A flag, a bar or a tail makes a letter wider than the part that faces the neighbour ("Го", "об"), which leaves holes
/// in words.
#[must_use]
pub fn kern(a: &GlyphShape, b: &GlyphShape) -> f64 {
    let mut room: Option<f64> = None;
    for (i, inner) in b.left.iter().enumerate().filter_map(|(i, x)| x.map(|x| (i, x))) {
        let facing = &a.right[i.saturating_sub(1)..(i + 2).min(BANDS)];
        if let Some(nearest) = facing.iter().flatten().copied().reduce(f64::max) {
            let gap = a.width - nearest + inner;
            room = Some(room.map_or(gap, |r| r.min(gap)));
        }
    }
    room.map_or(LOOSE_KERN, |r| r.clamp(0.0, MAX_KERN))
}

fn sides(strokes: &[Stroke]) -> (Side, Side) {
    let (mut lefts, mut rights): (Side, Side) = ([None; BANDS], [None; BANDS]);
    let mut add = |p: Point, q: Point| {
        let n = ((q.y - p.y).abs() / (BAND_HEIGHT / 2.0)).ceil().max(1.0) as usize;
        for k in 0..=n {
            let (k, n) = (k as f64, n as f64);
            let (x, y) = (p.x + (q.x - p.x) * k / n, p.y + (q.y - p.y) * k / n);
            let band = (((y - BAND_TOP) / BAND_HEIGHT).max(0.0) as usize).min(BANDS - 1);
            lefts[band] = Some(lefts[band].map_or(x, |v| v.min(x)));
            rights[band] = Some(rights[band].map_or(x, |v| v.max(x)));
        }
    };
    for stroke in strokes {
        if let [dot] = stroke[..] {
            add(dot, dot);
        }
        for pair in stroke.windows(2) {
            add(pair[0], pair[1]);
        }
    }
    (lefts, rights)
}

#[derive(Debug, Clone)]
struct Measured {
    font: Arc<StrokeFont>,
    baseline: f64,
    /// Height of small letters, in units of the font.
    unit: f64,
}

impl Measured {
    fn new(font: Arc<StrokeFont>) -> Result<Self, FontError> {
        let (mut tops, mut bottoms) = (Vec::new(), Vec::new());
        for ch in MEASURED.chars() {
            let ys = || font.strokes(ch).iter().flatten().map(|p| p.y);
            if let (Some(top), Some(bottom)) = (ys().reduce(f64::min), ys().reduce(f64::max)) {
                tops.push(top);
                bottoms.push(bottom);
            }
        }
        if tops.len() < LEAST_MEASURED {
            return Err(FontError::NoSmallLetters);
        }
        let baseline = median(bottoms);
        let unit = baseline - median(tops);
        if unit > 0.0 { Ok(Self { font, baseline, unit }) } else { Err(FontError::Unmeasurable) }
    }

    fn glyph(&self, ch: char) -> Option<GlyphShape> {
        let scale = |p: &Point| Point::new(p.x / self.unit, (p.y - self.baseline) / self.unit);
        let strokes: Vec<Stroke> = self.font.strokes(ch).iter().map(|s| s.iter().map(scale).collect()).collect();
        GlyphShape::new(strokes.iter())
    }
}

/// The middle value, or the mean of the two in the middle; zero of none.
fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let half = values.len() / 2;
    match (values.get(half), values.len() % 2) {
        (Some(&middle), 1) => middle,
        (Some(&upper), _) => (values[half - 1] + upper) / 2.0,
        (None, _) => 0.0,
    }
}

/// One or more fonts; the first one that has a letter wins.
#[derive(Debug, Clone)]
pub struct Typeface {
    fonts: Vec<Measured>,
    cache: HashMap<char, Option<Arc<GlyphShape>>>,
    missing: BTreeSet<char>,
}

impl Typeface {
    /// # Errors
    ///
    /// Without fonts, and when the letters of one cannot be measured.
    pub fn new(fonts: impl IntoIterator<Item = Arc<StrokeFont>>) -> Result<Self, FontError> {
        let fonts = fonts.into_iter().map(Measured::new).collect::<Result<Vec<_>, _>>()?;
        if fonts.is_empty() {
            return Err(FontError::NoFonts);
        }
        Ok(Self { fonts, cache: HashMap::new(), missing: BTreeSet::new() })
    }

    /// The shape of a letter; none, and noted as missing, when neither a font has it nor is it known how to draw it.
    pub fn glyph(&mut self, ch: char) -> Option<Arc<GlyphShape>> {
        if let Some(known) = self.cache.get(&ch) {
            return known.clone();
        }
        let found = self.find(ch).map(Arc::new);
        if found.is_none() {
            self.missing.insert(ch);
        }
        self.cache.insert(ch, found.clone());
        found
    }

    /// The letters asked for that could not be drawn.
    #[must_use]
    pub fn missing(&self) -> &BTreeSet<char> {
        &self.missing
    }

    fn find(&self, ch: char) -> Option<GlyphShape> {
        [Some(ch), signs::instead(ch)].into_iter().flatten().find_map(|candidate| {
            let of_a_font = self.fonts.iter().find_map(|f| f.glyph(candidate));
            of_a_font.or_else(|| GlyphShape::new(signs::shape(candidate)?.iter()))
        })
    }
}
