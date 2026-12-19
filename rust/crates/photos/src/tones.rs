//! The darkness of a photo, sampled at so many pixels per millimetre.

use vecscribe_imaging::{Filter, Grey};

use crate::{SHADE_PX, steady};

/// Numbers per pixel, row by row; 0 is paper, 1 full ink.
#[derive(Debug, Clone, PartialEq)]
pub struct Tones {
    width: usize,
    height: usize,
    values: Vec<f64>,
}

impl Tones {
    /// The pixels of a grey picture over 255: `np.asarray(image, float) / 255.0`.
    pub fn of(image: &Grey) -> Self {
        Self {
            width: image.width(),
            height: image.height(),
            values: image.pixels().iter().map(|&v| f64::from(v) / 255.0).collect(),
        }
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
    pub fn values(&self) -> &[f64] {
        &self.values
    }

    /// `_sample`: the pixel under (`x`, `y`) mm; outside, the nearest edge pixel.
    pub fn sample(&self, x: f64, y: f64) -> f64 {
        let col = ((x * SHADE_PX) as i64).clamp(0, self.width as i64 - 1) as usize;
        let row = ((y * SHADE_PX) as i64).clamp(0, self.height as i64 - 1) as usize;
        self.values[row * self.width + col]
    }
}

/// `_resized`: so many pixels per millimetre of `w` × `h` mm, at least 8 each way.
pub(crate) fn resized(image: &Grey, w: f64, h: f64, per_mm: f64) -> Grey {
    let width = ((w * per_mm).round_ties_even() as usize).max(8);
    let height = ((h * per_mm).round_ties_even() as usize).max(8);
    image.resized(width, height, Filter::Lanczos)
}

/// `_darkness`: 0 (paper) to 1 (full ink), `SHADE_PX` per mm, stretched over the full range; `dark` from -50
/// (lighter) to 50 (darker).
pub fn darkness(image: &Grey, dark: f64, w: f64, h: f64) -> Tones {
    let small = resized(image, w, h, SHADE_PX).gaussian_blur(0.8).autocontrast(1);
    let mut t = Tones::of(&small);
    // `pow` of the C library, as Python's `**`: left to itself the compiler would make it `exp2`
    let power = std::hint::black_box(2.0_f64).powf(-dark / 25.0);
    for v in &mut t.values {
        let d = (1.0 - *v).clamp(0.0, 1.0);
        *v = if dark == 0.0 { d } else { steady(d.powf(power), 36) };
    }
    t
}
