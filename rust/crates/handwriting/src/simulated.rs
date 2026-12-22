//! Photos of filled forms for the tests, made without paper or camera: the form drawn into a picture, letters of the
//! program's own fonts written into it with an unsteady hand, all of it seen at an angle in uneven light.

use vecscribe_fonts::{FontLibrary, Typeface};
use vecscribe_geometry::{Point, Stroke, in_parallel};
use vecscribe_imaging::Grey;

use crate::plane::Plane;
use crate::sheet::{CELL, PAGE, X_HEIGHT};
use crate::{FormPage, Lang, Sheet, Way, form_page};

/// Numbers by chance, the same every time.
pub(crate) struct Chance(u64);

impl Chance {
    pub(crate) fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// From -1 to 1.
    pub(crate) fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1_u64 << 52) as f64 - 1.0
    }
}

/// How the form got onto paper.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Paper {
    /// In its colours.
    Colour,
    /// By a printer that makes everything black.
    AllBlack,
    /// By the plotter with a pen this wide.
    Drawn(f64),
}

/// A letter as it was truly written, millimetres on the sheet.
pub(crate) struct Written {
    pub(crate) ch: char,
    pub(crate) strokes: Vec<Stroke>,
}

/// The letters of a sheet in the hand of one of the program's fonts.
pub(crate) fn written(sheet: Sheet, font: &str, seed: u64) -> Vec<Written> {
    let library = FontLibrary::new("no such folder");
    let mut face = Typeface::new(library.chain(Some(font)).expect("a font of the program")).expect("it can be measured");
    let mut chance = Chance::new(seed);
    let mut out = Vec::new();
    for cell in sheet.cells() {
        let Some(glyph) = face.glyph(cell.ch) else { continue };
        let size = X_HEIGHT * (1.0 + 0.06 * chance.next());
        let left = cell.x + (CELL.0 - glyph.width * size) / 2.0 + chance.next();
        let line = cell.line() + 0.3 * chance.next();
        let (a, b, c, d) = (chance.next(), chance.next(), 3.0 * chance.next(), 3.0 * chance.next());
        let place = |p: &Point| {
            let (x, y) = (left + p.x * size, line + p.y * size);
            Point::new(x + 0.12 * a * (0.8 * y + c).sin(), y + 0.12 * b * (0.7 * x + d).sin())
        };
        let strokes = glyph.strokes.iter().map(|s| s.iter().map(place).collect()).collect();
        out.push(Written { ch: cell.ch, strokes });
    }
    out
}

/// Paper seen from straight above: how much light every spot gives back.
#[derive(Clone)]
pub(crate) struct Sheeted {
    light: Vec<f32>,
    width: usize,
    px: f64,
}

impl Sheeted {
    /// A sheet of the form with nothing written.
    pub(crate) fn printed(sheet: Sheet, paper: Paper, px: f64) -> Self {
        let mut out = Self::blank(px);
        let way = if matches!(paper, Paper::Drawn(_)) { Way::Drawn } else { Way::Printed };
        let page: FormPage = form_page(sheet, way, Lang::Ru);
        if let Paper::Drawn(pen) = paper {
            page.pen_strokes(pen).iter().for_each(|s| out.line(s, pen, 0.2));
            return out;
        }
        for f in &page.fills {
            let middle = f.y + f.height / 2.0;
            for y in (0..(PAGE.1 * px) as usize).filter(|&y| ((y as f64 + 0.5) / px - middle).abs() < f.height / 2.0) {
                let (from, to) = ((f.x * px).round() as usize, ((f.x + f.width) * px).round() as usize);
                out.light[y * out.width + from..y * out.width + to].fill(0.1);
            }
        }
        for l in &page.lines {
            let [r, g, b] = l.tone.rgb().map(f64::from);
            let light = if paper == Paper::AllBlack { 0.1 } else { (0.299 * r + 0.587 * g + 0.114 * b) / 255.0 };
            out.line(&l.stroke, l.width, light.max(0.1) as f32);
        }
        out
    }

    /// Paper with nothing on it.
    pub(crate) fn blank(px: f64) -> Self {
        let (width, height) = ((PAGE.0 * px) as usize, (PAGE.1 * px) as usize);
        Self { light: vec![1.0; width * height], width, px }
    }

    /// Something laid on the sheet, from one corner to the other, millimetres.
    pub(crate) fn cover(&mut self, from: (f64, f64), to: (f64, f64), light: f32) {
        let at = |v: f64| (v * self.px) as usize;
        for y in at(from.1)..at(to.1) {
            self.light[y * self.width + at(from.0)..y * self.width + at(to.0)].fill(light);
        }
    }

