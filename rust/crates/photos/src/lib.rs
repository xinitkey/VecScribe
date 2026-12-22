//! Photos drawn with a pen, as `document/photo.py` of VecScribe draws them: a pen knows only ink and no ink, so
//! tones become the density of lines.
//!
//! So far: the darkness of a photo, lines (a drawing on paper, traced), waves (one line per row that swings more
//! where it is dark), hatching (crossed parallel lines, more layers where it is dark) and shading (rows as close as
//! the pen is wide, worked out like a pen drawing).

mod even;
mod formats;
mod grid;
mod kept;
mod lines;
mod open;
mod photo;
mod portrait;
mod read;
mod shade;
mod sharp;
mod tones;

pub use even::{even_drawing, sharp_contours};
pub use lines::lines;
pub use open::{PhotoError, open_photo};
pub use photo::{DrawnPhoto, Fit, Mode, PhotoOptions, Setting, chosen_mode, draw_opened_photo, draw_photo};
pub use portrait::{contours, is_line_art, pen_drawing};
pub use read::{ReadError, read_photo, tesseract_lines};
pub use shade::shade;
pub use tones::{Tones, darkness};

use vecscribe_imaging::Grey;

/// A stroke in millimetres from the top left corner of the picture.
pub type Stroke = Vec<(f64, f64)>;

/// Pixels of tone per millimetre of paper.
pub const SHADE_PX: f64 = 5.0;
/// Lighter than this stays paper: a straight line is darker than that.
const WHITE: f64 = 0.12;
/// Angle in degrees, offset in line spacings, the darkness from which the layer is drawn.
const HATCH_LAYERS: [(u32, f64, f64); 5] = [(45, 0.0, 0.16), (45, 0.5, 0.36), (135, 0.0, 0.52), (135, 0.5, 0.68), (0, 0.0, 0.82)];

/// How fine a photo is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Detail {
    /// Fewer, wider lines.
    Coarse,
    /// As usual.
    #[default]
    Normal,
    /// More, closer lines.
    Fine,
    /// As clear as a pen can: not in the Python version. Pen drawings and contours are worked out in a way of their own.
    Finest,
}

impl Detail {
    /// From row to row of waves, mm.
    fn row_mm(self) -> f64 {
        match self {
            Self::Coarse => 2.8,
            Self::Normal => 2.0,
            Self::Fine => 1.4,
            Self::Finest => 1.1,
        }
    }

    /// From line to line of hatching, mm.
    fn hatch_mm(self) -> f64 {
        match self {
            Self::Coarse => 1.8,
            Self::Normal => 1.3,
            Self::Fine => 0.9,
            Self::Finest => 0.7,
        }
    }
}

/// `max(a, b)` of Python: the first of equal ones.
pub(crate) fn py_max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// `min(a, b)` of Python: the first of equal ones.
pub(crate) fn py_min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `steady`: rounded to a multiple of 2^-`bits`, so that the last bits of `pow`, `exp`, `sin` and `cos`, which
/// differ between computers, decide nothing.
#[must_use]
pub fn steady(value: f64, bits: u32) -> f64 {
    let k = (1_u64 << bits) as f64;
    (value * k).round_ties_even() / k
}

/// Waves: one line per row; it swings more often and farther where the photo is dark, and goes straight, or lifts,
/// where it is light.  `dark`: -50 (lighter) to 50 (darker); `w` × `h`: the size on paper, mm.
pub fn waves(image: &Grey, detail: Detail, dark: f64, w: f64, h: f64) -> Vec<Stroke> {
    let step = detail.row_mm();
    let d = darkness(image, dark, w, h);
    // what one row stands for: the mean over its height
    let bytes = d.values().iter().map(|&v| (v * 255.0) as u8).collect();
    let blurred = Grey::new(d.width(), d.height(), bytes).box_blur((step * SHADE_PX / 2.0) as f32);
    let d = Tones::of(&blurred);
    let along = (w / 0.1).ceil() as usize;
    let xs: Vec<f64> = (0..along).map(|i| i as f64 * 0.1).collect();
    let mut strokes = Vec::new();
    for n in 0..((h / step) as usize).max(1) {
        let y = (n as f64 + 0.5) * step;
        let tone: Vec<f64> = xs.iter().map(|&x| d.sample(x, y)).collect();
        strokes.extend(wave_row(&tone, y, step, w));
    }
    strokes
}

