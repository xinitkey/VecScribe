//! The sheet in the photo: its four corner marks, which way up it is, and which sheet.

use vecscribe_imaging::{Filter, Grey};

use crate::blobs::{Blob, blobs};
use crate::code::{self, SQUARES};
use crate::light::{percentile, tone_at};
use crate::plane::Plane;
use crate::sheet::{CODE_PITCH, CODE_SQUARE, MARK, MARKS};
use crate::{Corner, HandwritingError, Sheet};

type Xy = (f64, f64);

/// Marks are looked for in a photo made smaller, so that its longer side has at most this many pixels.
const LOOKED_AT: usize = 2000;
/// A small photo is looked at again so many times as large, when that is no larger than this.
const NEARER: usize = 2;
const LARGEST: usize = 3400;
/// The largest thing taken for ink, a share of the longer side: the solid middle of a mark is far smaller.
const WIDEST: usize = 40;
/// Ink is so much darker than the paper around it; the first that shows all the marks is taken.
const LEVELS: [f32; 3] = [0.38, 0.25, 0.55];
/// No more marks than this are tried in all fours.
const MOST_MARKS: usize = 9;
/// Paper darker than this is taken as a photo in the dark.
const DARK: u8 = 45;
/// Nothing in a photo is sharp when from one pixel to the next no more than this share of its tones changes.
const SOFT: f64 = 0.09;

/// A sheet found in a photo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Found {
    pub(crate) sheet: Sheet,
    /// From the sheet to the photo.
    pub(crate) plane: Plane,
}

/// A square ring with a square in it.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mark {
    at: Xy,
    side: f64,
}

/// Finds the sheet, whichever way it is turned.
pub(crate) fn find_sheet(photo: &Grey) -> Result<Found, HandwritingError> {
    let smaller = photo.width().max(photo.height()).div_ceil(LOOKED_AT).max(1);
    let small = if smaller > 1 { photo.reduced(smaller, smaller) } else { photo.clone() };
    let why = match looked_for(&small, smaller as f64) {
        Err(why) if why != HandwritingError::TooDark => why,
        found => return found,
    };
    // the little marks of a small photo run into themselves unless they are looked at from nearer
    let (width, height) = (NEARER * small.width(), NEARER * small.height());
    if width.max(height) <= LARGEST {
        let nearer = small.resized(width, height, Filter::Bicubic);
        if let Ok(found) = looked_for(&nearer, smaller as f64 / NEARER as f64) {
            return Ok(found);
        }
    }
    Err(if soft_all_over(&small) { HandwritingError::Blurred } else { why })
}

/// The sheet in a picture whose pixels are so many of the photo wide; or the best that can be said if it is not seen whole.
fn looked_for(small: &Grey, scale: f64) -> Result<Found, HandwritingError> {
    let widest = small.width().max(small.height()) / WIDEST / 2 * 2 + 1;
    let soft = small.gaussian_blur(0.8);
    let paper = soft.max_filter(widest).min_filter(widest);
    if percentile(&paper, 0.9) < DARK {
        return Err(HandwritingError::TooDark);
    }
    let dark: Vec<f32> =
        soft.pixels().iter().zip(paper.pixels()).map(|(&v, &p)| 1.0 - f32::from(v) / f32::from(p).max(1.0)).collect();

    let width = small.width();
    let (mut seen, mut most): (Option<HandwritingError>, usize) = (None, 0);
    for level in LEVELS {
        let ink: Vec<bool> = dark.iter().map(|&d| d > level).collect();
        let marks = marks(&blobs(&ink, width));
        let fours = fours(&marks);
        for four in &fours {
            if let Some((sheet, corners)) = which_sheet(&dark, width, four) {
                // the middle of a pixel is not its corner
                let to = |v: f64| (v + 0.5) * scale - 0.5;
                let corners = corners.map(|(x, y)| if scale < 1.0 { (to(x), to(y)) } else { (x * scale, y * scale) });
                let plane = Plane::through(&MARKS, &corners).ok_or(HandwritingError::NoForm)?;
                return Ok(Found { sheet, plane });
            }
        }
        let (error, count) = match missing(&marks) {
            _ if !fours.is_empty() => (HandwritingError::UnknownSheet, 4),
            Some(corner) => (HandwritingError::MissingMark(corner), 3),
            None => continue,
        };
        if count > most {
            (seen, most) = (Some(error), count);
        }
    }
    Err(seen.unwrap_or(HandwritingError::NoForm))
}

