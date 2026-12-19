//! Grey pictures of 8 bits and what Pillow 13 does to them, to the last bit: resizing, blurring, the largest of the
//! pixels around, stretching the tones, and the grey of colours.  And masks of ink thinned to their skeleton
//! and traced along their middle.
//!
//! Every operation follows Pillow's own integer arithmetic, so a photo becomes the same strokes as in VecScribe for
//! Python.

mod blur;
mod centerline;
mod colour;
mod draw;
mod mask;
mod resample;

use std::fmt;

pub use centerline::{Tracing, Xy, numpy_sum};
pub use colour::{grey_of_rgb, grey_of_rgba_on_white, rgba_on_white};
pub use draw::wide_lines;
pub use mask::Mask;
pub use resample::Filter;

/// A picture of grey pixels, row by row from the top left corner; 0 is black.
#[derive(Clone, PartialEq, Eq)]
pub struct Grey {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl fmt::Debug for Grey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Grey({} x {})", self.width, self.height)
    }
}

/// A quarter turn, clockwise, as `Image.rotate(-degrees, expand=True)` turns a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    /// 90 degrees clockwise.
    Right,
    /// 180 degrees.
    Over,
    /// 90 degrees counter-clockwise.
    Left,
}

impl Grey {
    /// # Panics
    /// When there are not `width` × `height` pixels.
    pub fn new(width: usize, height: usize, pixels: Vec<u8>) -> Self {
        assert_eq!(pixels.len(), width * height, "{width} x {height} pixels expected");
        Self { width, height, pixels }
    }

    /// Every pixel the same.
    pub fn filled(width: usize, height: usize, value: u8) -> Self {
        Self { width, height, pixels: vec![value; width * height] }
    }

    /// Pixels across.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Pixels down.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Row by row.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    /// The pixels, row by row.
    pub fn into_pixels(self) -> Vec<u8> {
        self.pixels
    }

    /// One row.
    pub fn row(&self, y: usize) -> &[u8] {
        &self.pixels[y * self.width..(y + 1) * self.width]
    }

    /// The pixel in column `x` of row `y`.
    pub fn at(&self, x: usize, y: usize) -> u8 {
        self.pixels[y * self.width + x]
    }

    /// Rows become columns.
    pub fn transposed(&self) -> Self {
        let mut out = vec![0; self.pixels.len()];
        for y in 0..self.height {
            for (x, &v) in self.row(y).iter().enumerate() {
                out[x * self.height + y] = v;
            }
        }
        Self { width: self.height, height: self.width, pixels: out }
    }

    /// Turned by a quarter, a half or three quarters; nothing is lost.
    pub fn turned(&self, turn: Turn) -> Self {
        match turn {
            Turn::Over => Self { width: self.width, height: self.height, pixels: self.pixels.iter().rev().copied().collect() },
            Turn::Right => {
                let t = self.transposed();
                Self { pixels: t.pixels.chunks(t.width).flat_map(|row| row.iter().rev().copied()).collect(), ..t }
            }
            Turn::Left => {
                let t = self.transposed();
                Self { pixels: t.pixels.chunks(t.width).rev().flatten().copied().collect(), ..t }
            }
        }
    }

    /// The part from (`x`, `y`) on, `width` × `height` pixels.
    ///
    /// # Panics
    /// When the part is not within the picture.
    pub fn cropped(&self, x: usize, y: usize, width: usize, height: usize) -> Self {
        assert!(x + width <= self.width && y + height <= self.height, "the part is outside the picture");
        let pixels = (y..y + height).flat_map(|r| self.row(r)[x..x + width].iter().copied()).collect();
        Self { width, height, pixels }
    }

    /// `Image.filter(ImageFilter.MaxFilter(size))`: the lightest pixel of the `size` × `size` around; beyond the
    /// edges the edge goes on.
    ///
    /// # Panics
    /// When `size` is even.
    pub fn max_filter(&self, size: usize) -> Self {
        self.rank(size, u8::max)
    }

    /// `Image.filter(ImageFilter.MinFilter(size))`: the darkest pixel around.
    ///
    /// # Panics
    /// When `size` is even.
    pub fn min_filter(&self, size: usize) -> Self {
        self.rank(size, u8::min)
    }

    fn rank(&self, size: usize, pick: impl Fn(u8, u8) -> u8 + Copy) -> Self {
        assert!(size % 2 == 1, "a filter of {size} pixels has no middle");
        Self { width: self.width, height: self.height, pixels: extreme_around(&self.pixels, self.width, size, pick) }
    }

