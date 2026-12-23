//! Photos of filled forms for the tests, made without paper or camera: the form drawn into a picture, letters of the
//! program's own fonts written into it with an unsteady hand, all of it seen at an angle in uneven light.

use vecscribe_fonts::{FontLibrary, Typeface};
use vecscribe_geometry::{Point, Stroke, in_parallel};
use vecscribe_imaging::Grey;

use crate::alike::off;
use crate::plane::Plane;
use crate::sheet::{CELL, PAGE, X_HEIGHT};
use crate::squared::{self, SQUARE};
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
pub(crate) enum Print {
    /// In its colours.
    Colour,
    /// By a printer that makes everything black.
    AllBlack,
    /// By the plotter with a pen this wide.
    Drawn(f64),
}

/// A letter as it was truly written, millimetres on the sheet.
#[derive(Debug, Clone)]
pub(crate) struct Written {
    pub(crate) ch: char,
    pub(crate) strokes: Vec<Stroke>,
    /// The line it stands on.
    pub(crate) stands: f64,
}

/// A sheet out of a notebook, millimetres, and where a frame is drawn on it: beside the red line.
pub(crate) const NOTEBOOK: (f64, f64) = (165.0, 205.0);
const FRAME_AT: (f64, f64) = (2.4 + 4.0 * SQUARE, 1.7 + 3.0 * SQUARE);

/// Where the letters of a sheet belong: the left side of the room of each and the line it stands on.
pub(crate) fn on_form(sheet: Sheet) -> Vec<(char, f64, f64)> {
    sheet.cells().iter().map(|c| (c.ch, c.x, c.line())).collect()
}

/// The same on a sheet of a notebook.
pub(crate) fn in_squares(sheet: Sheet) -> Vec<(char, f64, f64)> {
    let place = |(ch, (column, row)): (char, (usize, usize))| {
        (ch, FRAME_AT.0 + column as f64 * SQUARE, FRAME_AT.1 + (row + 3) as f64 * SQUARE)
    };
    squared::places(sheet).map(place).collect()
}

/// The same as people write who do not count the squares: the rows on these lines of the paper, counted from the top of the
/// frame, each rising to its end by so many millimetres.
pub(crate) fn in_rows(sheet: Sheet, rows: &[f64], rise: f64) -> Vec<(char, f64, f64)> {
    let wide = 24.0 * SQUARE;
    let mut lines = sheet.rows().into_iter().zip(rows).flat_map(|(n, &row)| std::iter::repeat_n(row, n));
    let place =
        |(ch, x, _): (char, f64, f64)| Some((ch, x, FRAME_AT.1 + lines.next()? * SQUARE - rise * (x - FRAME_AT.0) / wide));
    in_squares(sheet).into_iter().map_while(place).collect()
}

/// The letters of a form in the hand of one of the program's fonts.
pub(crate) fn written(sheet: Sheet, font: &str, seed: u64) -> Vec<Written> {
    written_at(&on_form(sheet), CELL.0, X_HEIGHT, font, seed)
}

/// Letters each in the middle of a room so wide, small ones so high.
pub(crate) fn written_at(places: &[(char, f64, f64)], wide: f64, high: f64, font: &str, seed: u64) -> Vec<Written> {
    let library = FontLibrary::new("no such folder");
    let mut face = Typeface::new(library.chain(Some(font)).expect("a font of the program")).expect("it can be measured");
    let mut chance = Chance::new(seed);
    let mut out = Vec::new();
    for &(ch, x, stands) in places {
        let Some(glyph) = face.glyph(ch) else { continue };
        let size = high * (1.0 + 0.06 * chance.next());
        let left = x + (wide - glyph.width * size) / 2.0 + chance.next();
        let line = stands + 0.3 * chance.next();
        let (a, b, c, d) = (chance.next(), chance.next(), 3.0 * chance.next(), 3.0 * chance.next());
        let place = |p: &Point| {
            let (x, y) = (left + p.x * size, line + p.y * size);
            Point::new(x + 0.12 * a * (0.8 * y + c).sin(), y + 0.12 * b * (0.7 * x + d).sin())
        };
        let strokes = glyph.strokes.iter().map(|s| s.iter().map(place).collect()).collect();
        out.push(Written { ch, strokes, stands: line });
    }
    out
}