    /// A stroke of a pen: `light` is what its ink gives back.
    pub(crate) fn line(&mut self, stroke: &[Point], wide: f64, light: f32) {
        let px = self.px;
        let height = self.light.len() / self.width;
        let half = wide * px / 2.0;
        // the ink of one stroke does not add up where it meets itself
        let mut ink: std::collections::HashMap<usize, f32> = std::collections::HashMap::new();
        let dot = [stroke[0], stroke[0]];
        let parts = if stroke.len() == 1 { dot.windows(2) } else { stroke.windows(2) };
        for w in parts {
            let (a, b) = ((w[0].x * px, w[0].y * px), (w[1].x * px, w[1].y * px));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let long = dx * dx + dy * dy;
            let reach = half + 1.0;
            let cut = |v: f64, most: usize| (v.max(0.0) as usize).min(most);
            for y in cut(a.1.min(b.1) - reach, height)..cut(a.1.max(b.1) + reach + 1.0, height) {
                for x in cut(a.0.min(b.0) - reach, self.width)..cut(a.0.max(b.0) + reach + 1.0, self.width) {
                    let p = (x as f64 + 0.5 - a.0, y as f64 + 0.5 - a.1);
                    let k = if long > 0.0 { ((p.0 * dx + p.1 * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
                    let far = (p.0 - k * dx).hypot(p.1 - k * dy);
                    let share = (half - far + 0.5).clamp(0.0, 1.0).min(2.0 * half) as f32;
                    if share > 0.0 {
                        let there = ink.entry(y * self.width + x).or_default();
                        *there = there.max(share);
                    }
                }
            }
        }
        for (i, share) in ink {
            self.light[i] *= 1.0 - share * (1.0 - light);
        }
    }

    /// Letters written with a pen.
    pub(crate) fn write(&mut self, letters: &[Written], wide: f64, light: f32) {
        for s in letters.iter().flat_map(|l| &l.strokes) {
            self.line(s, wide, light);
        }
    }

    fn at(&self, x: f64, y: f64) -> f32 {
        let (x, y) = (x * self.px - 0.5, y * self.px - 0.5);
        let height = self.light.len() / self.width;
        let (x0, y0) = (x.max(0.0) as usize, y.max(0.0) as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(height - 1));
        let (x0, y0) = (x0.min(x1), y0.min(y1));
        let (fx, fy) = ((x - x0 as f64).clamp(0.0, 1.0) as f32, (y - y0 as f64).clamp(0.0, 1.0) as f32);
        let row = |y: usize| self.light[y * self.width + x0] * (1.0 - fx) + self.light[y * self.width + x1] * fx;
        row(y0) * (1.0 - fy) + row(y1) * fy
    }
}

/// How a photo is taken.
#[derive(Debug, Clone)]
pub(crate) struct Camera {
    /// Pixels across and down.
    pub(crate) size: (usize, usize),
    /// Where the corners of the paper are in the photo, clockwise from its own top left one, shares of the photo.
    pub(crate) corners: [(f64, f64); 4],
    /// How far the middle of the paper is pushed aside by its curl, millimetres.
    pub(crate) curl: f64,
    /// How far the lens moves the corners of the photo, a share of their distance from its middle.
    pub(crate) lens: f64,
    /// The light on white paper where it is brightest, 0 to 255.
    pub(crate) bright: f64,
    /// Pixels an edge is spread.
    pub(crate) blur: f32,
    /// Tones the noise goes up and down.
    pub(crate) noise: f64,
}

impl Camera {
    /// A phone held a little askew over the sheet, the light from one side, a shadow over a corner.
    pub(crate) fn phone(size: (usize, usize)) -> Self {
        Self {
            size,
            corners: [(0.09, 0.07), (0.93, 0.045), (0.965, 0.95), (0.035, 0.93)],
            curl: 0.0,
            lens: 0.0,
            bright: 235.0,
            blur: 0.0008 * size.1 as f32 / 2.0,
            noise: 5.0,
        }
    }

    /// Turned by so many quarters: the photo as it comes from a phone held another way.
    pub(crate) fn turned(mut self, quarters: usize) -> Self {
        for _ in 0..quarters {
            self.size = (self.size.1, self.size.0);
            self.corners = self.corners.map(|(x, y)| (1.0 - y, x));
        }
        self
    }

    pub(crate) fn photo(&self, sheet: &Sheeted) -> Grey {
        let (width, height) = self.size;
        let seen = self.corners.map(|(x, y)| (x * width as f64, y * height as f64));
        let onto = Plane::through(&seen, &[(0.0, 0.0), (PAGE.0, 0.0), PAGE, (0.0, PAGE.1)]).expect("the corners are apart");
        let rows = in_parallel(height, |y| {
            let mut chance = Chance::new(y as u64 * 7919);
            (0..width)
                .map(|x| {
                    // from -1 to 1 across and down
                    let (u, v) = (x as f64 / width as f64 * 2.0 - 1.0, y as f64 / height as f64 * 2.0 - 1.0);
                    let pushed = 1.0 + self.lens * (u * u + v * v) / 2.0;
                    let place = ((u * pushed + 1.0) / 2.0 * width as f64, (v * pushed + 1.0) / 2.0 * height as f64);
                    let mut p = onto.at(place);
                    let bent = (p.1 / PAGE.1 * std::f64::consts::PI).sin();
                    p = (p.0 + self.curl * bent, p.1 + 0.6 * self.curl * (p.0 / PAGE.0 * 4.0).sin() * bent);
                    let paper = (0.0..PAGE.0).contains(&p.0) && (0.0..PAGE.1).contains(&p.1);
                    // a table of dark wood
                    let light =
                        if paper { f64::from(sheet.at(p.0, p.1)) } else { 0.32 + 0.05 * (0.9 * p.1 + (0.05 * p.0).sin()).sin() };
                    let falls = 0.8 - 0.2 * u + 0.1 * v;
                    let shade = 1.0 - 0.42 / (1.0 + (-(u + 0.7 * v - 0.75) * 26.0).exp());
                    (light * falls * shade * self.bright + self.noise * (chance.next() + chance.next())).clamp(0.0, 255.0) as u8
                })
                .collect::<Vec<u8>>()
        });
        Grey::new(width, height, rows.concat()).gaussian_blur(self.blur)
    }
}

/// How near what was read is to what was written.
#[derive(Debug, Default)]
pub(crate) struct Nearness {
    /// Letters written, and those found that will do.
    pub(crate) written: usize,
    pub(crate) found: usize,
    /// For every letter the farthest any of its true line is from the strokes read, and the other way round,
    /// millimetres; a little of both ends is left out.
    pub(crate) missed: Vec<(char, f64)>,
    pub(crate) added: Vec<(char, f64)>,
    /// Letters whose dots or number of strokes differ much.
    pub(crate) points: usize,
    pub(crate) length: f64,
}

/// The distance that all but `share` of the points along some strokes are within from others.
fn off(from: &[Stroke], to: &[Stroke], share: f64) -> f64 {
    let mut far = Vec::new();
    for s in from {
        let ends = [s[0], s[0]];
        for w in if s.len() == 1 { ends.windows(2) } else { s.windows(2) } {
            let steps = (vecscribe_geometry::distance(w[0], w[1]) / 0.1).ceil().max(1.0) as usize;
            for i in 0..steps {
                let k = i as f64 / steps as f64;
                far.push(nearest(Point::new(w[0].x + (w[1].x - w[0].x) * k, w[0].y + (w[1].y - w[0].y) * k), to));
            }
        }
    }
    far.sort_by(f64::total_cmp);
    far.get(((far.len() as f64 * (1.0 - share)) as usize).min(far.len().saturating_sub(1))).copied().unwrap_or(f64::INFINITY)
}

fn nearest(p: Point, strokes: &[Stroke]) -> f64 {
    let mut best = f64::INFINITY;
    for s in strokes {
        let ends = [s[0], s[0]];
        for w in if s.len() == 1 { ends.windows(2) } else { s.windows(2) } {
            let (dx, dy) = (w[1].x - w[0].x, w[1].y - w[0].y);
            let long = dx * dx + dy * dy;
            let k = if long > 0.0 { (((p.x - w[0].x) * dx + (p.y - w[0].y) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
            best = best.min((p.x - w[0].x - k * dx).hypot(p.y - w[0].y - k * dy));
        }
    }
    best
}

/// Compares the letters of a sheet with what was written.
pub(crate) fn compared(read: &crate::SheetRead, truth: &[Written]) -> Nearness {
    let mut out = Nearness { written: truth.len(), ..Nearness::default() };
    for cell in read.sheet.cells() {
        let Some(letter) = read.letters.iter().find(|l| l.ch == cell.ch && l.state.usable()) else { continue };
        let Some(truth) = truth.iter().find(|w| w.ch == cell.ch) else { continue };
        let place = |p: &Point| Point::new(p.x + cell.x, p.y + cell.line());
        let strokes: Vec<Stroke> = letter.strokes.iter().map(|s| s.iter().map(place).collect()).collect();
        out.found += 1;
        out.missed.push((cell.ch, off(&truth.strokes, &strokes, 0.03)));
        out.added.push((cell.ch, off(&strokes, &truth.strokes, 0.03)));
        out.points += strokes.iter().map(Vec::len).sum::<usize>();
        out.length += strokes.iter().flat_map(|s| s.windows(2)).map(|w| vecscribe_geometry::distance(w[0], w[1])).sum::<f64>();
    }
    out
}
