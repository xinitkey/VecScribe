//! Shading, worked out like a pen drawing: rows as close as the line of the pen is wide, few where it is light, all
//! of them and a layer across where it is black; thin dark lines and hard edges are drawn along.
//!
//! numpy keeps single floats single when a Python number comes in, so the tones are worked out in `f32` here, as
//! there.

use vecscribe_geometry::python::{cos_sin, modulo, round_to};
use vecscribe_imaging::{Grey, Mask, Tracing, wide_lines};
use vecscribe_parts::random::NumpyRandom;

use crate::grid::Grid;
use crate::lines::{grown, length};
use crate::tones::resized;
use crate::{Detail, Stroke, py_max, py_min, steady};

const ROW_PX: usize = 4;
const LEAST_RANGE: f64 = 0.2;
const TONE_POWER: f64 = 1.6;
const LIGHTEST: f64 = 0.04;
const BLACK: f64 = 0.96;
/// From which to which tone rows come in.
type Span = (f64, f64);
/// Angle in degrees; from which to which tone the even rows come in, then the odd ones.
const SHADE_LAYERS: [(f64, Span, Span); 2] = [(-52.0, (0.0, 0.5), (0.75, 1.0)), (14.0, (0.5, 0.75), (0.93, 0.99))];
/// The rows between come in last, so light tones are even.
const EVEN_ORDER: [f64; 4] = [0.0, 2.0, 1.0, 3.0];
/// Length of a pen stroke in a light tone, and of what closes a dark one, in rows.
const DASH_ROWS: f64 = 22.0;
const GAP_ROWS: usize = 10;
/// Rows the pen goes on over without a lift; the latter where it is black.
const LINK: f64 = 2.1;
const SOLID_LINK: f64 = 13.0;
const SOLID: f64 = 0.85;
/// Darker than both sides of it: a line of its own.
const HAIR: f64 = 0.35;
const FAINT_HAIR: f64 = 0.2;
/// Tones that meet in a hard edge.
const EDGE_DARK: f64 = 0.7;
const EDGE_LIGHT: f64 = 0.2;

impl Detail {
    /// From row to row of shading, the width of a pen's line, mm.
    fn pitch_mm(self) -> f64 {
        match self {
            Self::Coarse => 0.6,
            Self::Normal => 0.45,
            Self::Fine => 0.35,
            Self::Finest => 0.3,
        }
    }
}

fn larger32(a: f32, b: f32) -> f32 {
    if b > a { b } else { a }
}

