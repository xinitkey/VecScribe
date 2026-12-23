//! How letters look and stand in the fonts of the program: enough to tell one row of a sheet from another.

use std::sync::Arc;

use vecscribe_fonts::{FontLibrary, Typeface};
use vecscribe_geometry::{Stroke, distance};

use crate::trace::{Xy, length};

/// Spots across and down a look.
const SIDE: usize = 16;
/// Fonts that look like what people write.
const FACES: [&str; 6] = ["technical", "propis", "pangolin", "neucha", "caveat", "shantell"];
/// Where a letter ends below is known when most fonts agree about it: to so much of a small letter's height.
const AGREE: f64 = 0.25;

/// A letter as a small blurred picture, whatever its size.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Look(Vec<f32>);

impl Look {
    /// Of ink at these places, each with its weight; none when there is none.
    pub(crate) fn of(ink: &[(f64, f64, f64)]) -> Option<Self> {
        let first = ink.first()?;
        let (mut from, mut to) = ((first.0, first.1), (first.0, first.1));
        for p in ink {
            from = (from.0.min(p.0), from.1.min(p.1));
            to = (to.0.max(p.0), to.1.max(p.1));
        }
        let size = (to.0 - from.0).max(to.1 - from.1).max(1e-6);
        let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        // with room for the blur around it
        let k = (SIDE as f64 - 5.0) / size;
        let mut spots = vec![0.0_f32; SIDE * SIDE];
        for &(x, y, weight) in ink {
            let (x, y) = ((x - middle.0) * k + SIDE as f64 / 2.0 - 0.5, (y - middle.1) * k + SIDE as f64 / 2.0 - 0.5);
            let (fx, fy) = (x - x.floor(), y - y.floor());
            let (x, y) = (x.floor() as usize, y.floor() as usize);
            for (dx, dy, share) in
                [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)]
            {
                spots[(y + dy) * SIDE + x + dx] += (weight * share) as f32;
            }
        }
        let mut spots = blurred(&blurred(&spots));
        let mean = spots.iter().sum::<f32>() / spots.len() as f32;
        spots.iter_mut().for_each(|v| *v -= mean);
        let length = spots.iter().map(|v| v * v).sum::<f32>().sqrt();
        (length > 0.0).then(|| Self(spots.into_iter().map(|v| v / length).collect()))
    }

    fn of_strokes(strokes: &[Stroke]) -> Option<Self> {
        let mut ink = Vec::new();
        for s in strokes {
            ink.extend(s.first().map(|p| (p.x, p.y, 0.05)));
            for w in s.windows(2) {
                let long = distance(w[0], w[1]);
                let steps = (long / 0.04).ceil().max(1.0);
                let place = |i: f64| (w[0].x + (w[1].x - w[0].x) * i / steps, w[0].y + (w[1].y - w[0].y) * i / steps);
                ink.extend((0..steps as usize).map(|i| place(i as f64 + 0.5)).map(|(x, y)| (x, y, long / steps)));
            }
        }
        Self::of(&ink)
    }

    /// 1 for the same look, about nought for looks that have nothing in common.
    pub(crate) fn like(&self, other: &Self) -> f64 {
        f64::from(self.0.iter().zip(&other.0).map(|(a, b)| a * b).sum::<f32>())
    }
}

fn blurred(spots: &[f32]) -> Vec<f32> {
    let at = |x: isize, y: isize| {
        let inside = (0..SIDE as isize).contains(&x) && (0..SIDE as isize).contains(&y);
        if inside { spots[y as usize * SIDE + x as usize] } else { 0.0 }
    };
    let around = |i: usize| {
        let (x, y) = ((i % SIDE) as isize, (i / SIDE) as isize);
        let row = |y: isize| at(x - 1, y) + 2.0 * at(x, y) + at(x + 1, y);
        (row(y - 1) + 2.0 * row(y) + row(y + 1)) / 16.0
    };
    (0..spots.len()).map(around).collect()
}

/// What is known of a letter.
#[derive(Debug, Clone)]
pub(crate) struct Known {
    looks: Vec<Look>,
    /// Its height, in heights of a small letter.
    pub(crate) height: f64,
    /// How far below the line it ends, if it is written so by everybody.
    pub(crate) below: Option<f64>,
}

