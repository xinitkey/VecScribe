//! A TTF or OTF font as a stroke font, by drawing each letter large and tracing its middle (`convert.py`).
//!
//! The letters are drawn from their outlines without the hints of the font, which at 360 pixels to the em move an edge
//! by less than a pixel; so the strokes are close to those of the Python version but not the same to the unit.

use std::thread;

use ab_glyph_rasterizer::{Rasterizer, point};
use ttf_parser::{Face, OutlineBuilder, name_id};
use vecscribe_geometry::{Point, Stroke};
use vecscribe_imaging::{Mask, Tracing, Xy};

use crate::{FontError, StrokeFont};

/// Units of the font made.
const UNITS: f64 = 1000.0;
/// The size of the em while tracing: half a pixel is 0.004 mm at letters of 2.7 mm.
const EM_PX: f64 = 360.0;
/// Room around a letter, pixels.
const PAD: i64 = 24;

const RUSSIAN: &str = "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдеёжзийклмнопрстуфхцчшщъыьэюя";
const UKRAINIAN: &str = "ҐЄІЇґєії";
const LATIN: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const DIGITS: &str = "0123456789";
const SIGNS: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~«»„“”‘’–—…№§°±×÷≤≥≠≈√∞•→←ÄÖÜäöüßÉÈÀÇéèàç";

/// The letters traced when none are asked for, each once, in this order.
fn default_chars() -> String {
    [RUSSIAN, UKRAINIAN, LATIN, DIGITS, SIGNS].concat()
}

/// `convert_ttf`: the letters the font really has, traced; `name` and `chars` as the font and all letters when empty.
///
/// # Errors
///
/// When the data is no TTF or OTF font, and when it has none of the letters.
pub fn convert_ttf(data: &[u8], name: &str, chars: &str, source: &str) -> Result<StrokeFont, FontError> {
    let face = Face::parse(data, 0).map_err(|e| FontError::NotATtf(e.to_string()))?;
    let family = face
        .names()
        .into_iter()
        .filter(|n| n.name_id == name_id::FAMILY)
        .find_map(|n| n.to_string())
        .filter(|n| !n.trim().is_empty());
    let name = Some(name.trim()).filter(|n| !n.is_empty()).map(str::to_owned).or(family).unwrap_or_else(|| "Font".to_owned());
    let chars = if chars.trim().is_empty() { default_chars() } else { chars.trim().to_owned() };
    let mut wanted: Vec<char> = Vec::new();
    for ch in chars.chars() {
        if !ch.is_whitespace() && !wanted.contains(&ch) && face.glyph_index(ch).is_some() {
            wanted.push(ch);
        }
    }
    let helpers = thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 8);
    let share = wanted.len().div_ceil(helpers).max(1);
    let traced: Vec<(char, Vec<Stroke>)> = thread::scope(|s| {
        let face = &face;
        let workers: Vec<_> = wanted
            .chunks(share)
            .map(|part| s.spawn(move || part.iter().map(|&ch| (ch, trace(face, ch))).collect::<Vec<_>>()))
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("tracing a letter does not panic")).collect()
    });
    let glyphs: std::collections::BTreeMap<String, Vec<Stroke>> =
        traced.into_iter().filter(|(_, strokes)| !strokes.is_empty()).map(|(ch, strokes)| (ch.to_string(), strokes)).collect();
    if glyphs.is_empty() {
        return Err(FontError::NoGlyphs);
    }
    Ok(StrokeFont { name, glyphs, units: UNITS as i64, source: source.to_owned(), ..StrokeFont::default() })
}

/// The outline of a letter, pixels: x to the right, y down, the start of the baseline at `origin`.
struct Pen<'r> {
    raster: &'r mut Rasterizer,
    scale: f64,
    origin: (f64, f64),
    start: (f32, f32),
    at: (f32, f32),
}

impl Pen<'_> {
    fn to(&self, x: f32, y: f32) -> (f32, f32) {
        let x = self.origin.0 + f64::from(x) * self.scale;
        let y = self.origin.1 - f64::from(y) * self.scale;
        (x as f32, y as f32)
    }
}

impl OutlineBuilder for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.to(x, y);
        self.at = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.to(x, y);
        self.raster.draw_line(point(self.at.0, self.at.1), point(p.0, p.1));
        self.at = p;
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (c, p) = (self.to(x1, y1), self.to(x, y));
        self.raster.draw_quad(point(self.at.0, self.at.1), point(c.0, c.1), point(p.0, p.1));
        self.at = p;
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c1, c2, p) = (self.to(x1, y1), self.to(x2, y2), self.to(x, y));
        self.raster.draw_cubic(point(self.at.0, self.at.1), point(c1.0, c1.1), point(c2.0, c2.1), point(p.0, p.1));
        self.at = p;
    }

    fn close(&mut self) {
        if self.at != self.start {
            self.raster.draw_line(point(self.at.0, self.at.1), point(self.start.0, self.start.1));
        }
        self.at = self.start;
    }
}

