//! Photos the way they are drawn with a pen (`document/portrait.py`): clear lines for the features, strokes for the
//! tones.
//!
//! The lines come first: what is darker than both its sides, made smooth along the way the picture flows.  Then
//! strokes are laid where ink is still missing, nearly parallel and bent a little by the form, and every stroke takes
//! off the paper the darkness it gives.  The dark gets a second layer across the first.

use std::collections::HashMap;

use vecscribe_geometry::python::{cos_sin, hypot, round_to};
use vecscribe_geometry::{Point, distance};
use vecscribe_imaging::{Filter, Grey, Mask, Tracing, numpy_sum};

use crate::grid::Grid;
use crate::lines::length;
use crate::{Detail, Stroke, py_max, py_min, steady};

pub(crate) type Plane = Grid<f64>;

const PX_PER_PEN: f64 = 3.15;
const MOST_PX: f64 = 2_000_000.0;
/// Degrees, of the strokes and of the layer over them.
pub(crate) const ANGLE: f64 = -52.0;
pub(crate) const ACROSS: f64 = 68.0;
/// Towards that angle, against the flow of the picture.
const PULL: f64 = 1.0;
/// Darker than this the second layer joins in.
const CROSS: f64 = 0.45;
const PAPER: f64 = 0.03;
const GAMMA: f64 = 1.6;
const TOP: f64 = 0.97;
/// Lighter than this stays paper.
const NO_INK: f64 = 0.035;
/// mm.
const STEP: f64 = 0.35;
const LONGEST: f64 = 45.0;
/// mm from one stroke to the next without a lift, where it is at least so dark.
const LINK: f64 = 0.95;
const LINK_DARK: f64 = 0.30;

pub(crate) fn radians(degrees: f64) -> f64 {
    degrees * (std::f64::consts::PI / 180.0)
}

impl Detail {
    /// The width of the pen's line, mm.
    fn pen_mm(self) -> f64 {
        match self {
            Self::Coarse => 0.6,
            Self::Normal => 0.45,
            Self::Fine | Self::Finest => 0.35,
        }
    }
}

pub(crate) fn map(a: &Plane, f: impl Fn(f64) -> f64) -> Plane {
    a.with(a.v.iter().map(|&x| f(x)).collect())
}

pub(crate) fn zip(a: &Plane, b: &Plane, f: impl Fn(f64, f64) -> f64) -> Plane {
    a.with(a.v.iter().zip(&b.v).map(|(&x, &y)| f(x, y)).collect())
}

// -- tones ------------------------------------------------------------------------------------ //
fn resolution(pen: f64, w: f64, h: f64) -> f64 {
    py_min(PX_PER_PEN / pen, (MOST_PX / py_max(w * h, 1.0)).sqrt())
}

pub(crate) fn loaded(image: &Grey, w: f64, h: f64, px: f64) -> Plane {
    let width = ((w * px).round_ties_even() as usize).max(16);
    let height = ((h * px).round_ties_even() as usize).max(16);
    let g = image.resized(width, height, Filter::Lanczos);
    stretched(Grid { width, height, v: g.pixels().iter().map(|&p| f64::from(p) / 255.0).collect() })
}

/// `np.percentile` of doubles, linear.
fn percentile(sorted: &[f64], q: f64) -> f64 {
    let n = sorted.len();
    let index = (n - 1) as f64 * (q / 100.0);
    if index >= (n - 1) as f64 {
        return sorted[n - 1];
    }
    if index < 0.0 {
        return sorted[0];
    }
    let below = index.floor();
    let (a, b) = (sorted[below as usize], sorted[below as usize + 1]);
    let gamma = index - below;
    let diff = b - a;
    if gamma >= 0.5 { b - diff * (1.0 - gamma) } else { a + diff * gamma }
}

/// Over the full range; a picture of a single tone stays what it is.
fn stretched(v: Plane) -> Plane {
    let mut sorted = v.v.clone();
    sorted.sort_by(f64::total_cmp);
    let (low, high) = (percentile(&sorted, 0.3), percentile(&sorted, 99.7));
    if high - low > 0.04 { map(&v, |x| ((x - low) / py_max(high - low, 0.1)).clamp(0.0, 1.0)) } else { v }
}

/// `_blur`: a Gaussian of three boxes; the edges go on as they are.
///
/// Each box is a running sum: a column's sums are added from its top, a row's from its left, in the order numpy adds
/// them, so the result is the same to the last bit. Columns are summed all at once, row by row, so that memory is read
/// in its order.
pub(crate) fn blur(a: &Plane, sigma: f64) -> Plane {
    let n = (((4.0 * sigma * sigma + 1.0).sqrt().round_ties_even() as usize) | 1).max(3);
    if sigma < 0.3 {
        return a.with(a.v.clone());
    }
    let (width, height) = (a.width, a.height);
    let mut v = a.v.clone();
    let mut out = vec![0.0; v.len()];
    for _ in 0..3 {
        box_columns(&v, &mut out, width, height, n);
        box_rows(&out, &mut v, width, height, n);
    }
    a.with(v)
}