fn smaller32(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

fn smaller64(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

fn both(a: bool, b: bool) -> bool {
    a && b
}

/// `_blurred` of singles: through 8 bits and a Gaussian of `px`, back as singles.
fn blurred32(a: &Grid<f32>, px: f64) -> Grid<f32> {
    let bytes = a.v.iter().map(|&v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
    let g = Grey::new(a.width, a.height, bytes).gaussian_blur(px as f32);
    a.with(g.pixels().iter().map(|&p| f32::from(p) / 255.0).collect())
}

/// `_blurred` of doubles.
fn blurred64(a: &Grid<f64>, px: f64) -> Grid<f32> {
    let bytes = a.v.iter().map(|&v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
    let g = Grey::new(a.width, a.height, bytes).gaussian_blur(px as f32);
    Grid { width: a.width, height: a.height, v: g.pixels().iter().map(|&p| f32::from(p) / 255.0).collect() }
}

/// `np.percentile` of singles, linear: the step between the two neighbours is a single, the rest doubles.
fn percentile32(sorted: &[f32], q: f64) -> f64 {
    let n = sorted.len();
    let index = (n - 1) as f64 * (q / 100.0);
    if index >= (n - 1) as f64 {
        return f64::from(sorted[n - 1]);
    }
    if index < 0.0 {
        return f64::from(sorted[0]);
    }
    let below = index.floor();
    let (a, b) = (sorted[below as usize], sorted[below as usize + 1]);
    let gamma = index - below;
    let diff = f64::from(b - a);
    if gamma >= 0.5 { f64::from(b) - diff * (1.0 - gamma) } else { f64::from(a) + diff * gamma }
}

/// `_worked_out`: 0 (black) to 1 (paper), stretched over the full range, details and edges made clearer.
fn worked_out(image: &Grey, darker: f64, w: f64, h: f64, pitch: f64) -> Grid<f32> {
    let per_mm = ROW_PX as f64 / pitch;
    let small = resized(image, w, h, per_mm);
    let mut v =
        Grid { width: small.width(), height: small.height(), v: small.pixels().iter().map(|&p| f32::from(p) / 255.0).collect() };
    let mut sorted = v.v.clone();
    sorted.sort_by(f32::total_cmp);
    let [low, dark, bright, high] = [0.5, 4.0, 88.0, 99.5].map(|q| percentile32(&sorted, q));
    let span = high - low;
    let known = py_min(1.0, span / LEAST_RANGE);
    let black = py_min(dark, low + 0.06 * span) * known;
    let mut white = py_max(bright, high - 0.06 * span); // a light background is paper, unless made darker
    white += (high - white) * py_max(darker, 0.0) / 50.0;
    let white = 1.0 - (1.0 - white) * known;
    let (black32, range32) = (black as f32, (white - black) as f32);
    for x in &mut v.v {
        *x = ((*x - black32) / range32).clamp(0.0, 1.0);
    }
    // less than darker: light parts keep their shading
    let lighter = (0.4 * (1.0 - py_max(darker, 0.0) / 50.0)) as f32;
    for (size, amount) in [(0.07 * py_min(w, h), 0.2_f64), (2.0, 0.45)] {
        let mean = blurred32(&v, size * per_mm);
        let amount = amount as f32;
        for (x, &m) in v.v.iter_mut().zip(&mean.v) {
            let more = amount / (m + 0.25) * (*x - m);
            *x = (*x + if more > 0.0 { lighter * more } else { more }).clamp(0.0, 1.0);
        }
    }
    let soft = blurred32(&v, 1.7);
    let sharper = v.with(v.v.iter().zip(&soft.v).map(|(&x, &s)| x + 0.9 * (x - s)).collect());
    blurred32(&sharper, 1.0)
}

/// `_tone`: from 0 (the first row) to 1 (all rows) and beyond.
fn tone(light: &Grid<f32>, darker: f64) -> Grid<f64> {
    let power = std::hint::black_box(2.0_f64).powf(-darker / 25.0);
    light.with_values(
        light
            .v
            .iter()
            .map(|&l| {
                let p = steady(f64::from(l).powf(TONE_POWER), 36);
                (steady((1.0 - p).powf(power), 36) - LIGHTEST) / (BLACK - LIGHTEST)
            })
            .collect(),
    )
}

/// `_traced`: strokes along the middle of the mask, longer than `least` pixels, in mm.
fn traced(mask: &Grid<bool>, w: f64, h: f64, least: f64) -> Vec<Stroke> {
    if !mask.v.contains(&true) {
        return Vec::new();
    }
    let (kx, ky) = (w / mask.width as f64, h / mask.height as f64);
    Mask::new(mask.width, mask.height, mask.v.clone())
        .centerlines(Tracing::smoothed(2.0, 0.4))
        .into_iter()
        .filter(|s| length(s) > least)
        .map(|s| s.into_iter().map(|(x, y)| ((x + 0.5) * kx, (y + 0.5) * ky)).collect())
        .collect()
}

/// `_drawn`: the pixels under these strokes, drawn `px` wide.
fn drawn<T>(strokes: &[Stroke], like: &Grid<T>, w: f64, h: f64, px: u32) -> Vec<bool> {
    let (width, height) = (like.width as f64, like.height as f64);
    let at: Vec<Stroke> =
        strokes.iter().map(|s| s.iter().map(|&(x, y)| (x * width / w - 0.5, y * height / h - 0.5)).collect()).collect();
    wide_lines(like.width, like.height, &at, px)
}

/// `_hairs`: thin dark lines, drawn along once, and the picture without them: rows would break them into crumbs.
fn hairs(light: &Grid<f32>, darker: f64, w: f64, h: f64) -> (Vec<Stroke>, Grid<f32>) {
    let without = |n: usize| light.extreme(n, larger32).extreme(n, smaller32);
    let darker = py_min(darker, 0.0); // the noise of a light background is not a line when made darker
    let under = tone(&without(2 * ROW_PX - 1), darker);
    let all = tone(light, darker);
    let extra: Vec<f64> = all.v.iter().zip(&under.v).map(|(&a, &u)| a - u).collect();
    let sure = extra.iter().zip(&under.v).map(|(&e, &u)| e > HAIR && u < 0.6).collect();
    let maybe: Vec<bool> = extra.iter().zip(&under.v).map(|(&e, &u)| e > FAINT_HAIR && u < 0.7).collect();
    let mask = light.with_values(grown(sure, &maybe, light.width, 2 * ROW_PX));
    let strokes = traced(&mask, w, h, (3 * ROW_PX) as f64);
    let under_pen = drawn(&strokes, light, w, h, (2 * ROW_PX) as u32);
    let wide = without(3 * ROW_PX + 1);
    let kept =
        light.with(under_pen.iter().zip(wide.v.iter().zip(&light.v)).map(|(&d, (&o, &l))| if d { o } else { l }).collect());
    (strokes, kept)
}

/// `_edges`: lines just inside the hard edges of dark areas, and the tones that end there.
fn edges(tone: Grid<f64>, w: f64, h: f64) -> (Vec<Stroke>, Grid<f64>) {
    let dark = tone.with_values(tone.v.iter().map(|&t| t > EDGE_DARK).collect()).extreme(ROW_PX + 1, both);
    let outside = tone.extreme(3 * ROW_PX + 1, smaller64);
    let inner = dark.extreme(3, both);
    let ring = dark.with((0..dark.v.len()).map(|i| dark.v[i] && !inner.v[i] && outside.v[i] < EDGE_LIGHT).collect());
    let strokes = traced(&ring, w, h, (5 * ROW_PX) as f64);
    let soft = drawn(&strokes, &tone, w, h, (3 * ROW_PX) as u32);
    let tone: Vec<f64> =
        (0..tone.v.len()).map(|i| if tone.v[i] < EDGE_DARK && soft[i] { outside.v[i] } else { tone.v[i] }).collect();
    let near = drawn(&strokes, &dark, w, h, (ROW_PX + 1) as u32);
    let out = (0..tone.len()).map(|i| if !dark.v[i] && near[i] { -1.0 } else { tone[i] }).collect();
    (strokes, dark.with_values(out))
}

/// `_between`: the tone at these parts of the width and height, linear between pixels.
fn between(a: &Grid<f64>, x: f64, y: f64) -> f64 {
    let px = (x * a.width as f64 - 0.5).clamp(0.0, a.width as f64 - 1.001);
    let py = (y * a.height as f64 - 0.5).clamp(0.0, a.height as f64 - 1.001);
    let (c, r) = (px as usize, py as usize);
    let (fx, fy) = (px - c as f64, py - r as f64);
    let at = |r: usize, c: usize| a.v[r * a.width + c];
    (at(r, c) * (1.0 - fx) + at(r, c + 1) * fx) * (1.0 - fy) + (at(r + 1, c) * (1.0 - fx) + at(r + 1, c + 1) * fx) * fy
}

/// `_thresholds`: the tone from which each point of each row is drawn.
///
/// A row is made of dashes of uneven length with thresholds of their own, so that a tone between two rows is drawn
/// too and strokes end here and there.
fn thresholds(k: &[i64], n: usize, even: (f64, f64), odd: (f64, f64), rng: &mut NumpyRandom) -> Vec<Vec<f64>> {
    let rows = k.len();
    let half: Vec<i64> = k.iter().map(|&k| k.div_euclid(2)).collect();
    let closing: Vec<bool> = k.iter().map(|&k| k.rem_euclid(2) == 1).collect();
    let first = rng.random_many(rows);
    let shift: Vec<f64> = (0..rows).map(|r| if closing[r] { half[r].rem_euclid(2) as f64 * 0.5 } else { first[r] }).collect();
    let m = n / (GAP_ROWS * ROW_PX) + 4;
    let jitter = rng.random_many(rows * m);
    let cuts: Vec<Vec<f64>> = (0..rows)
        .map(|r| {
            let length = if closing[r] { GAP_ROWS as f64 } else { DASH_ROWS };
            (0..m).map(|i| (i as f64 + shift[r] + (0.4 * jitter[r * m + i] - 0.2)) * length * ROW_PX as f64).collect()
        })
        .collect();
    let dash: Vec<Vec<usize>> = cuts.iter().map(|c| (0..n).map(|j| c.partition_point(|&v| v < j as f64)).collect()).collect();
    // multiples of these spread evenly: over the dashes of many rows (disturbed, or it is a pattern), of one row
    let stir = rng.random_many(rows * m);
    let last = rng.random_many(rows);
    (0..rows)
        .map(|r| {
            (0..n)
                .map(|j| {
                    let d = dash[r][j] as f64;
                    let part = if closing[r] {
                        modulo(half[r] as f64 * 0.7549 + d * 0.5698 + (0.24 * stir[r * m + dash[r][j]] - 0.12), 1.0)
                    } else {
                        modulo(last[r] + d * 0.618, 1.0)
                    };
                    if closing[r] {
                        odd.0 + (odd.1 - odd.0) * part
                    } else {
                        let light = even.0 + (even.1 - even.0) * (EVEN_ORDER[half[r].rem_euclid(4) as usize] + part) / 4.0;
                        if light < 0.05 { 0.05 } else { light }
                    }
                })
                .collect()
        })
        .collect()
}

/// Row, first and last sample of every stretch of ink.
fn ink_runs(ink: &[Vec<bool>]) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for (r, row) in ink.iter().enumerate() {
        let mut start = None;
        for (j, &v) in row.iter().enumerate() {
            match (v, start) {
                (true, None) => start = Some(j),
                (false, Some(a)) => {
                    out.push((r, a, j - 1));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(a) = start {
            out.push((r, a, row.len() - 1));
        }
    }
    out
}

/// `_stretches`: what is to be drawn; noise and short gaps that are not light do not count.
fn stretches(over: &[Vec<f64>]) -> Vec<(usize, usize, usize)> {
    let mut ink: Vec<Vec<bool>> = over
        .iter()
        .map(|row| {
            let mut sure = 0;
            row.iter()
                .enumerate()
                .map(|(j, &v)| {
                    if v.abs() > 0.02 {
                        sure = sure.max(j);
                    }
                    row[sure] > 0.0
                })
                .collect()
        })
        .collect();
    let runs = ink_runs(&ink);
    for p in runs.windows(2) {
        let ((r, _, b), (r2, a2, _)) = (p[0], p[1]);
        if r == r2 && (a2 as f64 - b as f64) <= 2.5 * ROW_PX as f64 {
            let gap = &over[r][b..a2];
            if gap.iter().copied().fold(f64::INFINITY, f64::min) > -0.12 {
                for v in &mut ink[r][b..a2] {
                    *v = true;
                }
            }
        }
    }
    // the pen is round
    for row in &mut ink {
        if row.len() > 2 {
            let was = row.clone();
            for j in 1..row.len() - 1 {
                row[j] = was[j] && was[j - 1] && was[j + 1];
            }
        }
    }
    ink_runs(&ink)
}

/// `_zigzags`: the pen goes on to a row below without a lift where the way there is short and dark.  Stretch `i`
/// has the ends 2`i` and 2`i` + 1; each end is joined to one other at most.
fn zigzags(runs: &[(usize, usize, usize)], t: &[Vec<f64>], x: &[Vec<f64>], y: &[Vec<f64>]) -> Vec<Stroke> {
    let n = runs.len();
    let r: Vec<i64> = runs.iter().flat_map(|&(row, _, _)| [row as i64, row as i64]).collect();
    let s: Vec<i64> = runs.iter().flat_map(|&(_, a, b)| [a as i64, b as i64]).collect();
    let wide = t.first().map_or(0, Vec::len) as i64 + 100;
    let key: Vec<i64> = (0..2 * n).map(|e| r[e] * wide + s[e]).collect();
    let mut order: Vec<usize> = (0..2 * n).collect();
    order.sort_by_key(|&e| key[e]); // stable
    let sorted: Vec<i64> = order.iter().map(|&e| key[e]).collect();
    let reach = (SOLID_LINK * ROW_PX as f64) as i64;
    let mut pairs: Vec<(f64, f64, usize, usize)> = Vec::new();
    for down in 1..=3_i64 {
        for i in 0..2 * n {
            let first = sorted.partition_point(|&k| k < key[i] + down * wide - reach);
            let end = sorted.partition_point(|&k| k <= key[i] + down * wide + reach);
            for &j in &order[first..end.max(first)] {
                let ds = (s[j] - s[i]) as f64 / ROW_PX as f64;
                let away = ((down * down) as f64 + ds * ds).sqrt();
                let mut dark = f64::INFINITY;
                for w in 0..33 {
                    let way = f64::from(w) / 32.0;
                    let row = r[i] + (way * down as f64).round_ties_even() as i64;
                    let col = s[i] + (way * (s[j] - s[i]) as f64).round_ties_even() as i64;
                    dark = dark.min(t[row as usize][col as usize]);
                }
                if (away <= LINK && dark > 0.4) || (away <= SOLID_LINK && dark > SOLID) {
                    pairs.push((r[j] as f64, away, i, j));
                }
            }
        }
    }
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut link = vec![-1_i64; 2 * n];
    let mut group: Vec<usize> = (0..n).collect();
    let root = |group: &mut Vec<usize>, mut i: usize| {
        while group[i] != i {
            let up = group[group[i]];
            group[i] = up;
            i = up;
        }
        i
    };
    for &(_, _, i, j) in &pairs {
        let (p, q) = (root(&mut group, i / 2), root(&mut group, j / 2));
        if link[i] < 0 && link[j] < 0 && p != q {
            group[p] = q;
            link[i] = j as i64;
            link[j] = i as i64;
        }
    }
    let points: Vec<(f64, f64)> =
        (0..2 * n).map(|e| (x[r[e] as usize][s[e] as usize], y[r[e] as usize][s[e] as usize])).collect();
    let mut out = Vec::new();
    let mut done = vec![false; n];
    for start in 0..2 * n {
        if link[start] >= 0 || done[start / 2] {
            continue;
        }
        let mut stroke = Vec::new();
        let mut end = start as i64;
        while end >= 0 {
            let e = end as usize;
            done[e / 2] = true;
            stroke.push(points[e]);
            stroke.push(points[e ^ 1]);
            end = link[e ^ 1];
        }
        out.push(stroke);
    }
    out
}

/// `_shade_rows`: the rows of one direction, each drawn where it is darker than its threshold.
#[expect(clippy::too_many_arguments, reason = "as _shade_rows of Python, which this follows step by step")]
fn shade_rows(
    tone: &Grid<f64>,
    w: f64,
    h: f64,
    pitch: f64,
    angle: f64,
    even: (f64, f64),
    odd: (f64, f64),
    rng: &mut NumpyRandom,
) -> Vec<Stroke> {
    let (cos, sin) = cos_sin(angle * (std::f64::consts::PI / 180.0));
    let (ux, uy) = (round_to(cos, 12), round_to(sin, 12)); // see steady
    let corners = [(0.0, 0.0), (0.0, h), (w, 0.0), (w, h)];
    let across: Vec<f64> = corners.iter().map(|&(x, y)| y * ux - x * uy).collect();
    let along: Vec<f64> = corners.iter().map(|&(x, y)| x * ux + y * uy).collect();
    let low = across.iter().copied().fold(across[0], py_min);
    let high = across.iter().copied().fold(across[0], py_max);
    let k: Vec<i64> = ((low / pitch).ceil() as i64..=(high / pitch) as i64).collect();
    let (from, to) = (along.iter().copied().fold(along[0], py_min), along.iter().copied().fold(along[0], py_max));
    let step = pitch / ROW_PX as f64;
    let count = ((to - from) / step).ceil().max(0.0) as usize;
    let s: Vec<f64> = (0..count).map(|i| from + step * i as f64).collect();
    let x: Vec<Vec<f64>> = k.iter().map(|&k| s.iter().map(|&s| s * ux - k as f64 * pitch * uy).collect()).collect();
    let y: Vec<Vec<f64>> = k.iter().map(|&k| s.iter().map(|&s| s * uy + k as f64 * pitch * ux).collect()).collect();
    let t: Vec<Vec<f64>> = (0..k.len()).map(|r| (0..count).map(|i| between(tone, x[r][i] / w, y[r][i] / h)).collect()).collect();
    let limits = thresholds(&k, count, even, odd, rng);
    let rim = 0.4 * pitch; // the pen is wide, its line stays within the picture
    let over: Vec<Vec<f64>> = (0..k.len())
        .map(|r| {
            (0..count)
                .map(|i| {
                    let (px, py) = (x[r][i], y[r][i]);
                    if px < rim || px > w - rim || py < rim || py > h - rim { -1.0 } else { t[r][i] - limits[r][i] }
                })
                .collect()
        })
        .collect();
    // short strokes in the light look like dirt
    let kept: Vec<(usize, usize, usize)> =
        stretches(&over).into_iter().filter(|&(row, a, b)| b - a > 6 * ROW_PX || t[row][(a + b) / 2] > 0.3).collect();
    zigzags(&kept, &t, &x, &y).into_iter().filter(|s| length(s) > 3.0 * pitch).collect()
}

/// Shading; `dark` from -50 (lighter) to 50 (darker).
pub fn shade(image: &Grey, detail: Detail, dark: f64, w: f64, h: f64) -> Vec<Stroke> {
    let pitch = detail.pitch_mm();
    let (mut strokes, light) = hairs(&worked_out(image, dark, w, h, pitch), dark, w, h);
    let (lines, mut tone) = edges(tone(&light, dark), w, h);
    strokes.extend(lines);
    for (n, (angle, even, odd)) in SHADE_LAYERS.into_iter().enumerate() {
        if n > 0 {
            // the layer across is for areas, not for details
            let soft = blurred64(&tone, ROW_PX as f64);
            for (t, &b) in tone.v.iter_mut().zip(&soft.v) {
                *t = smaller64(*t, f64::from(b));
            }
        }
        let mut rng = NumpyRandom::new(n as u64);
        strokes.extend(shade_rows(&tone, w, h, pitch, angle, even, odd, &mut rng));
    }
    strokes
}
