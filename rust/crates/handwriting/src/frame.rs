//! The squared sheet in the photo: the frame drawn on it, which way up it is, which sheet, and how many squares the frame
//! has.

use vecscribe_imaging::Grey;

use crate::bend::{self, mean};
use crate::light::{darkness, percentile};
use crate::plane::{Bend, Plane, flattened};
use crate::read::LEAST_SCALE;
use crate::squared::{self, FRAME, SQUARE, Squares};
use crate::{HandwritingError, Sheet};

type Xy = (f64, f64);

/// The frame is looked for in a photo made smaller, so that its longer side has about this many pixels.
const LOOKED_AT: usize = 1400;
/// The largest thing taken for ink, a share of the longer side.
const WIDEST: usize = 40;
/// Paper darker than this is taken as a photo in the dark.
const DARK: u8 = 45;
/// Ink takes at least this much of the light, a share of it.
const FAINT: f32 = 0.12;
/// More points than this tell nothing new about the lines.
const POINTS: usize = 60_000;
/// Directions of lines that are told apart, in half a turn.
const TURNS: usize = 360;
/// Pixels across a line.
const WIDE: f64 = 2.0;
/// Lines looked at, and frames made of them.
const LINES: usize = 36;
const FRAMES: usize = 24;
/// How far the line of a side may be from a straight one, a share of the longer side.
const OFF: f64 = 0.007;
/// A frame at least this dark all along was drawn on purpose.
const DRAWN: f64 = 0.33;
/// Pixels to the millimetre while the squares are counted.
const ROUGH_PX: f64 = 5.0;

/// A squared sheet found in a photo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Framed {
    pub(crate) sheet: Sheet,
    /// How many squares the frame has.
    pub(crate) squares: Squares,
    /// From the straightened sheet to the photo.
    pub(crate) plane: Plane,
    /// How the sides of the frame are bent.
    pub(crate) bend: Bend,
}

/// A long straight line: the points whose place along its normal is `far`.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Line {
    turn: f64,
    far: f64,
}

/// How dark every place is, a share of the light on the paper around it.
struct Dark {
    values: Vec<f32>,
    /// The darkest of the places near by.
    near: Grey,
    width: usize,
    height: usize,
}

impl Dark {
    fn of(photo: &Grey) -> Result<Self, HandwritingError> {
        let widest = photo.width().max(photo.height()) / WIDEST / 2 * 2 + 1;
        let soft = photo.gaussian_blur(0.7);
        let paper = soft.max_filter(widest).min_filter(widest);
        if percentile(&paper, 0.9) < DARK {
            return Err(HandwritingError::TooDark);
        }
        let share = |(&v, &p): (&u8, &u8)| (1.0 - f32::from(v) / f32::from(p).max(1.0)).max(0.0);
        let values: Vec<f32> = soft.pixels().iter().zip(paper.pixels()).map(share).collect();
        let (width, height) = (photo.width(), photo.height());
        let off = (OFF * width.max(height) as f64) as usize;
        let near = Grey::new(width, height, values.iter().map(|v| (v * 255.0) as u8).collect()).max_filter(2 * off + 1);
        Ok(Self { values, near, width, height })
    }

    fn at(&self, (x, y): Xy) -> f64 {
        let inside = x >= 0.0 && y >= 0.0 && x < self.width as f64 && y < self.height as f64;
        if inside { f64::from(self.values[y as usize * self.width + x as usize]) } else { 0.0 }
    }

    fn near(&self, (x, y): Xy) -> f64 {
        let inside = x >= 0.0 && y >= 0.0 && x < self.width as f64 && y < self.height as f64;
        if inside { f64::from(self.near.at(x as usize, y as usize)) / 255.0 } else { 0.0 }
    }