/// How many threads share a picture of `pixels`: one for a small one.
fn helpers(pixels: usize) -> usize {
    if pixels < 1 << 16 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).min(8) }
}

/// The values of `f` for every number below `n`, worked out by several threads.
pub(crate) fn shared<T: Send + Copy + Default>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let mut out = vec![T::default(); n];
    let share = n.div_ceil(helpers(n)).max(1);
    std::thread::scope(|scope| {
        for (k, part) in out.chunks_mut(share).enumerate() {
            let f = &f;
            scope.spawn(move || part.iter_mut().enumerate().for_each(|(i, t)| *t = f(k * share + i)));
        }
    });
    out
}

/// A box of `n` down each column: the first row counts r + 1 times more, the last r times. The columns are cut into
/// strips, one for each thread, each writing its part of every row.
fn box_columns(v: &[f64], out: &mut [f64], width: usize, height: usize, n: usize) {
    let threads = helpers(v.len()).min(width);
    let strip = width.div_ceil(threads);
    let mut parts: Vec<Vec<&mut [f64]>> = (0..width.div_ceil(strip)).map(|_| Vec::with_capacity(height)).collect();
    for row in out.chunks_exact_mut(width) {
        let mut rest = row;
        for part in &mut parts {
            let take = strip.min(rest.len());
            let (piece, after) = std::mem::take(&mut rest).split_at_mut(take);
            part.push(piece);
            rest = after;
        }
    }
    std::thread::scope(|scope| {
        for (part, x0) in parts.into_iter().zip((0..width).step_by(strip)) {
            scope.spawn(move || box_strip(v, width, n, x0, part));
        }
    });
}

/// `box_columns` for the columns from `x0`, as wide as the parts of the rows it writes.
fn box_strip(v: &[f64], width: usize, n: usize, x0: usize, mut out: Vec<&mut [f64]>) {
    let (r, height) = (n / 2, out.len());
    let w = out.first().map_or(0, |row| row.len());
    // the running sums of the last n + 1 rows, a ring
    let mut ring = vec![0.0; (n + 1) * w];
    let mut acc = vec![0.0; w];
    for k in 0..height + n {
        let row = &v[k.saturating_sub(r + 1).min(height - 1) * width + x0..][..w];
        let slot = (k % (n + 1)) * w;
        for ((a, &p), t) in acc.iter_mut().zip(row).zip(&mut ring[slot..slot + w]) {
            *a += p;
            *t = *a;
        }
        if k >= n {
            let y = k - n;
            let old = (y % (n + 1)) * w;
            let (now, then) = (&ring[slot..slot + w], &ring[old..old + w]);
            for ((o, &a), &b) in out[y].iter_mut().zip(now).zip(then) {
                *o = (a - b) / n as f64;
            }
        }
    }
}

/// A box of `n` along each row, the edges going on as in `box_columns`; rows are shared among threads.
fn box_rows(v: &[f64], out: &mut [f64], width: usize, height: usize, n: usize) {
    let r = n / 2;
    let rows = height.div_ceil(helpers(v.len()).min(height));
    std::thread::scope(|scope| {
        for (part, lines) in out.chunks_mut(rows * width).zip(v.chunks(rows * width)) {
            scope.spawn(move || {
                let mut total = vec![0.0; width + n];
                for (o, line) in part.chunks_exact_mut(width).zip(lines.chunks_exact(width)) {
                    let mut acc = 0.0;
                    for (k, t) in total.iter_mut().enumerate() {
                        acc += line[k.saturating_sub(r + 1).min(width - 1)];
                        *t = acc;
                    }
                    for (x, o) in o.iter_mut().enumerate() {
                        *o = (total[x + n] - total[x]) / n as f64;
                    }
                }
            });
        }
    });
}

/// Smooth but for the edges.
pub(crate) fn guided(a: &Plane, radius: f64, eps: f64) -> Plane {
    let mean = blur(a, radius);
    let var = zip(&blur(&map(a, |x| x * x), radius), &mean, |s, m| s - m * m);
    let k = map(&var, |v| v / (v + eps));
    let first = zip(&blur(&k, radius), a, |k, a| k * a);
    zip(&first, &blur(&zip(&mean, &k, |m, k| m * (1.0 - k)), radius), |p, q| p + q)
}

/// `np.linspace(0, stop, num).astype(int)`.
fn cuts(stop: usize, num: usize) -> Vec<usize> {
    let step = stop as f64 / (num - 1) as f64;
    (0..num).map(|i| if i == num - 1 { stop } else { (i as f64 * step) as usize }).collect()
}