/// Paper seen from straight above: how much light every spot gives back.
#[derive(Clone)]
pub(crate) struct Sheeted {
    light: Vec<f32>,
    width: usize,
    px: f64,
    /// Millimetres.
    size: (f64, f64),
}

/// A squared sheet as people make it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Notebook {
    /// What the lines of the paper give back of the light.
    pub(crate) lines: f32,
    /// Squares within the frame.
    pub(crate) frame: (usize, usize),
    /// How far a corner of the frame is from where lines cross, millimetres.
    pub(crate) askew: f64,
    /// The pen.
    pub(crate) pen: f64,
    pub(crate) ink: f32,
    /// Filled squares.
    pub(crate) filled: usize,
}

impl Notebook {
    pub(crate) fn of(sheet: Sheet) -> Self {
        Self { lines: 0.8, frame: squared::FRAME, askew: 0.4, pen: 0.55, ink: 0.3, filled: usize::from(sheet.number()) }
    }
}

impl Sheeted {
    /// A sheet of the form with nothing written.
    pub(crate) fn printed(sheet: Sheet, paper: Print, px: f64) -> Self {
        let mut out = Self::blank(PAGE, px);
        let way = if matches!(paper, Print::Drawn(_)) { Way::Drawn } else { Way::Printed };
        let page: FormPage = form_page(sheet, way, Lang::Ru);
        if let Print::Drawn(pen) = paper {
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
            let light = if paper == Print::AllBlack { 0.1 } else { (0.299 * r + 0.587 * g + 0.114 * b) / 255.0 };
            out.line(&l.stroke, l.width, light.max(0.1) as f32);
        }
        out
    }

    /// Paper with nothing on it.
    pub(crate) fn blank(size: (f64, f64), px: f64) -> Self {
        let (width, height) = ((size.0 * px) as usize, (size.1 * px) as usize);
        Self { light: vec![1.0; width * height], width, px, size }
    }

    /// A sheet of a notebook with a frame drawn along a ruler and squares filled with a pen.
    pub(crate) fn squared(kind: Notebook, seed: u64, px: f64) -> Self {
        let mut out = Self::blank(NOTEBOOK, px);
        let mut chance = Chance::new(seed);
        let (width, height) = NOTEBOOK;
        let origin = (FRAME_AT.0.rem_euclid(SQUARE), FRAME_AT.1.rem_euclid(SQUARE));
        for i in 0..33 {
            let x = origin.0 + f64::from(i) * SQUARE;
            out.line(&[Point::new(x, 0.0), Point::new(x, height)], 0.2, kind.lines);
        }
        for i in 0..41 {
            let y = origin.1 + f64::from(i) * SQUARE;
            out.line(&[Point::new(0.0, y), Point::new(width, y)], 0.2, kind.lines);
        }
        // the red line
        let red = FRAME_AT.0 - 4.1;
        out.line(&[Point::new(red, 0.0), Point::new(red, height)], 0.35, 0.55);
        let (wide, high) = (kind.frame.0 as f64 * SQUARE, kind.frame.1 as f64 * SQUARE);
        let corners = [(0.0, 0.0), (wide, 0.0), (wide, high), (0.0, high)];
        let corners = corners
            .map(|(x, y)| Point::new(FRAME_AT.0 + x + kind.askew * chance.next(), FRAME_AT.1 + y + kind.askew * chance.next()));
        for i in 0..4 {
            let (a, b) = (corners[i], corners[(i + 1) % 4]);
            // a side ends a little early or late
            let long = vecscribe_geometry::distance(a, b);
            let on = |p: Point, by: f64| Point::new(p.x + (b.x - a.x) / long * by, p.y + (b.y - a.y) / long * by);
            out.line(&[on(a, 0.8 * chance.next()), on(b, 0.8 * chance.next())], kind.pen, kind.ink);
        }
        for i in 0..kind.filled {
            let left = FRAME_AT.0 + i as f64 * SQUARE;
            let hatch: Stroke = (0..14)
                .map(|n| {
                    let x = if n % 2 == 0 { left + 0.5 } else { left + 4.5 };
                    Point::new(x + 0.4 * chance.next(), FRAME_AT.1 + 0.5 + 0.3 * f64::from(n) + 0.1 * chance.next())
                })
                .collect();
            out.line(&hatch, kind.pen, kind.ink);
        }
        out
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
        self.pressed_line(stroke, |_| (wide, light));
    }