/// `_trace`: one letter as strokes in units of the font; none for a letter without ink.
fn trace(face: &Face<'_>, ch: char) -> Vec<Stroke> {
    let Some(id) = face.glyph_index(ch) else { return Vec::new() };
    let Some(bbox) = face.glyph_bounding_box(id) else { return Vec::new() };
    let scale = EM_PX / f64::from(face.units_per_em());
    let left = (f64::from(bbox.x_min) * scale).floor() as i64;
    let right = (f64::from(bbox.x_max) * scale).ceil() as i64;
    let top = (-f64::from(bbox.y_max) * scale).floor() as i64;
    let bottom = (-f64::from(bbox.y_min) * scale).ceil() as i64;
    if right <= left || bottom <= top {
        return Vec::new();
    }
    let (width, height) = ((right - left + 2 * PAD) as usize, (bottom - top + 2 * PAD) as usize);
    let origin = ((PAD - left) as f64, (PAD - top) as f64);
    let mut raster = Rasterizer::new(width, height);
    let mut pen = Pen { raster: &mut raster, scale, origin, start: (0.0, 0.0), at: (0.0, 0.0) };
    if face.outline_glyph(id, &mut pen).is_none() {
        return Vec::new();
    }
    let mut ink = vec![false; width * height];
    raster.for_each_pixel(|i, alpha| ink[i] = alpha * 255.0 > 127.0);
    let mask = Mask::new(width, height, ink);
    let mut traced = mask.centerlines(Tracing::smoothed(3.0, 0.45));
    traced.retain(|s| !s.is_empty());
    let dots: Vec<Vec<Xy>> = untraced_blobs(&mask, &traced).into_iter().map(|c| vec![c]).collect();
    traced.extend(dots);
    let k = UNITS / EM_PX;
    traced.into_iter().map(|s| s.into_iter().map(|(x, y)| Point::new((x - origin.0) * k, (y - origin.1) * k)).collect()).collect()
}

/// `_untraced_blobs`: the middles of round dots, whose skeleton is too short to be a stroke.
fn untraced_blobs(mask: &Mask, traced: &[Vec<Xy>]) -> Vec<Xy> {
    let middle = |s: &Vec<Xy>| {
        let n = s.len() as f64;
        (s.iter().map(|p| p.0).sum::<f64>() / n, s.iter().map(|p| p.1).sum::<f64>() / n)
    };
    let middles: Vec<Xy> = traced.iter().map(middle).collect();
    let mut out = Vec::new();
    for runs in components(mask) {
        let x0 = runs.iter().map(|r| r.1).min().unwrap_or(0) as f64;
        let x1 = runs.iter().map(|r| r.2 - 1).max().unwrap_or(0) as f64;
        let y0 = runs.iter().map(|r| r.0).min().unwrap_or(0) as f64;
        let y1 = runs.iter().map(|r| r.0).max().unwrap_or(0) as f64;
        if middles.iter().any(|&(x, y)| (x0..=x1).contains(&x) && (y0..=y1).contains(&y)) {
            continue;
        }
        let (mut n, mut sx, mut sy) = (0.0, 0.0, 0.0);
        for &(y, a, b) in &runs {
            let count = (b - a) as f64;
            n += count;
            sx += (a + b - 1) as f64 * count / 2.0;
            sy += y as f64 * count;
        }
        out.push((sx / n, sy / n));
    }
    out
}

/// A run of ink in a row: the row, its first pixel and the one after its last.
type Run = (usize, usize, usize);

/// `_components`: regions of ink touching at an edge or a corner, as runs (row, first, after the last) of each row.
fn components(mask: &Mask) -> Vec<Vec<Run>> {
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let (w, h) = (mask.width(), mask.height());
    let inked = |x: usize, y: usize| mask.at(x as isize, y as isize);
    let mut runs: Vec<Run> = Vec::new();
    let mut parent: Vec<usize> = Vec::new();
    let mut previous: Vec<usize> = Vec::new();
    for y in 0..h {
        let mut current = Vec::new();
        let mut x = 0;
        while x < w {
            if !inked(x, y) {
                x += 1;
                continue;
            }
            let a = x;
            while x < w && inked(x, y) {
                x += 1;
            }
            let index = runs.len();
            runs.push((y, a, x));
            parent.push(index);
            for &j in &previous {
                if runs[j].1 <= x && a <= runs[j].2 {
                    let (rj, ri) = (find(&mut parent, j), find(&mut parent, index));
                    parent[rj] = ri;
                }
            }
            current.push(index);
        }
        previous = current;
    }
    // the regions in the order of their first run, as Python's dictionary of roots
    let mut order: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    let mut groups: Vec<Vec<Run>> = Vec::new();
    for (i, &run) in runs.iter().enumerate() {
        let root = find(&mut parent, i);
        let at = *order.entry(root).or_insert_with(|| {
            groups.push(Vec::new());
            groups.len() - 1
        });
        groups[at].push(run);
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_of_the_system_becomes_strokes() {
        let Some(data) = ["/System/Library/Fonts/Supplemental/Arial.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"]
            .iter()
            .find_map(|p| std::fs::read(p).ok())
        else {
            return;
        };
        let font = convert_ttf(&data, "", "Ii1Жж.", "test.ttf").expect("a TTF is traced");
        assert_eq!(font.units, 1000);
        assert_eq!(font.glyphs.len(), 6, "{:?}", font.glyphs.keys().collect::<Vec<_>>());
        let i = font.strokes('i');
        assert_eq!(i.len(), 2, "the stem and the dot of i: {i:?}");
        let tall = font.strokes('I').iter().flatten().map(|p| p.y).fold(0.0, f64::min);
        assert!((-760.0..-650.0).contains(&tall), "a capital stands about 0.7 em high: {tall}");
        assert_eq!(font.strokes('.').len(), 1);
        assert!(matches!(convert_ttf(b"not a font", "", "", ""), Err(FontError::NotATtf(_))));
    }
}