fn wave_row(tone: &[f64], y: f64, step: f64, w: f64) -> Vec<Stroke> {
    let mut out = Vec::new();
    let mut current: Stroke = Vec::new();
    let (mut x, mut phase, mut blank): (f64, f64, f64) = (0.0, 0.0, 0.0);
    while x <= w {
        let dark = tone[((x / 0.1) as usize).min(tone.len() - 1)];
        if dark < WHITE {
            blank += 0.5;
            if blank > 3.0 && !current.is_empty() {
                // a short light gap is not worth a pen lift
                out.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push((x, y));
            }
            x += 0.5;
            continue;
        }
        if blank > 0.0 {
            (phase, blank) = (0.0, 0.0);
        }
        let cycles = (0.3 + 0.75 * dark) * 2.0 / step; // per mm
        let swing = if dark * 1.15 < 1.0 { dark * 1.15 } else { 1.0 };
        current.push((x, y + 0.47 * step * swing * phase.sin()));
        let dx = if 1.0 / (cycles * 8.0) < 0.4 { 1.0 / (cycles * 8.0) } else { 0.4 };
        phase += 2.0 * std::f64::consts::PI * cycles * dx;
        x += dx;
    }
    if !current.is_empty() {
        out.push(current);
    }
    out.into_iter().filter(|s| s.len() > 2).map(|s| trimmed(s, y)).collect()
}

/// Without the straight piece that led into the light.
fn trimmed(mut s: Stroke, y: f64) -> Stroke {
    while s.len() > 2 && s[s.len() - 1].1 == y && s[s.len() - 2].1 == y {
        s.pop();
    }
    s
}

/// Hatching: layers of parallel lines, each drawn where the photo is darker than the layer's own darkness.
pub fn hatch(image: &Grey, detail: Detail, dark: f64, w: f64, h: f64) -> Vec<Stroke> {
    let d = darkness(image, dark, w, h);
    let step = detail.hatch_mm();
    let mut strokes = Vec::new();
    for (angle, offset, level) in HATCH_LAYERS {
        // exact numbers: cos and sin of the computer would place the rows a hair apart elsewhere
        let half = 0.5_f64.sqrt();
        let (ux, uy) = match angle {
            0 => (1.0, 0.0),
            45 => (half, half),
            _ => (-half, half),
        };
        let (nx, ny) = (-uy, ux);
        let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)];
        let across: Vec<f64> = corners.iter().map(|&(x, y)| x * nx + y * ny).collect();
        let along: Vec<f64> = corners.iter().map(|&(x, y)| x * ux + y * uy).collect();
        let (lo, hi) = (smallest(&across), largest(&across));
        let (first, last) = ((lo / step - offset).ceil() as i64, (hi / step - offset) as i64);
        let (from, to) = (smallest(&along), largest(&along));
        let count = ((to - from) / 0.2).ceil().max(0.0) as usize;
        for k in first..=last {
            let c = (k as f64 + offset) * step;
            let points: Vec<(f64, f64)> = (0..count)
                .map(|i| {
                    let t = from + 0.2 * i as f64;
                    (c * nx + t * ux, c * ny + t * uy)
                })
                .collect();
            let ink: Vec<bool> =
                points.iter().map(|&(x, y)| x >= 0.0 && x <= w && y >= 0.0 && y <= h && d.sample(x, y) >= level).collect();
            for (a, b) in runs(&ink, 3, 4) {
                strokes.push(vec![points[a], points[b]]);
            }
        }
    }
    strokes
}

/// `min` of Python over a list: the first of equal ones.
fn smallest(values: &[f64]) -> f64 {
    values.iter().copied().fold(values[0], |a, b| if b < a { b } else { a })
}

/// `max` of Python over a list.
fn largest(values: &[f64]) -> f64 {
    values.iter().copied().fold(values[0], |a, b| if b > a { b } else { a })
}

/// First and last index of every stretch of ink; gaps of up to `bridge` closed, stretches shorter than `least`
/// dropped.
fn runs(ink: &[bool], bridge: usize, least: usize) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (i, _) in ink.iter().enumerate().filter(|&(_, &v)| v) {
        match out.last_mut() {
            Some(last) if i - last.1 <= bridge => last.1 = i,
            _ => out.push((i, i)),
        }
    }
    out.retain(|&(a, b)| b - a >= least);
    out
}