    /// A stroke of a pen that is pressed now more, now less: `pen` says how wide the line is and what the ink gives back
    /// after so many millimetres.
    pub(crate) fn pressed_line(&mut self, stroke: &[Point], pen: impl Fn(f64) -> (f64, f32)) {
        let px = self.px;
        let height = self.light.len() / self.width;
        let mut gone = 0.0;
        // the ink of one stroke does not add up where it meets itself
        let mut ink: std::collections::HashMap<usize, f32> = std::collections::HashMap::new();
        let dot = [stroke[0], stroke[0]];
        let parts = if stroke.len() == 1 { dot.windows(2) } else { stroke.windows(2) };
        for w in parts {
            let (wide, light) = pen(gone);
            gone += vecscribe_geometry::distance(w[0], w[1]);
            let half = wide * px / 2.0;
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
                    let share = (half - far + 0.5).clamp(0.0, 1.0).min(2.0 * half) as f32 * (1.0 - light);
                    if share > 0.0 {
                        let there = ink.entry(y * self.width + x).or_default();
                        *there = there.max(share);
                    }
                }
            }
        }
        for (i, share) in ink {
            self.light[i] *= 1.0 - share;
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
    /// Whether the sheet lies among other things, light and dark ones with sharp edges, and not on a bare table.
    pub(crate) among: bool,
    /// Pixels the camera moves while the photo is taken, across and down.
    pub(crate) shake: (f64, f64),
    /// How much darker the creases of a sheet are that was folded in four, a share.
    pub(crate) creases: f64,
    /// How coarse the tones get when the photo is made small to be sent; 0 leaves them, 1 is what messengers do.
    pub(crate) squeezed: f64,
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
            among: false,
            shake: (0.0, 0.0),
            creases: 0.0,
            squeezed: 0.0,
        }
    }

    /// A photo that is so bad, from 0 to 1, each number another one: from farther aside, with less light, by a hand that
    /// is not still, made small to be sent.
    pub(crate) fn bad(bad: f64, seed: u64, paper: (f64, f64)) -> Self {
        let mut chance = Chance::new(seed.wrapping_mul(0x9_1e35).wrapping_add(5));
        let mut between = |least: f64, most: f64| least + (most - least) * (chance.next() + 1.0) / 2.0;
        let long = [2400.0, 1800.0, 1600.0, 1280.0][(between(0.0, 1.2) + 2.79 * bad).min(3.0) as usize];
        let size = ((0.75 * long) as usize, long as usize);
        // the corners of the paper turned in space and seen from so far away
        let (pitch, yaw, roll) = (between(-0.62, 0.62) * bad, between(-0.45, 0.45) * bad, between(-0.3, 0.3) * bad);
        let corners = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)].map(|(x, y): (f64, f64)| {
            let (x, y) = (x * paper.0 / paper.1, y);
            let (x, y) = (x * roll.cos() - y * roll.sin(), x * roll.sin() + y * roll.cos());
            let (y, z) = (y * pitch.cos(), y * pitch.sin());
            let (x, z) = (x * yaw.cos() + z * yaw.sin(), z * yaw.cos() - x * yaw.sin());
            (x * 1.6 / (1.6 + z), y * 1.6 / (1.6 + z))
        });
        let fold = |of: fn(&(f64, f64)) -> f64, with: fn(f64, f64) -> f64| corners.iter().map(of).reduce(with).expect("four");
        let (x0, x1, y0, y1) =
            (fold(|c| c.0, f64::min), fold(|c| c.0, f64::max), fold(|c| c.1, f64::min), fold(|c| c.1, f64::max));
        // in pixels as large as fits, with something around it
        let share = between(0.8, 0.97) * (size.0 as f64 / (x1 - x0)).min(size.1 as f64 / (y1 - y0));
        let place = |(x, y): (f64, f64)| {
            (0.5 + (x - (x0 + x1) / 2.0) * share / size.0 as f64, 0.5 + (y - (y0 + y1) / 2.0) * share / size.1 as f64)
        };
        Self {
            size,
            corners: corners.map(place),
            curl: between(0.0, 3.0 * bad),
            lens: between(-0.02, 0.02) * bad,
            bright: between(240.0 - 110.0 * bad, 240.0),
            blur: (between(0.0003, 0.0004 + 0.0005 * bad) * long) as f32,
            noise: between(2.0, 3.0 + 7.0 * bad),
            among: between(0.0, 1.0) < 0.5 * bad,
            shake: (between(-1.6, 1.6) * bad, between(-1.6, 1.6) * bad),
            creases: (between(-0.2, 0.25) * bad).max(0.0),
            squeezed: between(0.0, 1.2) * bad,
        }
        .turned(if bad > 0.3 { between(0.0, 4.0) as usize % 4 } else { 0 })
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
        let page = sheet.size;
        let onto = Plane::through(&seen, &[(0.0, 0.0), (page.0, 0.0), page, (0.0, page.1)]).expect("the corners are apart");
        let rows = in_parallel(height, |y| {
            let mut chance = Chance::new(y as u64 * 7919);
            // the light at a point of the photo, and where that is from -1 to 1 across and down
            let light = |x: f64, y: f64| {
                let (u, v) = (x / width as f64 * 2.0 - 1.0, y / height as f64 * 2.0 - 1.0);
                let pushed = 1.0 + self.lens * (u * u + v * v) / 2.0;
                let place = ((u * pushed + 1.0) / 2.0 * width as f64, (v * pushed + 1.0) / 2.0 * height as f64);
                let mut p = onto.at(place);
                let bent = (p.1 / page.1 * std::f64::consts::PI).sin();
                p = (p.0 + self.curl * bent, p.1 + 0.6 * self.curl * (p.0 / page.0 * 4.0).sin() * bent);
                if (0.0..page.0).contains(&p.0) && (0.0..page.1).contains(&p.1) {
                    let crease = |v: f64, whole: f64| (-((v - whole / 2.0) / 0.7).powi(2)).exp();
                    f64::from(sheet.at(p.0, p.1)) * (1.0 - self.creases * crease(p.0, page.0).max(crease(p.1, page.1)))
                } else if self.among {
                    let thing = |v: f64| (v / 23.0).floor() as i64;
                    [0.05, 0.9, 0.35, 0.7, 0.12][(3 * thing(p.0 + 0.4 * p.1) + thing(p.1 - 0.2 * p.0)).rem_euclid(5) as usize]
                } else {
                    // a table of dark wood
                    0.32 + 0.05 * (0.9 * p.1 + (0.05 * p.0).sin()).sin()
                }
            };
            (0..width)
                .map(|x| {
                    // a pixel gathers the light from all of its square
                    let parts = [-1.0, 0.0, 1.0].map(|by| by / 3.0);
                    let all = parts.iter().flat_map(|dy| parts.map(|dx| light(x as f64 + dx, y as f64 + dy)));
                    let light = all.sum::<f64>() / 9.0;
                    let (u, v) = (x as f64 / width as f64 * 2.0 - 1.0, y as f64 / height as f64 * 2.0 - 1.0);
                    let falls = 0.8 - 0.2 * u + 0.1 * v;
                    let shade = 1.0 - 0.42 / (1.0 + (-(u + 0.7 * v - 0.75) * 26.0).exp());
                    (light * falls * shade * self.bright + self.noise * (chance.next() + chance.next())).clamp(0.0, 255.0) as u8
                })
                .collect::<Vec<u8>>()
        });
        let still = Grey::new(width, height, rows.concat()).gaussian_blur(self.blur);
        squeezed(shaken(still, self.shake), self.squeezed)
    }
}