    /// `ImageOps.autocontrast(image, cutoff)`: the darkest and the lightest `cutoff` percent cut off, the rest
    /// stretched from black to white.
    pub fn autocontrast(&self, cutoff: u32) -> Self {
        let mut h = [0_u64; 256];
        for &v in &self.pixels {
            h[usize::from(v)] += 1;
        }
        let n: u64 = h.iter().sum();
        let mut cut = n * u64::from(cutoff) / 100;
        for v in h.iter_mut() {
            if cut > *v {
                cut -= *v;
                *v = 0;
            } else {
                *v -= cut;
                cut = 0;
            }
            if cut == 0 {
                break;
            }
        }
        cut = n * u64::from(cutoff) / 100;
        for v in h.iter_mut().rev() {
            if cut > *v {
                cut -= *v;
                *v = 0;
            } else {
                *v -= cut;
                cut = 0;
            }
            if cut == 0 {
                break;
            }
        }
        let lo = h.iter().position(|&v| v > 0).unwrap_or(255);
        let hi = h.iter().rposition(|&v| v > 0).unwrap_or(0);
        if hi <= lo {
            return self.clone();
        }
        let scale = 255.0 / (hi - lo) as f64;
        let offset = -(lo as f64) * scale;
        let table: Vec<u8> = (0..256).map(|i| (f64::from(i) * scale + offset).trunc().clamp(0.0, 255.0) as u8).collect();
        Self { pixels: self.pixels.iter().map(|&v| table[usize::from(v)]).collect(), ..*self }
    }
}

/// The pick of the `n` × `n` values around each one of a picture `width` values wide (`n` odd); at the edges, of
/// those there are. Along the rows first, then down the columns, each window folded from its first value in order,
/// as numpy and Pillow fold them: with a pick that is not quite a maximum or minimum (of floats) the result is still
/// theirs.
pub fn extreme_around<T: Copy>(v: &[T], width: usize, n: usize, pick: impl Fn(T, T) -> T + Copy) -> Vec<T> {
    if v.is_empty() || width == 0 {
        return v.to_vec();
    }
    let (half, height) = (n / 2, v.len() / width);
    let mut rows = Vec::with_capacity(v.len());
    for row in v.chunks_exact(width) {
        for x in 0..width {
            let (lo, hi) = (x.saturating_sub(half), (x + half).min(width - 1));
            rows.push(row[lo..=hi].iter().copied().fold(row[lo], pick));
        }
    }
    // down the columns a whole row at a time, which is what the caches and the vector unit like
    let mut out = Vec::with_capacity(v.len());
    for y in 0..height {
        let (lo, hi) = (y.saturating_sub(half), (y + half).min(height - 1));
        let start = out.len();
        out.extend_from_slice(&rows[lo * width..(lo + 1) * width]);
        for above in rows[lo * width..(hi + 1) * width].chunks_exact(width) {
            for (o, &a) in out[start..].iter_mut().zip(above) {
                *o = pick(*o, a);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As it was first written: along the rows, then along the rows of the picture turned over its diagonal.
    fn by_turning<T: Copy>(v: &[T], width: usize, n: usize, pick: fn(T, T) -> T) -> Vec<T> {
        let half = n / 2;
        let along = |v: &[T], width: usize| -> Vec<T> {
            v.chunks_exact(width)
                .flat_map(|row| {
                    (0..width).map(move |x| {
                        let (lo, hi) = (x.saturating_sub(half), (x + half).min(width - 1));
                        row[lo..=hi].iter().copied().fold(row[lo], pick)
                    })
                })
                .collect()
        };
        let turned = |v: &[T], width: usize| -> Vec<T> {
            let height = v.len() / width;
            (0..width).flat_map(|x| (0..height).map(move |y| v[y * width + x])).collect()
        };
        let height = v.len() / width;
        turned(&along(&turned(&along(v, width), width), height), height)
    }

    #[test]
    fn windows_are_picked_in_the_order_of_numpy() {
        // a pick that is not a true maximum: which of two equal zeros, or of a number and NaN, it keeps depends on
        // the order, so the order is checked too
        fn larger(a: f32, b: f32) -> f32 {
            if b > a { b } else { a }
        }
        let mut seed: u32 = 7;
        let mut next = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            seed >> 8
        };
        for (width, height, n) in [(1, 1, 3), (5, 1, 3), (1, 6, 5), (17, 9, 7), (30, 31, 13), (8, 8, 21)] {
            let v: Vec<f32> = (0..width * height)
                .map(|_| match next() % 7 {
                    0 => 0.0,
                    1 => -0.0,
                    2 => f32::NAN,
                    _ => (next() % 100) as f32 / 100.0,
                })
                .collect();
            let (ours, theirs) = (extreme_around(&v, width, n, larger), by_turning(&v, width, n, larger));
            assert_eq!(
                ours.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
                theirs.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
            );
            let b: Vec<bool> = v.iter().map(|&x| x > 0.3).collect();
            assert_eq!(extreme_around(&b, width, n, |a, b| a && b), by_turning(&b, width, n, |a, b| a && b));
        }
        assert!(extreme_around::<u8>(&[], 0, 3, u8::max).is_empty());
    }
}