    /// The longest and darkest straight lines.
    fn lines(&self) -> Vec<Line> {
        let mut points: Vec<(f32, f32, f32)> = Vec::new();
        for (i, &v) in self.values.iter().enumerate().filter(|(_, v)| **v > FAINT) {
            points.push(((i % self.width) as f32, (i / self.width) as f32, v * v));
        }
        // of too many every so many are enough
        let every = points.len().div_ceil(POINTS).max(1);
        let middle = (self.width as f64).hypot(self.height as f64) / WIDE;
        let across = 2 * middle as usize + 3;
        let turns: Vec<(f64, f64)> =
            (0..TURNS).map(|t| (t as f64 / TURNS as f64 * std::f64::consts::PI).sin_cos()).map(|(s, c)| (c, s)).collect();
        let mut votes: Vec<f32> = vecscribe_geometry::in_parallel(TURNS, |t| {
            let (c, s) = ((turns[t].0 / WIDE) as f32, (turns[t].1 / WIDE) as f32);
            let mut row = vec![0.0_f32; across];
            for &(x, y, weight) in points.iter().step_by(every) {
                row[(x * c + y * s + middle as f32 + 0.5) as usize] += weight;
            }
            // a line that is not quite straight is spread over a few of them
            (0..across).map(|i| row[i.saturating_sub(1)..(i + 2).min(across)].iter().sum()).collect::<Vec<f32>>()
        })
        .concat();
        let mut out = Vec::new();
        while out.len() < LINES {
            let Some((best, most)) = votes.iter().copied().enumerate().max_by(|a, b| a.1.total_cmp(&b.1)) else { break };
            if most <= 0.0 {
                break;
            }
            let (t, i) = (best / across, best % across);
            out.push(Line { turn: t as f64 / TURNS as f64 * std::f64::consts::PI, far: (i as f64 - middle) * WIDE });
            // the same line again, a little turned or aside; half a turn further it is seen from the other side
            for dt in -6_i32..=6 {
                let turned = t as i32 + dt;
                let (row, i) = match turned {
                    ..0 => (turned + TURNS as i32, 2.0 * middle - i as f64),
                    _ if turned >= TURNS as i32 => (turned - TURNS as i32, 2.0 * middle - i as f64),
                    _ => (turned, i as f64),
                };
                let (from, to) = ((i - 6.0).max(0.0) as usize, ((i + 7.0).max(0.0) as usize).min(across));
                votes[row as usize * across + from.min(to)..row as usize * across + to].fill(0.0);
            }
        }
        out
    }

    /// How dark a side of a frame is where it is palest, and how far the line goes on beyond its ends, a share of 1.
    fn side(&self, a: Xy, b: Xy) -> (f64, f64) {
        let place = |t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        let mut seen: Vec<f64> = (0..48).map(|i| self.near(place(0.02 + 0.96 * f64::from(i) / 47.0))).collect();
        let ends = seen[0].min(seen[47]);
        seen.sort_by(f64::total_cmp);
        let palest = seen[4].min(ends);
        let beyond = (0..8).map(|i| 0.045 + 0.01 * f64::from(i)).flat_map(|t| [-t, 1.0 + t]);
        let on = beyond.filter(|&t| self.near(place(t)) > 0.6 * palest).count();
        (palest, on as f64 / 16.0)
    }

    /// Fours of lines that could be a frame, corners clockwise, the likeliest first, and how dark its sides are.
    fn frames(&self) -> Vec<([Xy; 4], f64)> {
        let lines = self.lines();
        let short = self.width.min(self.height) as f64;
        let middle = (self.width as f64 / 2.0, self.height as f64 / 2.0);
        let apart = |a: f64, b: f64| {
            let d = (a - b).abs();
            d.min(std::f64::consts::PI - d)
        };
        let from_middle = |l: &Line| {
            let far = middle.0 * l.turn.cos() + middle.1 * l.turn.sin() - l.far;
            // one direction for both of a pair
            (far * l.turn.cos(), far * l.turn.sin())
        };
        let mut pairs = Vec::new();
        for (i, a) in lines.iter().enumerate() {
            for b in &lines[i + 1..] {
                let (p, q) = (from_middle(a), from_middle(b));
                if apart(a.turn, b.turn) < 0.5 && (p.0 - q.0).hypot(p.1 - q.1) > 0.2 * short {
                    pairs.push((*a, *b));
                }
            }
        }
        let mut found: Vec<([Xy; 4], f64, f64)> = Vec::new();
        for (i, &(a, b)) in pairs.iter().enumerate() {
            for &(c, d) in &pairs[i + 1..] {
                if apart(a.turn, c.turn) < 1.0 || apart(b.turn, d.turn) < 1.0 {
                    continue;
                }
                let four = [crossing(a, c), crossing(a, d), crossing(b, d), crossing(b, c)];
                let [Some(p), Some(q), Some(r), Some(s)] = four else { continue };
                if let Some((corners, dark, score)) = self.frame([p, q, r, s]) {
                    found.push((corners, dark, score));
                }
            }
        }
        found.sort_by(|a, b| b.2.total_cmp(&a.2));
        found.truncate(FRAMES);
        found.into_iter().map(|(corners, dark, _)| (corners, dark)).collect()
    }