/// The contrast of every part of the picture, limited, blended from tile to tile.
pub(crate) fn equalised(v: &Plane, limit: f64, (ty, tx): (usize, usize)) -> Plane {
    const BINS: usize = 256;
    let (height, width) = (v.height, v.width);
    let index: Vec<usize> = v.v.iter().map(|&x| ((x * (BINS - 1) as f64) as i64).clamp(0, BINS as i64 - 1) as usize).collect();
    let (ys, xs) = (cuts(height, ty + 1), cuts(width, tx + 1));
    let cap = limit / BINS as f64;
    let mut maps = vec![vec![0.0; BINS]; ty * tx];
    for i in 0..ty {
        for j in 0..tx {
            let mut count = [0_u64; BINS];
            for y in ys[i]..ys[i + 1] {
                for x in xs[j]..xs[j + 1] {
                    count[index[y * width + x]] += 1;
                }
            }
            let size = ((ys[i + 1] - ys[i]) * (xs[j + 1] - xs[j])).max(1) as f64;
            let hist: Vec<f64> = count.iter().map(|&c| c as f64 / size).collect();
            let over = numpy_sum(&hist.iter().map(|&h| if h - cap >= 0.0 { h - cap } else { 0.0 }).collect::<Vec<_>>());
            let mut acc = 0.0;
            for (b, &h) in hist.iter().enumerate() {
                acc += (if h <= cap { h } else { cap }) + over / BINS as f64;
                maps[i * tx + j][b] = acc;
            }
        }
    }
    let place = |k: usize, n: usize, tiles: usize| {
        let c = (k as f64 + 0.5) / n as f64 * tiles as f64 - 0.5;
        let first = (c.floor() as i64).clamp(0, tiles as i64 - 1) as usize;
        (first, (first + 1).min(tiles - 1), (c - first as f64).clamp(0.0, 1.0))
    };
    let mut out = vec![0.0; v.v.len()];
    for y in 0..height {
        let (y0, y1, fy) = place(y, height, ty);
        for x in 0..width {
            let (x0, x1, fx) = place(x, width, tx);
            let b = index[y * width + x];
            let at = |r: usize, c: usize| maps[r * tx + c][b];
            out[y * width + x] = at(y0, x0) * (1.0 - fy) * (1.0 - fx)
                + at(y0, x1) * (1.0 - fy) * fx
                + at(y1, x0) * fy * (1.0 - fx)
                + at(y1, x1) * fy * fx;
        }
    }
    v.with(out)
}

/// How much of the paper the ink is to cover: a dark picture gets its tones back, features stand out.
fn darkness(v: &Plane, px: f64, darker: f64) -> Plane {
    let calm = guided(v, px * 0.35, 0.001); // grain and cracks go, edges stay
    let even = zip(&calm, &equalised(&calm, 4.0, (1, 1)), |c, e| 0.65 * c + 0.35 * e);
    let light = zip(&even, &equalised(&even, 2.0, (6, 4)), |a, b| 0.7 * a + 0.3 * b);
    let near = zip(&calm, &blur(&calm, px * 0.7), |c, b| 1.1 * (c - b));
    let far = zip(&calm, &blur(&calm, px * 2.5), |c, b| 0.7 * (c - b));
    let light = zip(&zip(&light, &near, |l, n| l + n), &far, |l, f| l + f);
    let power = GAMMA * std::hint::black_box(2.0_f64).powf(-darker / 30.0);
    map(&light, |l| {
        let dark = (((1.0 - l).clamp(0.0, 1.0) - PAPER) / (1.0 - PAPER)).clamp(0.0, 1.0);
        steady(dark.powf(power) * TOP, 20)
    })
}

/// `np.gradient`: down the rows and along them.
pub(crate) fn gradient(a: &Plane) -> (Plane, Plane) {
    let (w, h) = (a.width, a.height);
    let at = |x: usize, y: usize| a.v[y * w + x];
    let mut gy = vec![0.0; a.v.len()];
    let mut gx = vec![0.0; a.v.len()];
    for y in 0..h {
        for x in 0..w {
            gy[y * w + x] = if y == 0 {
                (at(x, 1) - at(x, 0)) / 1.0
            } else if y == h - 1 {
                (at(x, h - 1) - at(x, h - 2)) / 1.0
            } else {
                (at(x, y + 1) - at(x, y - 1)) / 2.0
            };
            gx[y * w + x] = if x == 0 {
                (at(1, y) - at(0, y)) / 1.0
            } else if x == w - 1 {
                (at(w - 1, y) - at(w - 2, y)) / 1.0
            } else {
                (at(x + 1, y) - at(x - 1, y)) / 2.0
            };
        }
    }
    (a.with(gy), a.with(gx))
}

