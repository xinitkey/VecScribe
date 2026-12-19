//! Lines of a drawing and its lettering, written with a stroke font.

use std::sync::Arc;

use serde_json::Map;
use vecscribe_fonts::{GlyphShape, StrokeFont, Typeface, kern, subscript, superscript, written_out};
use vecscribe_geometry::Point;
use vecscribe_geometry::python::{hypot, largest, max, min, modulo, smallest, sum};
use vecscribe_text::{is_alnum, is_space};

use crate::DrawError;

/// Points of a drawing at most.
const MAX_POINTS: i64 = 400_000;
/// Height of capitals in heights of small letters, if the font cannot be measured.
const CAP: f64 = 1.45;
/// Between letters, in heights of small letters.
const GAP: f64 = 0.36;
/// A space.
const SPACE: f64 = 1.1;
/// Size of raised and lowered figures.
const SMALL: f64 = 0.6;
/// Mm between the two passes of a thick line.
pub const PEN_STEP: f64 = 0.3;
/// Mm between the lines that blacken an arrow head.
const FILL_STEP: f64 = 0.35;
/// Mm; larger filled shapes are only outlined.
const FILL_LIMIT: f64 = 8.0;

/// A line of a drawing, mm with y down.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Where it goes.
    pub points: Vec<Point>,
    /// Mm.
    pub weight: f64,
    /// Mm, ink and gap in turn; none: solid.
    pub dashes: Vec<f64>,
    /// Mm into the dashes.
    pub start: f64,
}

/// Collects lines in drawing coordinates (mm, y down).
#[derive(Debug, Clone)]
pub struct Sheet {
    /// In the order they were drawn.
    pub lines: Vec<Line>,
    face: Typeface,
    /// Height of capitals, in heights of small letters.
    cap: f64,
    room: i64,
}

/// A letter set in a line: where it begins, its size, how far up it stands, its shape (heights of small letters).
type Set = (f64, f64, f64, Arc<GlyphShape>);

impl Sheet {
    /// # Errors
    ///
    /// Without fonts, or with fonts that cannot be measured.
    pub fn new(fonts: impl IntoIterator<Item = Arc<StrokeFont>>) -> Result<Self, vecscribe_fonts::FontError> {
        let mut face = Typeface::new(fonts)?;
        let shape = face.glyph('Н').or_else(|| face.glyph('H'));
        let top = shape.and_then(|s| s.strokes.iter().flatten().map(|p| p.y).reduce(|a, b| if b < a { b } else { a }));
        let cap = match top {
            Some(top) if top < -0.5 => -top,
            _ => CAP,
        };
        Ok(Self { lines: Vec::new(), face, cap, room: MAX_POINTS })
    }

    /// Adds a line; one without points, or with one that is not a number, is left out.
    ///
    /// # Errors
    ///
    /// When the drawing has more points than a pen should draw.
    pub fn add(&mut self, points: Vec<Point>, weight: f64, dashes: Vec<f64>) -> Result<(), DrawError> {
        self.add_from(points, weight, dashes, 0.0)
    }

    /// Adds a line whose dashes begin `start` mm into their pattern.
    ///
    /// # Errors
    ///
    /// As [`Sheet::add`].
    pub fn add_from(&mut self, points: Vec<Point>, weight: f64, dashes: Vec<f64>, start: f64) -> Result<(), DrawError> {
        if points.is_empty() || !points.iter().all(|p| p.x.is_finite() && p.y.is_finite()) {
            return Ok(());
        }
        self.room -= points.len() as i64;
        if self.room < 0 {
            return Err(DrawError::new("drawing_lines", Map::new(), "the drawing has too many lines"));
        }
        self.lines.push(Line { points, weight, dashes, start });
        Ok(())
    }

    /// Height of capitals, in heights of small letters.
    #[must_use]
    pub fn cap(&self) -> f64 {
        self.cap
    }

    /// A filled shape: blackened when it is small (an arrow head), else outlined; a thin one is a line.
    ///
    /// # Errors
    ///
    /// As [`Sheet::add`].
    pub fn fill(&mut self, loops: Vec<Vec<Point>>, weight: f64) -> Result<(), DrawError> {
        let loops: Vec<Vec<Point>> = loops.into_iter().filter(|lp| lp.len() > 1).collect();
        let all = || loops.iter().flatten();
        let (Some(left), Some(right), Some(top), Some(bottom)) = (
            smallest(all().map(|p| p.x)),
            largest(all().map(|p| p.x)),
            smallest(all().map(|p| p.y)),
            largest(all().map(|p| p.y)),
        ) else {
            return Ok(());
        };
        let (w, h) = (right - left, bottom - top);
        if min(w, h) < 1.2 * PEN_STEP {
            if w >= h {
                let y = (top + bottom) / 2.0;
                return self.add(vec![Point::new(left, y), Point::new(right, y)], max(h, weight), Vec::new());
            }
            let x = (left + right) / 2.0;
            return self.add(vec![Point::new(x, top), Point::new(x, bottom)], max(w, weight), Vec::new());
        }
        for lp in &loops {
            let mut closed = lp.clone();
            if lp[0] != lp[lp.len() - 1] {
                closed.push(lp[0]);
            }
            self.add(closed, 0.0, Vec::new())?;
        }
        if max(w, h) > FILL_LIMIT {
            return Ok(());
        }
        let mut y = top + FILL_STEP;
        while y < bottom {
            let mut cuts = Vec::new();
            for lp in &loops {
                for (k, a) in lp.iter().enumerate() {
                    let b = lp[(k + 1) % lp.len()];
                    if (a.y <= y) != (b.y <= y) {
                        cuts.push(a.x + (y - a.y) * (b.x - a.x) / (b.y - a.y));
                    }
                }
            }
            // as `list.sort` of Python: by `<` only, equal ones (0 and -0) kept in their order
            for k in 1..cuts.len() {
                let mut j = k;
                while j > 0 && cuts[j] < cuts[j - 1] {
                    cuts.swap(j, j - 1);
                    j -= 1;
                }
            }
            for &[a, b] in cuts.as_chunks::<2>().0 {
                if b - a > 0.1 {
                    self.add(vec![Point::new(a, y), Point::new(b, y)], 0.0, Vec::new())?;
                }
            }
            y += FILL_STEP;
        }
        Ok(())
    }