    /// The four as corners of a frame, how dark it is and how likely it is one, if they can be.
    fn frame(&self, mut four: [Xy; 4]) -> Option<([Xy; 4], f64, f64)> {
        let (width, height) = (self.width as f64, self.height as f64);
        let slack = 0.01 * width.max(height);
        let inside = |p: &Xy| (-slack..width + slack).contains(&p.0) && (-slack..height + slack).contains(&p.1);
        if !four.iter().all(inside) {
            return None;
        }
        let area: f64 = (0..4).map(|i| four[i].0 * four[(i + 1) % 4].1 - four[(i + 1) % 4].0 * four[i].1).sum::<f64>() / 2.0;
        if area < 0.0 {
            four.reverse();
        }
        let long = |i: usize| length(four[i], four[(i + 1) % 4]);
        let sides = [long(0), long(1), long(2), long(3)];
        let ratio = (sides[0] + sides[2]) / (sides[1] + sides[3]);
        let alike = |a: f64, b: f64| a.max(b) < 1.6 * a.min(b);
        let short = width.min(height);
        if sides.iter().any(|&s| s < 0.2 * short)
            || !(0.55..1.1).contains(&ratio.min(1.0 / ratio))
            || !alike(sides[0], sides[2])
            || !alike(sides[1], sides[3])
        {
            return None;
        }
        let (mut dark, mut beyond) = (f64::INFINITY, 0.0);
        for i in 0..4 {
            let (palest, on) = self.side(four[i], four[(i + 1) % 4]);
            if palest < f64::from(FAINT) {
                return None;
            }
            (dark, beyond) = (dark.min(palest), beyond + on / 4.0);
        }
        Some((four, dark, dark * (1.0 - 0.6 * beyond)))
    }

    /// The corners, now where the lines near them truly meet.
    fn exact(&self, corners: &[Xy; 4]) -> [Xy; 4] {
        const ALONG: usize = 40;
        let reach = (OFF * self.width.max(self.height) as f64 + 1.0) as i32;
        let sides: Vec<Vec<Xy>> = (0..4)
            .map(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                let long = length(a, b);
                let normal = ((a.1 - b.1) / long, (b.0 - a.0) / long);
                let seen = (0..ALONG).filter_map(|n| {
                    let t = 0.03 + 0.94 * n as f64 / (ALONG - 1) as f64;
                    let p = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                    let place = |by: f64| (p.0 + normal.0 * by, p.1 + normal.1 * by);
                    let seen: Vec<(f64, f64)> =
                        (-2 * reach..=2 * reach).map(|i| f64::from(i) / 2.0).map(|by| (by, self.at(place(by)))).collect();
                    let most = seen.iter().map(|s| s.1).fold(0.0, f64::max);
                    let peak = seen.iter().max_by(|a, b| a.1.total_cmp(&b.1))?.0;
                    let ink = seen.iter().filter(|s| s.1 > 0.5 * most && (s.0 - peak).abs() < 3.0);
                    let (sum, weight) = ink.fold((0.0, 0.0), |(s, w), &(by, v)| (s + by * v, w + v));
                    (most > f64::from(FAINT)).then(|| place(sum / weight))
                });
                seen.collect()
            })
            .collect();
        std::array::from_fn(|i| {
            let (before, after) = (&sides[(i + 3) % 4], &sides[i]);
            let near = ALONG * 3 / 8;
            let end = fitted(&before[before.len().saturating_sub(near)..]);
            let start = fitted(&after[..near.min(after.len())]);
            let far = 3.0 * f64::from(reach);
            let meet = end.zip(start).and_then(|(a, b)| crossing(a, b));
            meet.filter(|p| (p.0 - corners[i].0).hypot(p.1 - corners[i].1) < far).unwrap_or(corners[i])
        })
    }

    /// The sheet in this frame and its corners from the top left one: only there squares are filled, one to three of them
    /// side by side.
    fn which_sheet(&self, corners: &[Xy; 4], ink: f64) -> Option<(Sheet, [Xy; 4])> {
        (0..4).find_map(|turned| {
            let corners: [Xy; 4] = std::array::from_fn(|i| corners[(i + turned) % 4]);
            let (across, down) = (FRAME.0 as f64, FRAME.1 as f64);
            let plane = Plane::through(&[(0.0, 0.0), (across, 0.0), (across, down), (0.0, down)], &corners)?;
            let square = |x: usize, y: usize| {
                const N: usize = 6;
                let inner = |i: usize| 0.22 + 0.56 * (i as f64 + 0.5) / N as f64;
                let places = (0..N * N).map(|i| (x as f64 + inner(i % N), y as f64 + inner(i / N)));
                places.map(|p| self.at(plane.at(p))).sum::<f64>() / (N * N) as f64
            };
            let row: Vec<f64> = (0..5).map(|x| square(x, 0)).collect();
            let first = row[0];
            let paper = square(0, 1).max(square(1, 1)).max(row[3]).max(row[4]);
            if first < 0.2 * ink || first < 2.2 * paper {
                return None;
            }
            let filled = row.iter().take_while(|&&v| v > 0.5 * first).count();
            let clear = row[filled..].iter().all(|&v| v < 0.4 * first);
            let sheet = Sheet::ALL.into_iter().find(|s| usize::from(s.number()) == filled)?;
            clear.then_some((sheet, corners))
        })
    }
}

