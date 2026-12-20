//! Lines: dark lines on light paper (a drawing, a diagram, handwriting).  Uneven light is taken out, and what is
//! darker than the paper around it is traced along its middle.

use vecscribe_geometry::python::sum;
use vecscribe_geometry::{Point, distance};
use vecscribe_imaging::{Mask, Tracing};

use crate::tones::resized;
use crate::{Detail, Stroke};

/// Brightness relative to the paper around: darker is ink, and a little lighter is faint ink.
const INK: f64 = 0.74;
const FAINT_INK: f64 = 0.78;
/// How far a faint line is followed from a clear one, mm.
const FAINT_REACH: f64 = 1.0;

impl Detail {
    /// Pixels per mm the lines are looked for at.
    fn line_px(self) -> f64 {
        match self {
            Self::Coarse => 6.0,
            Self::Normal => 9.0,
            Self::Fine => 12.0,
            Self::Finest => 16.0,
        }
    }
}

/// `_grown`: faint ink counts where it goes on from a clear line, `steps` pixels at most; a faint grid on its own
/// does not.
pub(crate) fn grown(sure: Vec<bool>, maybe: &[bool], width: usize, steps: usize) -> Vec<bool> {
    let height = sure.len() / width.max(1);
    let mut mask = sure;
    for _ in 0..steps {
        let at = |m: &[bool], x: isize, y: isize| {
            x >= 0 && y >= 0 && (x as usize) < width && (y as usize) < height && m[y as usize * width + x as usize]
        };
        let mut wider = vec![false; mask.len()];
        for y in 0..height as isize {
            for x in 0..width as isize {
                wider[y as usize * width + x as usize] = at(&mask, x - 1, y) || at(&mask, x, y) || at(&mask, x + 1, y);
            }
        }
        let mut next = vec![false; mask.len()];
        for y in 0..height as isize {
            for x in 0..width as isize {
                let i = y as usize * width + x as usize;
                next[i] = (at(&wider, x, y - 1) || at(&wider, x, y) || at(&wider, x, y + 1)) && maybe[i];
            }
        }
        let count = |m: &[bool]| m.iter().filter(|&&v| v).count();
        if count(&next) == count(&mask) {
            break;
        }
        mask = next;
    }
    mask
}

/// `_length`: Python's sum of the distances.
pub(crate) fn length(s: &[(f64, f64)]) -> f64 {
    sum(s.windows(2).map(|w| distance(Point::new(w[0].0, w[0].1), Point::new(w[1].0, w[1].1))))
}

/// Lines of a drawing on paper; `dark` from -50 (fewer, only the clearest) to 50 (more, the faint ones too).
pub fn lines(image: &vecscribe_imaging::Grey, detail: Detail, dark: f64, w: f64, h: f64) -> Vec<Stroke> {
    let per_mm = detail.line_px();
    let small = resized(image, w, h, per_mm).gaussian_blur(0.7);
    // the paper: what is left when thin dark lines are painted over with what is around them
    let reach = ((per_mm * 1.5) as usize).max(3) | 1;
    let paper = small.max_filter(reach).gaussian_blur((per_mm * 2.5) as f32);
    let ratio: Vec<f64> = small
        .pixels()
        .iter()
        .zip(paper.pixels())
        .map(|(&s, &p)| {
            let p = f64::from(p);
            f64::from(s) / if p < 1.0 { 1.0 } else { p }
        })
        .collect();
    let shift = dark / 50.0 * 0.12;
    let sure = ratio.iter().map(|&r| r < INK + shift).collect();
    let maybe: Vec<bool> = ratio.iter().map(|&r| r < FAINT_INK + shift).collect();
    let mask = grown(sure, &maybe, small.width(), (FAINT_REACH * per_mm) as usize);
    if !mask.contains(&true) {
        return Vec::new();
    }
    let traced = Mask::new(small.width(), small.height(), mask).centerlines(Tracing::default());
    traced
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.into_iter().map(|(x, y)| ((x + 0.5) / per_mm, (y + 0.5) / per_mm)).collect::<Stroke>())
        .filter(|s| s.len() == 1 || length(s) > 0.4)
        .collect()
}