/// Rings with a square in their middle, those most like a mark first.
fn marks(blobs: &[Blob]) -> Vec<Mark> {
    let size = |b: &Blob| (b.width() as f64, b.height() as f64);
    let alike = |b: &Blob| {
        let (w, h) = size(b);
        w.min(h) > 0.45 * w.max(h)
    };
    let filled = |b: &Blob| b.area as f64 / (b.width() * b.height()) as f64;
    let cores = blobs.iter().filter(|b| b.width().min(b.height()) >= 4 && alike(b) && filled(b) > 0.45);
    let rings: Vec<&Blob> =
        blobs.iter().filter(|b| b.width().min(b.height()) >= 12 && alike(b) && (0.2..0.75).contains(&filled(b))).collect();
    let mut found: Vec<(f64, Mark)> = Vec::new();
    for core in cores {
        let c = core.middle();
        for ring in &rings {
            let within = ring.left < core.left && ring.top < core.top && ring.right > core.right && ring.bottom > core.bottom;
            // 24 squares of a ring to 9 of its core
            let areas = ring.area as f64 / core.area as f64;
            if !within || !(1.4..5.0).contains(&areas) {
                continue;
            }
            let r = ring.middle();
            let (w, h) = size(ring);
            let off = (r.0 - c.0).hypot(r.1 - c.1) / w.max(h);
            let wide = w.max(h) / core.width().max(core.height()) as f64;
            if off < 0.12 && (1.6..3.4).contains(&wide) {
                let middle = ((r.0 + c.0) / 2.0, (r.1 + c.1) / 2.0);
                let side = 7.0 * (ring.area as f64 / 24.0).sqrt();
                found.push((off + 0.1 * (areas / (24.0 / 9.0)).ln().abs(), Mark { at: middle, side }));
            }
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.truncate(MOST_MARKS);
    found.into_iter().map(|(_, mark)| mark).collect()
}

fn length(a: Xy, b: Xy) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// Whether two marks could be neighbours on a sheet: they are 20 or 30 of their sides apart.
fn apart(a: &Mark, b: &Mark) -> bool {
    let side = (a.side + b.side) / 2.0;
    let near = (MARKS[1].0 - MARKS[0].0) / MARK;
    let far = (MARKS[3].1 - MARKS[0].1) / MARK;
    (0.55 * near..1.8 * far).contains(&(length(a.at, b.at) / side)) && a.side.max(b.side) < 2.2 * a.side.min(b.side)
}

/// All fours of marks that can be the corners of a sheet, clockwise.
fn fours(marks: &[Mark]) -> Vec<[Mark; 4]> {
    let n = marks.len();
    let mut out = Vec::new();
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                for d in c + 1..n {
                    let mut four = [marks[a], marks[b], marks[c], marks[d]];
                    let middle = four.iter().fold((0.0, 0.0), |m, p| (m.0 + p.at.0 / 4.0, m.1 + p.at.1 / 4.0));
                    let turn = |m: &Mark| (m.at.1 - middle.1).atan2(m.at.0 - middle.0);
                    four.sort_by(|p, q| turn(p).total_cmp(&turn(q)));
                    let next = |i: usize| (four[i], four[(i + 1) % 4], four[(i + 2) % 4]);
                    let bends_right = |(p, q, r): (Mark, Mark, Mark)| {
                        (q.at.0 - p.at.0) * (r.at.1 - q.at.1) - (q.at.1 - p.at.1) * (r.at.0 - q.at.0) > 0.0
                    };
                    if (0..4).all(|i| bends_right(next(i)) && apart(&four[i], &four[(i + 1) % 4])) {
                        out.push(four);
                    }
                }
            }
        }
    }
    out
}