impl Known {
    /// How much a letter looks like this one.
    pub(crate) fn like(&self, look: &Look) -> f64 {
        self.looks.iter().map(|known| known.like(look)).fold(0.0, f64::max)
    }
}

/// What is known of these letters; none of those the fonts do not have.
pub(crate) fn known(letters: &[char]) -> Vec<Option<Known>> {
    let face = |id: &str| -> Typeface {
        let font: Arc<_> = FontLibrary::bundled(id).expect("the fonts of the program are whole");
        Typeface::new([font]).expect("the fonts of the program can be measured")
    };
    let mut faces = FACES.map(face);
    let mut of = |&ch: &char| {
        let shapes: Vec<Option<Vec<Stroke>>> = faces.iter_mut().map(|f| f.glyph(ch).map(|g| g.strokes.to_vec())).collect();
        let ends = |strokes: &Vec<Stroke>| {
            let ys = || strokes.iter().flatten().map(|p| p.y);
            (ys().fold(f64::INFINITY, f64::min), ys().fold(f64::NEG_INFINITY, f64::max))
        };
        let ends: Vec<(f64, f64)> = shapes.iter().flatten().map(ends).collect();
        let height = ends.iter().map(|(top, bottom)| bottom - top).sum::<f64>() / ends.len().max(1) as f64;
        let mut bottoms: Vec<f64> = ends.iter().map(|e| e.1).collect();
        bottoms.sort_by(f64::total_cmp);
        // one font may be odd
        let (first, last) = (bottoms.get(1)?, bottoms.get(bottoms.len().checked_sub(2)?)?);
        let below = (last - first < AGREE).then(|| bottoms[bottoms.len() / 2]);
        Some(Known { looks: shapes.iter().flatten().filter_map(|s| Look::of_strokes(s)).collect(), height, below })
    };
    letters.iter().map(&mut of).collect()
}

/// The lines of letters as the fonts of the program write them, y downwards; without dots.
pub(crate) fn lines_of(letters: &[char]) -> Vec<Vec<Vec<Vec<Xy>>>> {
    let mut faces = FACES.map(|id| {
        let font: Arc<_> = FontLibrary::bundled(id).expect("the fonts of the program are whole");
        Typeface::new([font]).expect("the fonts of the program can be measured")
    });
    let mut of = |&ch: &char| -> Vec<Vec<Vec<Xy>>> {
        let shapes = faces.iter_mut().filter_map(|f| f.glyph(ch).map(|g| g.strokes.to_vec()));
        shapes
            .map(|strokes| {
                let lines: Vec<Vec<Xy>> = strokes.iter().map(|s| s.iter().map(|p| (p.x, p.y)).collect()).collect();
                let longest = lines.iter().map(|l| length(l)).fold(0.0, f64::max);
                lines.into_iter().filter(|l| length(l) > 0.12 * longest).collect()
            })
            .collect()
    };
    letters.iter().map(&mut of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_letter_looks_like_itself_more_than_like_others() {
        let letters: Vec<char> = "абвгдежзиклмнопрстуфхцчшэюя".chars().collect();
        let known = known(&letters);
        // in a hand that is not one of those compared with
        let mut face = Typeface::new([FontLibrary::bundled("playpen").expect("it is there")]).expect("it can be measured");
        let mut first = 0;
        for (i, &ch) in letters.iter().enumerate() {
            let look = Look::of_strokes(&face.glyph(ch).expect("it has the letter").strokes).expect("it has ink");
            let like: Vec<f64> = known.iter().flatten().map(|k| k.like(&look)).collect();
            assert!(like[i] > 0.5, "{ch}: {}", like[i]);
            first += usize::from(like.iter().all(|&other| other <= like[i]));
        }
        assert!(first * 4 >= letters.len() * 3, "{first} of {}", letters.len());
    }

    #[test]
    fn tails_written_in_two_ways_do_not_tell_the_line() {
        let below: Vec<Option<f64>> = known(&['а', 'р', 'з']).into_iter().flatten().map(|k| k.below).collect();
        assert!(below[0].is_some_and(|b| b.abs() < 0.1), "{below:?}");
        assert!(below[1].is_none_or(|b| b > 0.3), "{below:?}");
    }
}