/// The direction along the edges, fine where they are clear, drawn to `ANGLE` elsewhere.
fn flow(v: &Plane, px: f64, reach: f64, pull: f64) -> Plane {
    let calm = blur(&guided(v, px * 0.6, 0.002), px * 0.4);
    let (gy, gx) = gradient(&calm);
    let strength = zip(&gx, &gy, |x, y| x * x + y * y);
    let weight = zip(&strength, &blur(&strength, px * 5.0), |s, b| 1.0 / (s + 0.7 * b + 2e-6));
    let (mut xx, mut yy, mut xy) = (map(v, |_| 0.0), map(v, |_| 0.0), map(v, |_| 0.0));
    for (size, share) in [(reach, 1.0), (3.0 * reach, 0.35)] {
        let part = |p: &Plane| map(&blur(&zip(p, &weight, |p, w| p * w), px * size), |b| share * b);
        xx = zip(&xx, &part(&zip(&gx, &gx, |a, b| a * b)), |a, b| a + b);
        yy = zip(&yy, &part(&zip(&gy, &gy, |a, b| a * b)), |a, b| a + b);
        xy = zip(&xy, &part(&zip(&gx, &gy, |a, b| a * b)), |a, b| a + b);
    }
    let (cos, sin) = cos_sin(radians(ANGLE));
    let (nx, ny) = (-round_to(sin, 12), round_to(cos, 12));
    let mut out = Vec::with_capacity(v.v.len());
    for i in 0..v.v.len() {
        let y = 2.0 * (xy.v[i] + pull * nx * ny);
        let x = xx.v[i] + pull * nx * nx - yy.v[i] - pull * ny * ny;
        out.push(steady(0.5 * y.atan2(x) + std::f64::consts::PI / 2.0, 20));
    }
    v.with(out)
}

// -- lines -------------------------------------------------------------------------------------- //
fn features(v: &Plane, px: f64, level: f64, least: f64) -> Vec<Stroke> {
    let way = flow(v, px, 1.2, 0.05);
    let calm = guided(v, px * 0.35, 0.0006);
    let thin = zip(&blur(&calm, px * 0.2), &blur(&calm, px * 0.44), |a, b| a - b); // below nought on a dark line
    let (width, height) = (v.width, v.height);
    let (cosine, sine): (Vec<f64>, Vec<f64>) = way
        .v
        .iter()
        .map(|&a| {
            let (c, s) = cos_sin(a);
            (steady(c, 20), steady(s, 20))
        })
        .unzip();
    // averaged along the flow, so that a line goes on: six steps one way, then six the other, added in that order
    let along = |start: usize| {
        let mut total = 0.0;
        for side in [1.0, -1.0] {
            let (mut x, mut y) = ((start % width) as f64, (start / width) as f64);
            let (mut dx, mut dy) = (side * cosine[start], side * sine[start]);
            for _ in 0..6 {
                let iy = (y.trunc() as i64).clamp(0, height as i64 - 1) as usize;
                let ix = (x.trunc() as i64).clamp(0, width as i64 - 1) as usize;
                let at = iy * width + ix;
                total += thin.v[at];
                let (ex, ey) = (cosine[at], sine[at]);
                let turn = if ex * dx + ey * dy < 0.0 { -1.0 } else { 1.0 };
                (dx, dy) = (ex * turn, ey * turn);
                (x, y) = (x + dx * 1.2, y + dy * 1.2);
            }
        }
        total
    };
    let mut total = vec![0.0; v.v.len()];
    let share = total.len().div_ceil(helpers(total.len()));
    std::thread::scope(|scope| {
        for (n, part) in total.chunks_mut(share).enumerate() {
            let along = &along;
            scope.spawn(move || {
                for (i, t) in part.iter_mut().enumerate() {
                    *t = along(n * share + i);
                }
            });
        }
    });
    let shade = blur(v, px * 1.2);
    let mut mask: Vec<bool> =
        (0..v.v.len()).map(|i| total[i] / 12.0 < -level * (0.55 + 0.45 * (shade.v[i] / 0.6).clamp(0.0, 1.4))).collect();
    let rim = ((px) as usize).max(2); // the edge of the picture is no line of it
    for y in 0..height {
        for x in 0..width {
            if y < rim || y + rim >= height || x < rim || x + rim >= width {
                mask[y * width + x] = false;
            }
        }
    }
    if !mask.contains(&true) {
        return Vec::new();
    }
    Mask::new(width, height, mask)
        .centerlines(Tracing::default())
        .into_iter()
        .map(|s| s.into_iter().map(|(x, y)| (x / px, y / px)).collect::<Stroke>())
        .filter(|s| length(s) >= least)
        .collect()
}

/// Lighter on nearly all sides: a spot, not a part of a line.
fn alone(v: &Plane, x: usize, y: usize, radius: f64) -> bool {
    let around = (0..12)
        .filter(|&i| {
            let (cos, sin) = cos_sin(f64::from(i) * std::f64::consts::PI / 6.0);
            let iy = ((y as f64 + radius * steady(sin, 32)).round_ties_even() as i64).clamp(0, v.height as i64 - 1) as usize;
            let ix = ((x as f64 + radius * steady(cos, 32)).round_ties_even() as i64).clamp(0, v.width as i64 - 1) as usize;
            v.v[iy * v.width + ix] > v.v[y * v.width + x] + 0.09
        })
        .count();
    around >= 10
}