/// A photo from a camera that moved so many pixels meanwhile.
fn shaken(photo: Grey, (dx, dy): (f64, f64)) -> Grey {
    if dx.hypot(dy) < 0.05 {
        return photo;
    }
    let (width, height) = (photo.width(), photo.height());
    let rows = in_parallel(height, |y| {
        let at = |x: f64, y: f64| {
            let (x, y) = (x.clamp(0.0, width as f64 - 1.001), y.clamp(0.0, height as f64 - 1.001));
            let (i, j, fx, fy) = (x as usize, y as usize, x.fract(), y.fract());
            let tone = |i: usize, j: usize| f64::from(photo.pixels()[j * width + i]);
            let row = |j: usize| tone(i, j) * (1.0 - fx) + tone(i + 1, j) * fx;
            row(j) * (1.0 - fy) + row(j + 1) * fy
        };
        let mean =
            |x: usize| (-2..=2).map(|k| f64::from(k) / 4.0).map(|k| at(x as f64 + k * dx, y as f64 + k * dy)).sum::<f64>() / 5.0;
        (0..width).map(|x| mean(x).round() as u8).collect::<Vec<u8>>()
    });
    Grey::new(width, height, rows.concat())
}

/// What is left of a photo that was made into a small JPEG: in squares of eight pixels the fine tones get coarse.
fn squeezed(photo: Grey, coarse: f64) -> Grey {
    /// The steps of the tones as the standard has them, for the slow waves first.
    const STEPS: [[f64; 8]; 8] = [
        [16.0, 11.0, 10.0, 16.0, 24.0, 40.0, 51.0, 61.0],
        [12.0, 12.0, 14.0, 19.0, 26.0, 58.0, 60.0, 55.0],
        [14.0, 13.0, 16.0, 24.0, 40.0, 57.0, 69.0, 56.0],
        [14.0, 17.0, 22.0, 29.0, 51.0, 87.0, 80.0, 62.0],
        [18.0, 22.0, 37.0, 56.0, 68.0, 109.0, 103.0, 77.0],
        [24.0, 35.0, 55.0, 64.0, 81.0, 104.0, 113.0, 92.0],
        [49.0, 64.0, 78.0, 87.0, 103.0, 121.0, 120.0, 101.0],
        [72.0, 92.0, 95.0, 98.0, 112.0, 100.0, 103.0, 99.0],
    ];
    if coarse < 0.05 {
        return photo;
    }
    let (width, height) = (photo.width(), photo.height());
    let wave = |k: usize, x: usize| {
        let scale = if k == 0 { 0.125_f64.sqrt() } else { 0.5 };
        scale * ((2 * x + 1) as f64 * k as f64 * std::f64::consts::PI / 16.0).cos()
    };
    let waves: [[f64; 8]; 8] = std::array::from_fn(|k| std::array::from_fn(|x| wave(k, x)));
    let bands = in_parallel(height.div_ceil(8), |band| {
        let mut out = vec![0_u8; width * 8];
        for left in (0..width).step_by(8) {
            let at = |x: usize, y: usize| {
                f64::from(photo.pixels()[(band * 8 + y).min(height - 1) * width + (left + x).min(width - 1)]) - 128.0
            };
            let tones: [[f64; 8]; 8] = std::array::from_fn(|y| std::array::from_fn(|x| at(x, y)));
            let whole =
                |f: &dyn Fn(usize, usize) -> f64| -> [[f64; 8]; 8] { std::array::from_fn(|a| std::array::from_fn(|b| f(a, b))) };
            let across = whole(&|y, k| (0..8).map(|x| tones[y][x] * waves[k][x]).sum());
            let both = whole(&|m, k| {
                let v: f64 = (0..8).map(|y| across[y][k] * waves[m][y]).sum();
                let step = STEPS[m][k] * coarse;
                (v / step).round() * step
            });
            let back = whole(&|y, k| (0..8).map(|m| both[m][k] * waves[m][y]).sum());
            for (y, row) in back.iter().enumerate() {
                for x in (0..8).filter(|x| left + x < width) {
                    let v: f64 = (0..8).map(|k| row[k] * waves[k][x]).sum();
                    out[y * width + left + x] = (v + 128.0).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        out
    });
    let mut pixels = bands.concat();
    pixels.truncate(width * height);
    Grey::new(width, height, pixels)
}

/// How near what was read is to what was written.
#[derive(Debug, Default)]
pub(crate) struct Nearness {
    /// Letters written, and those found that will do.
    pub(crate) written: usize,
    pub(crate) found: usize,
    pub(crate) lost: Vec<char>,
    /// For every letter the farthest any of its true line is from the strokes read, and the other way round,
    /// millimetres; a little of both ends is left out.
    pub(crate) missed: Vec<(char, f64)>,
    pub(crate) added: Vec<(char, f64)>,
    /// Letters whose dots or number of strokes differ much.
    pub(crate) points: usize,
    pub(crate) length: f64,
    /// How far under the line a letter was written on the line is that was read, millimetres.
    pub(crate) lines: Vec<(char, f64)>,
}

/// How far some strokes are from others of the same shape: from the middle of the ones to that of the others.
fn apart(from: &[Stroke], to: &[Stroke]) -> (f64, f64) {
    let middle = |strokes: &[Stroke], of: fn(&Point) -> f64| {
        let all = || strokes.iter().flatten().map(of);
        (all().fold(f64::INFINITY, f64::min) + all().fold(f64::NEG_INFINITY, f64::max)) / 2.0
    };
    (middle(to, |p| p.x) - middle(from, |p| p.x), middle(to, |p| p.y) - middle(from, |p| p.y))
}

/// Compares the letters of a sheet with what was written.
pub(crate) fn compared(read: &crate::SheetRead, truth: &[Written]) -> Nearness {
    let form = read.paper == crate::Paper::Form;
    let places = if form { on_form(read.sheet) } else { in_squares(read.sheet) };
    let mut out = Nearness { written: truth.len(), ..Nearness::default() };
    for (ch, x, line) in places {
        let Some(truth) = truth.iter().find(|w| w.ch == ch) else { continue };
        let Some(letter) = read.letters.iter().find(|l| l.ch == ch && l.state.usable()) else {
            out.lost.push(ch);
            continue;
        };
        // on squared paper a letter is told from the place where it was found
        let (x, line) = if form { (x, line) } else { apart(&letter.strokes, &truth.strokes) };
        let place = |p: &Point| Point::new(p.x + x, p.y + line);
        let strokes: Vec<Stroke> = letter.strokes.iter().map(|s| s.iter().map(place).collect()).collect();
        out.lines.push((ch, line - truth.stands));
        out.found += 1;
        out.missed.push((ch, off(&truth.strokes, &strokes, 0.03)));
        out.added.push((ch, off(&strokes, &truth.strokes, 0.03)));
        out.points += strokes.iter().map(Vec::len).sum::<usize>();
        out.length += strokes.iter().flat_map(|s| s.windows(2)).map(|w| vecscribe_geometry::distance(w[0], w[1])).sum::<f64>();
    }
    out
}