fn length(a: Xy, b: Xy) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// The line nearest to these places, those far off left out.
fn fitted(points: &[Xy]) -> Option<Line> {
    let line = |points: &[Xy]| {
        let n = points.len() as f64;
        let (x, y) = points.iter().fold((0.0, 0.0), |s, p| (s.0 + p.0 / n, s.1 + p.1 / n));
        let (xx, xy, yy) = points.iter().fold((0.0, 0.0, 0.0), |s, p| {
            let (dx, dy) = (p.0 - x, p.1 - y);
            (s.0 + dx * dx, s.1 + dx * dy, s.2 + dy * dy)
        });
        let turn = (2.0 * xy).atan2(xx - yy) / 2.0 + std::f64::consts::FRAC_PI_2;
        Line { turn, far: x * turn.cos() + y * turn.sin() }
    };
    if points.len() < 4 {
        return None;
    }
    let first = line(points);
    let off = |p: &Xy| (p.0 * first.turn.cos() + p.1 * first.turn.sin() - first.far).abs();
    let mut all: Vec<f64> = points.iter().map(off).collect();
    all.sort_by(f64::total_cmp);
    let most = 2.0 * all[all.len() / 2] + 0.3;
    let kept: Vec<Xy> = points.iter().copied().filter(|p| off(p) <= most).collect();
    Some(line(&kept))
}

/// Where two lines meet.
fn crossing(a: Line, b: Line) -> Option<Xy> {
    let ((sa, ca), (sb, cb)) = (a.turn.sin_cos(), b.turn.sin_cos());
    let d = ca * sb - cb * sa;
    (d.abs() > 1e-6).then(|| ((a.far * sb - b.far * sa) / d, (ca * b.far - cb * a.far) / d))
}