/// Where the fourth corner is missing when three marks are the others.
fn missing(marks: &[Mark]) -> Option<Corner> {
    let n = marks.len();
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                let three = [marks[a], marks[b], marks[c]];
                // the corner between the other two is across from the longest side
                let across = |i: usize| length(three[(i + 1) % 3].at, three[(i + 2) % 3].at);
                let i = (0..3).max_by(|&i, &j| across(i).total_cmp(&across(j)))?;
                let (at, p, q) = (three[i], three[(i + 1) % 3], three[(i + 2) % 3]);
                let (u, v) = ((p.at.0 - at.at.0, p.at.1 - at.at.1), (q.at.0 - at.at.0, q.at.1 - at.at.1));
                let turn = (u.0 * v.0 + u.1 * v.1) / (u.0.hypot(u.1) * v.0.hypot(v.1));
                if turn.abs() > 0.45 || !apart(&at, &p) || !apart(&at, &q) {
                    continue;
                }
                // it lies as far beyond the middle of the long side as the corner does before it
                return Some(match (u.0 + v.0 > 0.0, u.1 + v.1 > 0.0) {
                    (false, false) => Corner::TopLeft,
                    (true, false) => Corner::TopRight,
                    (true, true) => Corner::BottomRight,
                    (false, true) => Corner::BottomLeft,
                });
            }
        }
    }
    None
}

/// The sheet these are the corners of, and its corners from the top left one: the row of squares is only at the top.
fn which_sheet(dark: &[f32], width: usize, four: &[Mark; 4]) -> Option<(Sheet, [Xy; 4])> {
    (0..4).find_map(|turned| {
        let corners: [Xy; 4] = std::array::from_fn(|i| four[(i + turned) % 4].at);
        let plane = Plane::through(&MARKS, &corners)?;
        Some((code::sheet_of(squares(dark, width, &plane)?)?, corners))
    })
}

/// Which squares of the row are filled; none when that is not clear.
fn squares(dark: &[f32], width: usize, plane: &Plane) -> Option<[bool; SQUARES]> {
    let mean = |x: f64, y: f64, w: f64, h: f64| {
        let n = 5;
        let places = (0..n * n)
            .map(|i| (x + w * (f64::from(i % n) + 0.5) / f64::from(n), y + h * (f64::from(i / n) + 0.5) / f64::from(n)));
        let mut sum = 0.0;
        for p in places {
            let (px, py) = plane.at(p);
            let inside = px >= 0.0 && py >= 0.0 && (px as usize) < width;
            sum += *dark.get(py as usize * width + px as usize).filter(|_| inside)?;
        }
        Some(sum / (n * n) as f32)
    };
    let inner = 0.2 * CODE_SQUARE;
    let mut levels = [0.0; SQUARES];
    for (i, level) in levels.iter_mut().enumerate() {
        let (x, y) = code::place(i);
        *level = mean(x + inner, y + inner, CODE_SQUARE - 2.0 * inner, CODE_SQUARE - 2.0 * inner)?;
        // there is paper between two squares
        let gap = mean(x + CODE_SQUARE + 0.4, y + inner, CODE_PITCH - CODE_SQUARE - 0.8, CODE_SQUARE - 2.0 * inner)?;
        if gap > 0.3 {
            return None;
        }
    }
    let ink = levels[0].min(levels[SQUARES - 1]);
    let clear = |&d: &f32| d < 0.35 * ink || d > 0.65 * ink;
    (ink > 0.2 && levels.iter().all(clear)).then(|| levels.map(|d| d > 0.5 * ink))
}

/// Whether there is something in a picture, but nothing sharp: from one pixel to the next only a little of all its tones
/// changes anywhere.
pub(crate) fn soft_all_over(picture: &Grey) -> bool {
    let tones = f64::from(percentile(picture, 0.99)) - f64::from(percentile(picture, 0.01));
    let mut steps = [0_usize; 256];
    for y in 0..picture.height() {
        for w in picture.row(y).windows(2) {
            steps[usize::from(w[0].abs_diff(w[1]))] += 1;
        }
    }
    tones > 40.0 && f64::from(tone_at(&steps, 0.9999)) < SOFT * tones
}