/// Small dark spots in the light, such as pupils: a little spiral.
pub(crate) fn spots(v: &Plane, px: f64, pen: f64) -> Vec<Stroke> {
    let calm = guided(v, px * 0.3, 0.0006);
    let spot = zip(&blur(&calm, px * 0.45), &blur(&calm, px * 1.3), |a, b| a - b);
    let cell = ((px * 1.2) as usize).max(2);
    let (rows, columns) = (spot.height / cell, spot.width / cell);
    if rows == 0 || columns == 0 {
        return Vec::new();
    }
    let mut lowest = vec![0_usize; rows * columns];
    let mut depth = vec![0.0; rows * columns];
    for r in 0..rows {
        for c in 0..columns {
            let (mut best, mut at) = (f64::INFINITY, 0);
            for k in 0..cell * cell {
                let value = spot.v[(r * cell + k / cell) * spot.width + c * cell + k % cell];
                if value < best {
                    (best, at) = (value, k);
                }
            }
            (lowest[r * columns + c], depth[r * columns + c]) = (at, best);
        }
    }
    let around = blur(v, px * 2.5);
    let mut out = Vec::new();
    for r in 0..rows {
        for c in 0..columns {
            let here = depth[r * columns + c];
            if here >= -0.11 {
                continue;
            }
            let mut near = f64::INFINITY;
            for rr in r.saturating_sub(1)..(r + 2).min(rows) {
                for cc in c.saturating_sub(1)..(c + 2).min(columns) {
                    near = near.min(depth[rr * columns + cc]);
                }
            }
            let k = lowest[r * columns + c];
            let (y, x) = (r * cell + k / cell, c * cell + k % cell);
            if here > near || around.v[y * v.width + x] < 0.42 || !alone(&calm, x, y, 1.1 * px) {
                continue;
            }
            let (turns, radius) = (2.0, 0.9 * pen);
            let points = (0..23)
                .map(|k| {
                    let t = f64::from(k) / 22.0;
                    let (cos, sin) = cos_sin(2.0 * std::f64::consts::PI * turns * t);
                    (x as f64 / px + radius * t * cos, y as f64 / px + radius * t * sin)
                })
                .collect();
            out.push(points);
        }
    }
    out
}

// -- strokes ----------------------------------------------------------------------------------- //
/// What is still missing in every place, as a share of it that the ink has to cover.
struct Paper {
    dark: Plane,
    pen: f64,
    px: f64,
    left: Vec<f32>,
    kernels: HashMap<i64, (i64, Vec<f32>)>,
}

/// The spread of the ink at a reach, kept by its size in quarter pixels.
fn kernel_of(kernels: &mut HashMap<i64, (i64, Vec<f32>)>, reach: f64, pen: f64, px: f64) -> (i64, &[f32]) {
    let n = ((reach * px * 4.0).round_ties_even() as i64).max(2);
    let (r, k) = kernels.entry(n).or_insert_with(|| {
        let s = n as f64 / 4.0;
        let r = (2.6 * s).ceil() as i64;
        let g: Vec<f64> =
            (-r..=r).flat_map(|y| (-r..=r).map(move |x| steady(((-(x * x + y * y)) as f64 / (2.0 * s * s)).exp(), 32))).collect();
        let sum = numpy_sum(&g);
        (r, g.iter().map(|&g| (g / sum * pen * px) as f32).collect())
    });
    (*r, k)
}

impl Paper {
    fn new(dark: Plane, pen: f64, px: f64) -> Self {
        let left = dark.v.iter().map(|&d| d as f32).collect();
        Self { dark, pen, px, left, kernels: HashMap::new() }
    }

    /// Takes the ink of a stroke off, spread as far as its neighbours will be.
    fn draw(&mut self, stroke: &[(f64, f64)], dark: Option<&Plane>) {
        let (px, pen) = (self.px, self.pen);
        let (height, width) = (self.dark.height as i64, self.dark.width as i64);
        for seg in stroke.windows(2) {
            let ((ax, ay), (bx, by)) = (seg[0], seg[1]);
            let d = hypot(bx - ax, by - ay);
            let n = ((d / 0.25) as i64).max(1);
            for k in 0..n {
                let t = (k as f64 + 0.5) / n as f64;
                let (ix, iy) = (((ax + (bx - ax) * t) * px) as i64, ((ay + (by - ay) * t) * px) as i64);
                let source = dark.unwrap_or(&self.dark);
                let tone = source.v[(iy.clamp(0, height - 1) * width + ix.clamp(0, width - 1)) as usize];
                let reach = py_min(py_max(0.4 * pen / py_max(tone, 0.05), 0.22), 0.95);
                let factor = (d / n as f64 * px) as f32;
                let (r, kernel) = kernel_of(&mut self.kernels, reach, pen, px);
                let size = 2 * r + 1;
                let (y0, y1, x0, x1) = ((iy - r).max(0), (iy + r + 1).min(height), (ix - r).max(0), (ix + r + 1).min(width));
                for y in y0..y1 {
                    let row = &mut self.left[(y * width + x0) as usize..(y * width + x1) as usize];
                    let from = ((y - iy + r) * size + (x0 - ix + r)) as usize;
                    for (left, k) in row.iter_mut().zip(&kernel[from..]) {
                        *left -= k * factor;
                    }
                }
            }
        }
    }

