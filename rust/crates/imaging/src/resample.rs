//! `Image.resize`, `Image.reduce` and `Image.thumbnail` of Pillow 13 for grey pictures.

use crate::Grey;

/// 22 bits after the point in the weights of a pixel.
const PRECISION_BITS: u32 = 32 - 8 - 2;

/// How the pixels of a new size are weighed from the old ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    /// `Image.LANCZOS`: sinc in a window of three.
    Lanczos,
    /// `Image.BICUBIC`, a = -0.5.
    Bicubic,
}

impl Filter {
    fn support(self) -> f64 {
        match self {
            Self::Lanczos => 3.0,
            Self::Bicubic => 2.0,
        }
    }

    fn weight(self, x: f64) -> f64 {
        match self {
            Self::Lanczos => {
                if (-3.0..3.0).contains(&x) {
                    sinc(x) * sinc(x / 3.0)
                } else {
                    0.0
                }
            }
            Self::Bicubic => {
                const A: f64 = -0.5;
                let x = x.abs();
                if x < 1.0 {
                    ((A + 2.0) * x - (A + 3.0)) * x * x + 1.0
                } else if x < 2.0 {
                    (((x - 5.0) * x + 8.0) * x - 4.0) * A
                } else {
                    0.0
                }
            }
        }
    }
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        return 1.0;
    }
    let x = x * std::f64::consts::PI;
    x.sin() / x
}

/// For every new pixel, the first old one it is made of and the weights.
struct Weights {
    first: Vec<usize>,
    weights: Vec<Vec<i32>>,
}

/// `precompute_coeffs` and `normalize_coeffs_8bpc`; `from`..`to` is the part of the old pixels, in pixels.
fn weights(old: usize, from: f32, to: f32, new: usize, filter: Filter) -> Weights {
    let scale = f64::from(to - from) / new as f64;
    let filterscale = if scale < 1.0 { 1.0 } else { scale };
    let support = filter.support() * filterscale;
    let ss = 1.0 / filterscale;
    let mut out = Weights { first: Vec::with_capacity(new), weights: Vec::with_capacity(new) };
    for xx in 0..new {
        let center = f64::from(from) + (xx as f64 + 0.5) * scale;
        let lo = ((center - support + 0.5) as i64).max(0);
        let hi = ((center + support + 0.5) as i64).min(old as i64);
        let k: Vec<f64> = (lo..hi.max(lo)).map(|x| filter.weight((x as f64 - center + 0.5) * ss)).collect();
        let mut ww = 0.0;
        for w in &k {
            ww += w;
        }
        let k = k.into_iter().map(|w| if ww == 0.0 { w } else { w / ww });
        let one = f64::from(1_u32 << PRECISION_BITS);
        out.first.push(lo as usize);
        out.weights.push(k.map(|w| if w < 0.0 { (-0.5 + w * one) as i32 } else { (0.5 + w * one) as i32 }).collect());
    }
    out
}

/// One pass along the rows; `rows` of the old picture are used, from `first_row` on.
fn along_rows(g: &Grey, w: &Weights, first_row: usize, rows: usize) -> Grey {
    let width = w.first.len();
    let mut out = Vec::with_capacity(width * rows);
    for y in first_row..first_row + rows {
        let row = g.row(y);
        for (&lo, k) in w.first.iter().zip(&w.weights) {
            let mut ss: i32 = 1 << (PRECISION_BITS - 1);
            for (&v, &k) in row[lo..lo + k.len()].iter().zip(k) {
                ss += i32::from(v) * k;
            }
            out.push((ss >> PRECISION_BITS).clamp(0, 255) as u8);
        }
    }
    Grey::new(width, rows, out)
}

/// One pass along the columns, over all of them.
fn along_columns(g: &Grey, w: &Weights, shift: usize) -> Grey {
    let height = w.first.len();
    let mut out = Vec::with_capacity(g.width() * height);
    for (&lo, k) in w.first.iter().zip(&w.weights) {
        for x in 0..g.width() {
            let mut ss: i32 = 1 << (PRECISION_BITS - 1);
            for (i, &k) in k.iter().enumerate() {
                ss += i32::from(g.at(x, lo - shift + i)) * k;
            }
            out.push((ss >> PRECISION_BITS).clamp(0, 255) as u8);
        }
    }
    Grey::new(g.width(), height, out)
}

impl Grey {
    /// `Image.resize((width, height), filter)`.
    pub fn resized(&self, width: usize, height: usize, filter: Filter) -> Self {
        self.resized_from(width, height, filter, [0.0, 0.0, self.width() as f32, self.height() as f32])
    }