/// Finds the frame, whichever way the sheet is turned, and counts its squares.
pub(crate) fn find_frame(photo: &Grey) -> Result<Framed, HandwritingError> {
    let smaller = (photo.width().max(photo.height()) as f64 / LOOKED_AT as f64).round().max(1.0) as usize;
    let small = if smaller > 1 { photo.reduced(smaller, smaller) } else { photo.clone() };
    if small.width().min(small.height()) < 100 {
        return Err(HandwritingError::NoFrame);
    }
    let dark = Dark::of(&small)?;
    let frames = dark.frames();
    let found = frames.iter().find_map(|(corners, ink)| dark.which_sheet(&dark.exact(corners), *ink));
    let Some((sheet, corners)) = found else {
        let drawn = frames.first().filter(|(_, ink)| *ink > DRAWN);
        let long = |corners: &[Xy; 4]| (0..4).map(|i| length(corners[i], corners[(i + 1) % 4])).fold(0.0, f64::max);
        let scale = drawn.map(|(corners, _)| long(corners) * smaller as f64 / (FRAME.1 as f64 * SQUARE));
        return Err(if crate::find::soft_all_over(&small) {
            HandwritingError::Blurred
        } else if scale.is_some_and(|scale| scale < LEAST_SCALE) {
            HandwritingError::TooSmall
        } else if drawn.is_some() {
            HandwritingError::NoFilledSquare
        } else {
            HandwritingError::NoFrame
        });
    };
    let corners = corners.map(|(x, y)| (x * smaller as f64, y * smaller as f64));
    let seen = |squares: Squares| -> Result<(Plane, Bend, Grey), HandwritingError> {
        let plane = Plane::through(&squared::corners(squares), &corners).ok_or(HandwritingError::NoFrame)?;
        let rough = darkness(&flattened(photo, &plane, &Bend::none(squared::page(squares)), ROUGH_PX), ROUGH_PX);
        let bend = bend::along_frame(&rough, ROUGH_PX, squares);
        Ok((plane, bend, rough))
    };
    let (plane, bend, rough) = seen(FRAME)?;
    let squares = counted(&rough, &bend);
    let needed = squared::needed(sheet);
    if squares.0 < needed.0 || squares.1 < needed.1 {
        return Err(HandwritingError::SmallFrame { found: squares, needed: FRAME });
    }
    if squares == FRAME {
        return Ok(Framed { sheet, squares, plane, bend });
    }
    let (plane, bend, _) = seen(squares)?;
    Ok(Framed { sheet, squares, plane, bend })
}

/// How many squares there are within the frame, seen on a sheet straightened as if it had the usual number; that number
/// when the paper has no lines to be seen.
fn counted(dark: &Grey, bend: &Bend) -> Squares {
    /// Lines are looked at in strips so wide, millimetres: over a longer way they bend.
    const STRIP: f64 = 9.0;
    let (width, height) = (FRAME.0 as f64 * SQUARE, FRAME.1 as f64 * SQUARE);
    let origin = squared::at(0, 0);
    let count = |usual: usize, long: f64, wide: f64, place: &dyn Fn(f64, f64) -> Xy| {
        let step = 0.25;
        let strips = (wide / STRIP) as usize;
        let steps = (long / step) as usize;
        let rows: Vec<Vec<f64>> = (0..strips)
            .map(|strip| {
                let from = (strip as f64 + 0.5) / strips as f64 * wide;
                let seen = (0..steps).map(|i| {
                    let along = (i as f64 + 0.5) * step;
                    let at = |across: f64| {
                        let p = place(along, across);
                        let off = bend.at(p);
                        (p.0 + off.0, p.1 + off.1)
                    };
                    // ink is far darker than the lines of paper, and must not count for more
                    mean(dark, ROUGH_PX, at(from - STRIP / 2.0 + 0.5), at(from + STRIP / 2.0 - 0.5)).min(40.0)
                });
                seen.collect()
            })
            .collect();
        // how much of it comes again so many times within the frame
        let power = |n: usize| -> f64 {
            let turn = std::f64::consts::TAU * n as f64 / steps as f64;
            let one = |row: &Vec<f64>| {
                let mean = row.iter().sum::<f64>() / row.len() as f64;
                let sum = row.iter().enumerate().fold((0.0, 0.0), |s, (i, v)| {
                    let (sin, cos) = (turn * (i as f64 + 0.5)).sin_cos();
                    (s.0 + (v - mean) * cos, s.1 + (v - mean) * sin)
                });
                sum.0.hypot(sum.1)
            };
            rows.iter().map(one).sum()
        };
        let all: Vec<(usize, f64)> = (usual - 7..=usual + 7).map(|n| (n, power(n))).collect();
        let mut levels: Vec<f64> = all.iter().map(|p| p.1).collect();
        levels.sort_by(f64::total_cmp);
        let best = all.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((usual, 0.0));
        if best.1 > 2.5 * levels[levels.len() / 2] { best.0 } else { usual }
    };
    let across = count(FRAME.0, width, height, &|along, across| (origin.0 + along, origin.1 + across));
    let down = count(FRAME.1, height, width, &|along, across| (origin.0 + across, origin.1 + along));
    (across, down)
}