    /// The mean of what is missing in blocks of 4 × 4, as numpy takes the mean of singles.
    fn missing(&self, (r0, r1): (usize, usize), (c0, c1): (usize, usize)) -> Vec<f32> {
        let width = self.dark.width;
        let mut out = Vec::with_capacity((r1 - r0) * (c1 - c0));
        for r in r0..r1 {
            for c in c0..c1 {
                let mut acc = 0.0_f32;
                for i in 0..4 {
                    let mut row = 0.0_f32;
                    for j in 0..4 {
                        row += self.left[(r * 4 + i) * width + c * 4 + j];
                    }
                    acc += row;
                }
                out.push(acc / 16.0);
            }
        }
        out
    }

    /// Strokes along `way`, always where most is missing; none through what is `bare`.
    fn fill(&mut self, way: &Plane, w: f64, h: f64, bare: &[bool]) -> Vec<Stroke> {
        const CELL: usize = 4;
        let (begin, go, least) = (0.065_f64, 0.015_f64, 1.6_f64);
        let (px, height, width, rim) = (self.px, self.dark.height, self.dark.width, 0.5 * self.pen);
        let (rows, columns) = (height / CELL, width / CELL);
        let (cos, sin): (Vec<f64>, Vec<f64>) = way
            .v
            .iter()
            .map(|&a| {
                let (c, s) = cos_sin(a);
                (f64::from(steady(c, 20) as f32), f64::from(steady(s, 20) as f32))
            })
            .unzip();
        let all = (height * width) as i64;
        // a memoryview of Python: an index below nought counts from the end
        let place = |x: f64, y: f64| {
            let i = ((y * px) as i64).min(height as i64 - 1) * width as i64 + ((x * px) as i64).min(width as i64 - 1);
            (if i < 0 { all + i } else { i }) as usize
        };
        let mut out = Vec::new();
        if rows == 0 || columns == 0 {
            return out;
        }
        let mut where_ = Peaks::new(self.missing((0, rows), (0, columns)));
        loop {
            let best = where_.top();
            let (r, c) = (best / columns, best % columns);
            if where_.get(best) < begin as f32 {
                return out;
            }
            let (x, y) = ((c as f64 + 0.5) * CELL as f64 / px, (r as f64 + 0.5) * CELL as f64 / px);
            let i = place(x, y);
            let left = &self.left;
            let need = |x: f64, y: f64| {
                if rim < x && x < w - rim && rim < y && y < h - rim { f64::from(left[place(x, y)]) } else { -9.0 }
            };
            let side = |mut x: f64, mut y: f64, mut dx: f64, mut dy: f64| {
                let mut points: Stroke = Vec::new();
                let mut short = 0; // points at the end where nothing was missing
                while (points.len() as f64) * STEP < LONGEST {
                    let i = place(x, y);
                    let (mut ex, mut ey) = (cos[i], sin[i]);
                    if ex * dx + ey * dy < 0.0 {
                        (ex, ey) = (-ex, -ey);
                    }
                    if ex * dx + ey * dy < 0.35 {
                        break;
                    }
                    (ex, ey) = ((dx + ex) / 2.0, (dy + ey) / 2.0);
                    let n = hypot(ex, ey);
                    let n = if n == 0.0 { 1.0 } else { n };
                    (dx, dy) = (ex / n, ey / n);
                    (x, y) = (x + dx * STEP, y + dy * STEP);
                    let mean =
                        0.5 * need(x, y) + 0.25 * need(x - dy * 0.2, y + dx * 0.2) + 0.25 * need(x + dy * 0.2, y - dx * 0.2);
                    if mean < -1.5 || bare[place(x, y)] {
                        break;
                    }
                    short = if mean < go { short + 1 } else { 0 };
                    if short > 1 || mean < go - 0.15 {
                        break;
                    }
                    points.push((x, y));
                }
                if short > 0 && !points.is_empty() {
                    points.pop();
                }
                points
            };
            let mut stroke = side(x, y, -cos[i], -sin[i]);
            stroke.reverse();
            stroke.push((x, y));
            stroke.extend(side(x, y, cos[i], sin[i]));
            if (stroke.len() as f64) * STEP < least {
                where_.set(best, -1.0); // no room for one here
                continue;
            }
            self.draw(&stroke, None);
            let (xs, ys): (Vec<f64>, Vec<f64>) = stroke.iter().copied().unzip();
            let lo = |v: &[f64]| v.iter().copied().fold(v[0], py_min);
            let hi = |v: &[f64]| v.iter().copied().fold(v[0], py_max);
            let cell = CELL as i64;
            let c0 = (((lo(&xs) - 3.0) * px) as i64).div_euclid(cell).max(0) as usize;
            let c1 = ((((hi(&xs) + 3.0) * px) as i64).div_euclid(cell) + 1).min(columns as i64) as usize;
            let r0 = (((lo(&ys) - 3.0) * px) as i64).div_euclid(cell).max(0) as usize;
            let r1 = ((((hi(&ys) + 3.0) * px) as i64).div_euclid(cell) + 1).min(rows as i64) as usize;
            out.push(stroke);
            if r1 > r0 && c1 > c0 {
                let fresh = self.missing((r0, r1), (c0, c1));
                for (k, value) in fresh.into_iter().enumerate() {
                    let at = (r0 + k / (c1 - c0)) * columns + c0 + k % (c1 - c0);
                    if where_.get(at) >= 0.0 {
                        where_.set(at, value);
                    }
                }
            }
        }
    }
}