    /// `Image.resize((width, height), filter, box)`: `area` is left, top, right and bottom of the part of the old
    /// picture, in pixels.
    pub fn resized_from(&self, width: usize, height: usize, filter: Filter, area: [f32; 4]) -> Self {
        // a part of whole pixels as large as asked is only cut out
        if area[0].fract() == 0.0
            && area[1].fract() == 0.0
            && area[2] - area[0] == width as f32
            && area[3] - area[1] == height as f32
        {
            return self.cropped(area[0] as usize, area[1] as usize, width, height);
        }
        let across = width != self.width() || area[0] != 0.0 || area[2] != width as f32;
        let down = height != self.height() || area[1] != 0.0 || area[3] != height as f32;
        // Pillow 13 makes the picture lower first when it loses more rows than columns
        let (lost_rows, lost_columns) = (self.height() as i64 - height as i64, self.width() as i64 - width as i64);
        if !(lost_rows > 0 && lost_rows > 2 * lost_columns) {
            return self.rows_then_columns(width, height, filter, area, across, down);
        }
        let turned = self.transposed();
        turned.rows_then_columns(height, width, filter, [area[1], area[0], area[3], area[2]], down, across).transposed()
    }

    fn rows_then_columns(&self, width: usize, height: usize, filter: Filter, area: [f32; 4], across: bool, down: bool) -> Self {
        let horizontal = weights(self.width(), area[0], area[2], width, filter);
        let vertical = weights(self.height(), area[1], area[3], height, filter);
        let first = vertical.first[0];
        let last = vertical.first[height - 1] + vertical.weights[height - 1].len();
        let mut g = self.clone();
        let mut shift = 0;
        if across {
            g = along_rows(&g, &horizontal, first, last - first);
            shift = first;
        }
        if down {
            g = along_columns(&g, &vertical, shift);
        }
        g
    }

    /// `Image.reduce((fx, fy))`: every new pixel is the mean of `fx` × `fy` old ones; at the right and the bottom
    /// of fewer.
    ///
    /// # Panics
    /// When a factor is 0.
    pub fn reduced(&self, fx: usize, fy: usize) -> Self {
        assert!(fx > 0 && fy > 0, "a picture is not reduced by 0");
        let (w, h) = (self.width().div_ceil(fx), self.height().div_ceil(fy));
        let mut out = Vec::with_capacity(w * h);
        for y in 0..h {
            let rows = y * fy..((y + 1) * fy).min(self.height());
            for x in 0..w {
                let columns = x * fx..((x + 1) * fx).min(self.width());
                let n = (rows.len() * columns.len()) as u32;
                let sum: u32 =
                    rows.clone().map(|r| self.row(r)[columns.clone()].iter().map(|&v| u32::from(v)).sum::<u32>()).sum();
                // division_UINT32: a float of 2^32 over the largest sum
                let multiplier = (4_294_967_296.0_f32 / (256 * n) as f32) as u32;
                out.push((sum.wrapping_add(n / 2).wrapping_mul(multiplier) >> 24) as u8);
            }
        }
        Self::new(w, h, out)
    }

    /// `Image.thumbnail((width, height))`: as large as fits, the shape kept; first reduced while it is more than
    /// twice as large, then bicubic.  Never larger than it is.
    pub fn thumbnail(&self, width: usize, height: usize) -> Self {
        let (w, h) = (self.width(), self.height());
        if width >= w && height >= h {
            return self.clone();
        }
        let aspect = w as f64 / h as f64;
        let (x, y) = if width as f64 / height as f64 >= aspect {
            let n = height as f64 * aspect;
            (rounded_aspect(n, |n| (aspect - n / height as f64).abs()), height)
        } else {
            let n = width as f64 / aspect;
            (width, rounded_aspect(n, |n| if n == 0.0 { 0.0 } else { (aspect - width as f64 / n).abs() }))
        };
        if (x, y) == (w, h) {
            return self.clone();
        }
        let fx = ((w as f64 / x as f64 / 2.0) as usize).max(1);
        let fy = ((h as f64 / y as f64 / 2.0) as usize).max(1);
        if fx > 1 || fy > 1 {
            let area = [0.0, 0.0, (w as f64 / fx as f64) as f32, (h as f64 / fy as f64) as f32];
            return self.reduced(fx, fy).resized_from(x, y, Filter::Bicubic, area);
        }
        self.resized(x, y, Filter::Bicubic)
    }
}

/// `max(min(floor(n), ceil(n), key=key), 1)`.
fn rounded_aspect(n: f64, key: impl Fn(f64) -> f64) -> usize {
    let (lo, hi) = (n.floor(), n.ceil());
    let best = if key(hi) < key(lo) { hi } else { lo };
    (best as usize).max(1)
}