    /// The glyph, its size and how far up it stands, in heights of small letters.
    pub fn letter(&mut self, ch: char) -> (Option<Arc<GlyphShape>>, f64, f64) {
        if let Some(small) = superscript(ch) {
            return (self.face.glyph(small), SMALL, 0.6 * self.cap);
        }
        if let Some(small) = subscript(ch) {
            return (self.face.glyph(small), SMALL, -0.2 * self.cap);
        }
        (if is_space(ch) { None } else { self.face.glyph(ch) }, 1.0, 0.0)
    }

    /// Every letter of a text.
    fn set(&mut self, text: &str) -> Vec<Set> {
        let mut out = Vec::new();
        let (mut x, mut previous, mut word): (f64, Option<Arc<GlyphShape>>, bool) = (0.0, None, false);
        let expanded: Vec<char> = text
            .chars()
            .flat_map(|c| match written_out(c) {
                Some(text) => text.chars().collect::<Vec<_>>(),
                None => vec![c],
            })
            .collect();
        for ch in expanded {
            let (shape, size, up) = self.letter(ch);
            let Some(shape) = shape else {
                (x, previous) = (x + SPACE, None);
                continue;
            };
            // signs have little ink to face: letters would run into them
            if let Some(before) = &previous {
                x += GAP - kern(before, &shape) * if word && is_alnum(ch) { 1.0 } else { 0.5 };
            }
            out.push((x, size, up, Arc::clone(&shape)));
            x += shape.width * size;
            previous = (size == 1.0).then_some(shape);
            word = is_alnum(ch);
            if previous.is_none() {
                x += GAP / 2.0;
            }
        }
        out
    }

    /// In heights of capitals.
    pub fn text_width(&mut self, text: &str) -> f64 {
        largest(self.set(text).iter().map(|(x, size, _, shape)| x + shape.width * size)).unwrap_or(0.0) / self.cap
    }

    /// Writes a text; `place`: along the baseline and up from it, in heights of capitals -> drawing coordinates.
    ///
    /// # Errors
    ///
    /// As [`Sheet::add`].
    pub fn text(&mut self, text: &str, place: impl Fn(f64, f64) -> Point, weight: f64) -> Result<(), DrawError> {
        for (x, size, up, shape) in self.set(text) {
            for stroke in &shape.strokes {
                let points = stroke.iter().map(|p| place((x + p.x * size) / self.cap, (up - p.y * size) / self.cap)).collect();
                self.add(points, weight, Vec::new())?;
            }
        }
        Ok(())
    }

    /// Letters no font has, in order.
    #[must_use]
    pub fn missing(&self) -> Vec<String> {
        self.face.missing().iter().map(char::to_string).collect()
    }
}

/// Cuts a line into dashes; `pattern`: lengths of ink and gap in turn.
#[must_use]
pub fn dashed(points: &[Point], pattern: &[f64], offset: f64) -> Vec<Vec<Point>> {
    let pattern: Vec<f64> = pattern.iter().copied().cycle().take(pattern.len() * (1 + pattern.len() % 2)).collect();
    let gaps = pattern.iter().skip(1).step_by(2).copied().reduce(|a, b| if b < a { b } else { a });
    let whole = sum(pattern.iter().copied());
    let (Some(&first), Some(smallest_gap)) = (points.first(), gaps) else { return vec![points.to_vec()] };
    if smallest_gap < 0.2 || whole > 1e5 {
        return vec![points.to_vec()];
    }
    let mut i = 0;
    let mut offset = modulo(offset, whole);
    while offset >= pattern[i] {
        offset -= pattern[i];
        i = (i + 1) % pattern.len();
    }
    let mut left = pattern[i] - offset;
    let mut out = Vec::new();
    let mut current: Vec<Point> = if i % 2 == 0 { vec![first] } else { Vec::new() };
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let (length, mut done) = (hypot(b.x - a.x, b.y - a.y), 0.0); // math.hypot, not the C one
        while length - done > left {
            done += left;
            let p = Point::new(a.x + (b.x - a.x) * done / length, a.y + (b.y - a.y) * done / length);
            if i % 2 == 0 {
                current.push(p);
                out.push(std::mem::take(&mut current));
            } else {
                current = vec![p];
            }
            i = (i + 1) % pattern.len();
            left = max(pattern[i], 1e-6);
        }
        left -= length - done;
        if i % 2 == 0 {
            current.push(b);
        }
    }
    if current.len() > 1 {
        out.push(current);
    }
    out
}