/// Values with the place of their largest at hand, as `np.argmax`: the first of equal ones.
///
/// The values are kept in blocks, each with the place of its largest; a change marks its block, which is looked at
/// again only when the largest is asked for.
pub(crate) struct Peaks {
    values: Vec<f32>,
    best: Vec<usize>,
    stale: Vec<bool>,
}

impl Peaks {
    const BLOCK: usize = 256;

    pub(crate) fn new(values: Vec<f32>) -> Self {
        let blocks = values.len().div_ceil(Self::BLOCK);
        Self { values, best: vec![0; blocks], stale: vec![true; blocks] }
    }

    pub(crate) fn get(&self, k: usize) -> f32 {
        self.values[k]
    }

    pub(crate) fn set(&mut self, k: usize, value: f32) {
        self.values[k] = value;
        self.stale[k / Self::BLOCK] = true;
    }

    /// The place of the largest value, the first of equal ones (no value is NaN).
    pub(crate) fn top(&mut self) -> usize {
        for (b, stale) in self.stale.iter_mut().enumerate() {
            if *stale {
                let start = b * Self::BLOCK;
                let block = &self.values[start..(start + Self::BLOCK).min(self.values.len())];
                // the value first, then its place: the computer compares many at once so
                let most = block.iter().fold(f32::NEG_INFINITY, |most, &v| if v > most { v } else { most });
                self.best[b] = start + block.iter().position(|&v| v == most).unwrap_or(0);
                *stale = false;
            }
        }
        let mut best = self.best[0];
        for &k in &self.best[1..] {
            if self.values[k] > self.values[best] {
                best = k;
            }
        }
        best
    }
}

/// Goes on from the end of a stroke to the next one where the link is lost in the dark.
pub(crate) fn linked(strokes: &[Stroke], dark: &Plane, px: f64) -> Vec<Stroke> {
    let end_of = |n: usize, first: bool| if first { strokes[n][0] } else { strokes[n][strokes[n].len() - 1] };
    let key = |p: (f64, f64)| ((p.0 / LINK) as i64, (p.1 / LINK) as i64);
    let mut ends: HashMap<(i64, i64), Vec<(usize, bool)>> = HashMap::new();
    for n in 0..strokes.len() {
        for first in [true, false] {
            ends.entry(key(end_of(n, first))).or_default().push((n, first));
        }
    }
    let (height, width) = (dark.height as i64, dark.width as i64);
    let wrap = |i: i64, n: i64| if i < 0 { i + n } else { i };
    let lost = |a: (f64, f64), b: (f64, f64)| {
        [0.25, 0.5, 0.75].iter().all(|&t| {
            let row = wrap((((a.1 + (b.1 - a.1) * t) * px) as i64).min(height - 1), height);
            let col = wrap((((a.0 + (b.0 - a.0) * t) * px) as i64).min(width - 1), width);
            dark.v[(row * width + col) as usize] >= LINK_DARK
        })
    };
    let mut used = vec![false; strokes.len()];
    let nearest = |p: (f64, f64), used: &[bool]| {
        let (mut best, mut found) = (LINK, None);
        let (ki, kj) = key(p);
        for i in ki - 1..=ki + 1 {
            for j in kj - 1..=kj + 1 {
                for &(n, first) in ends.get(&(i, j)).map_or(&[][..], Vec::as_slice) {
                    let q = end_of(n, first);
                    let d = distance(Point::new(p.0, p.1), Point::new(q.0, q.1));
                    if !used[n] && d < best && lost(p, q) {
                        (best, found) = (d, Some((n, first)));
                    }
                }
            }
        }
        found
    };
    let mut out = Vec::new();
    for n in 0..strokes.len() {
        if used[n] {
            continue;
        }
        used[n] = true;
        let mut s = strokes[n].clone();
        for _ in 0..2 {
            while let Some((m, first)) = nearest(s[s.len() - 1], &used) {
                used[m] = true;
                if first {
                    s.extend_from_slice(&strokes[m]);
                } else {
                    s.extend(strokes[m].iter().rev());
                }
            }
            s.reverse();
        }
        out.push(s);
    }
    out
}

/// A smooth stroke with one point per millimetre.
fn thinned(s: &[(f64, f64)]) -> Stroke {
    if s.len() > 4 {
        let mut out: Stroke = s[..s.len() - 1].iter().step_by(3).copied().collect();
        out.push(s[s.len() - 1]);
        out
    } else {
        s.to_vec()
    }
}

/// Its corners cut twice, its ends kept.
pub(crate) fn softened(mut s: Stroke) -> Stroke {
    for _ in 0..2 {
        if s.len() < 3 {
            return s;
        }
        let mut cut = vec![s[0]];
        for w in s.windows(2) {
            let ((ax, ay), (bx, by)) = (w[0], w[1]);
            cut.push((0.75 * ax + 0.25 * bx, 0.75 * ay + 0.25 * by));
            cut.push((0.25 * ax + 0.75 * bx, 0.25 * ay + 0.75 * by));
        }
        cut.push(s[s.len() - 1]);
        s = cut;
    }
    s
}

/// A drawing, a diagram or writing on light paper, unevenly lit perhaps: nearly no tones between.
pub fn is_line_art(image: &Grey) -> bool {
    let small = image.thumbnail(400, 400);
    let v = stretched(Grid {
        width: small.width(),
        height: small.height(),
        v: small.pixels().iter().map(|&p| f64::from(p) / 255.0).collect(),
    });
    let small = Grey::new(v.width, v.height, v.v.iter().map(|&x| (x * 255.0) as u8).collect());
    let v: Vec<f64> = small.pixels().iter().map(|&p| f64::from(p) / 255.0).collect();
    let paper = small.max_filter(11).gaussian_blur(8.0);
    let ratio: Vec<f64> = v
        .iter()
        .zip(paper.pixels())
        .map(|(&v, &p)| {
            let p = f64::from(p) / 255.0;
            v / if p >= 0.02 { p } else { 0.02 }
        })
        .collect();
    let n = v.len() as f64;
    let share = |count: usize| count as f64 / n;
    let between = share(ratio.iter().filter(|&&r| r > 0.45 && r < 0.8).count());
    share(ratio.iter().filter(|&&r| r > 0.85).count()) > 0.8
        && between < 0.13
        && share(v.iter().filter(|&&x| x > 0.5).count()) > 0.6
}

/// A drawing with a pen: the lines of the features, then strokes for the tones and a second layer across the dark.
pub fn pen_drawing(image: &Grey, detail: Detail, darker: f64, w: f64, h: f64) -> Vec<Stroke> {
    let pen = detail.pen_mm();
    let px = resolution(pen, w, h);
    let v = loaded(image, w, h, px);
    let dark = darkness(&v, px, darker);
    let mut lines = features(&v, px, 0.016, 1.2);
    lines.extend(spots(&v, px, pen));
    let mut paper = Paper::new(dark.with(dark.v.clone()), pen, px);
    let deep = map(&dark, |d| if d >= 0.6 { d } else { 0.6 });
    for line in &lines {
        paper.draw(line, Some(&deep));
    }
    let way = flow(&v, px, 1.6, PULL);
    let mut first = Paper::new(map(&dark, |d| if d <= CROSS { d } else { CROSS }), pen, px);
    for (f, (&p, &d)) in first.left.iter_mut().zip(paper.left.iter().zip(&dark.v)) {
        *f += 0.8 * (p - d as f32);
    }
    let along = first.fill(&way, w, h, &dark.v.iter().map(|&d| d < NO_INK).collect::<Vec<_>>());
    let rest = map(&dark, |d| (d - CROSS).clamp(0.0, 1.0));
    let mut second = Paper::new(rest.with(rest.v.clone()), pen, px);
    for (s, (&f, &r)) in second.left.iter_mut().zip(first.left.iter().zip(&rest.v)) {
        *s += f.clamp(-0.08, 0.08) * if r > 0.03 { 1.0 } else { 0.0 };
    }
    let across = second.fill(&map(&way, |a| a + radians(ACROSS)), w, h, &rest.v.iter().map(|&r| r < 0.02).collect::<Vec<_>>());
    let mut out: Vec<Stroke> = lines.into_iter().map(softened).collect();
    out.extend(linked(&along.iter().map(|s| thinned(s)).collect::<Vec<_>>(), &dark, px));
    out.extend(linked(&across.iter().map(|s| thinned(s)).collect::<Vec<_>>(), &dark, px));
    out
}

/// Only the lines of the features: a few minutes to draw.
pub fn contours(image: &Grey, detail: Detail, darker: f64, w: f64, h: f64) -> Vec<Stroke> {
    let pen = detail.pen_mm();
    let px = resolution(pen, w, h);
    let v = loaded(image, w, h, px);
    let level = match detail {
        Detail::Coarse => 0.026,
        Detail::Normal => 0.018,
        Detail::Fine | Detail::Finest => 0.012,
    } * std::hint::black_box(2.0_f64).powf(-darker / 25.0);
    let least = match detail {
        Detail::Coarse => 4.0,
        Detail::Normal => 2.6,
        Detail::Fine | Detail::Finest => 1.8,
    };
    let mut lines = features(&v, px, level, least);
    lines.extend(spots(&v, px, pen));
    lines.into_iter().map(softened).collect()
}
