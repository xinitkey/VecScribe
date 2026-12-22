//! Where a place on the sheet is in the photo: a flat sheet seen from anywhere, and what its bends and the lens add.

use vecscribe_geometry::in_parallel;
use vecscribe_imaging::Grey;

type Xy = (f64, f64);

/// Solves `n` linear equations given as rows of `n` factors and the right side; none when they do not decide it.
fn solved(mut rows: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let n = rows.len();
    for i in 0..n {
        let best = (i..n).max_by(|&a, &b| rows[a][i].abs().total_cmp(&rows[b][i].abs()))?;
        rows.swap(i, best);
        let pivot = rows[i].clone();
        if pivot[i].abs() < 1e-12 {
            return None;
        }
        for (j, row) in rows.iter_mut().enumerate() {
            if j != i {
                let k = row[i] / pivot[i];
                row.iter_mut().zip(&pivot).for_each(|(v, p)| *v -= k * p);
            }
        }
    }
    Some((0..n).map(|i| rows[i][n] / rows[i][i]).collect())
}

/// From millimetres on a flat sheet to pixels of the photo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Plane([f64; 8]);

impl Plane {
    /// The one that takes four places to four others.
    pub(crate) fn through(from: &[Xy; 4], to: &[Xy; 4]) -> Option<Self> {
        let rows = from.iter().zip(to).flat_map(|(&(x, y), &(u, v))| {
            [vec![x, y, 1.0, 0.0, 0.0, 0.0, -u * x, -u * y, u], vec![0.0, 0.0, 0.0, x, y, 1.0, -v * x, -v * y, v]]
        });
        Some(Self(solved(rows.collect())?.try_into().ok()?))
    }

    pub(crate) fn at(&self, (x, y): Xy) -> Xy {
        let [a, b, c, d, e, f, g, h] = self.0;
        let w = g * x + h * y + 1.0;
        ((a * x + b * y + c) / w, (d * x + e * y + f) / w)
    }

    /// The same for a photo made so many times smaller.
    pub(crate) fn smaller(&self, times: usize) -> Self {
        let k = 1.0 / times as f64;
        let [a, b, c, d, e, f, g, h] = self.0;
        Self([a * k, b * k, c * k, d * k, e * k, f * k, g, h])
    }

    /// Pixels of the photo for a millimetre around a place, the fewer of the two ways.
    pub(crate) fn scale_at(&self, (x, y): Xy) -> f64 {
        let (here, across, down) = (self.at((x, y)), self.at((x + 1.0, y)), self.at((x, y + 1.0)));
        let far = |p: Xy| (p.0 - here.0).hypot(p.1 - here.1);
        far(across).min(far(down))
    }
}

/// Terms of a polynomial of the third degree in two variables.
const TERMS: usize = 10;

fn terms((x, y): Xy, page: Xy) -> [f64; TERMS] {
    let (u, v) = (x / page.0 * 2.0 - 1.0, y / page.1 * 2.0 - 1.0);
    [1.0, u, v, u * u, u * v, v * v, u * u * u, u * u * v, u * v * v, v * v * v]
}

/// How far a place on the sheet is from where it would be if the sheet were flat and the lens true, millimetres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bend {
    /// Millimetres of the straightened sheet across and down.
    page: Xy,
    x: [f64; TERMS],
    y: [f64; TERMS],
}

/// Millimetres a line may be off before it counts for less.
const DOUBT: f64 = 0.15;

impl Bend {
    /// From how far lines were seen from their places: to the right for upright lines, down for level ones.
    pub(crate) fn fitted(page: Xy, right: &[(Xy, f64)], down: &[(Xy, f64)]) -> Self {
        Self { page, x: smooth(right, page), y: smooth(down, page) }
    }

    /// A flat sheet of this size.
    pub(crate) fn none(page: Xy) -> Self {
        Self { page, x: [0.0; TERMS], y: [0.0; TERMS] }
    }

    pub(crate) fn at(&self, p: Xy) -> Xy {
        let t = terms(p, self.page);
        let sum = |k: &[f64; TERMS]| k.iter().zip(&t).map(|(k, t)| k * t).sum::<f64>();
        (sum(&self.x), sum(&self.y))
    }
}

/// The smooth surface nearest to most of the measurements: those far from it count for little. Nought when there are too
/// few.
fn smooth(seen: &[(Xy, f64)], page: Xy) -> [f64; TERMS] {
    let mut k = [0.0; TERMS];
    if seen.len() < 2 * TERMS {
        return k;
    }
    let mut weights = vec![1.0; seen.len()];
    for _ in 0..12 {
        let mut rows = vec![vec![0.0; TERMS + 1]; TERMS];
        for (&(p, value), w) in seen.iter().zip(&weights) {
            let t = terms(p, page);
            for (row, a) in rows.iter_mut().zip(t) {
                for (cell, b) in row.iter_mut().zip(t.into_iter().chain([value])) {
                    *cell += w * a * b;
                }
            }
        }
        // a little towards nought, where nothing was seen
        for (i, row) in rows.iter_mut().enumerate() {
            row[i] += 1e-3;
        }
        let Some(better) = solved(rows).and_then(|k| k.try_into().ok()) else { return k };
        k = better;
        for (&(p, value), w) in seen.iter().zip(&mut weights) {
            let off = (value - terms(p, page).iter().zip(&k).map(|(t, k)| t * k).sum::<f64>()) / DOUBT;
            *w = 1.0 / (1.0 + off * off);
        }
    }
    k
}

/// The sheet as if it lay flat under the camera, `px` pixels to the millimetre.
pub(crate) fn flattened(photo: &Grey, plane: &Plane, bend: &Bend, px: f64) -> Grey {
    /// The place in the photo is worked out for every so many pixels of a row and shared between them.
    const STEP: usize = 16;
    const ROWS: usize = 64;
    let (width, height) = ((bend.page.0 * px) as usize, (bend.page.1 * px) as usize);
    let place = |x: usize, y: usize| {
        let p = ((x as f64 + 0.5) / px, (y as f64 + 0.5) / px);
        let off = bend.at(p);
        plane.at((p.0 + off.0, p.1 + off.1))
    };
    let parts = in_parallel(height.div_ceil(ROWS), |part| {
        let mut out = Vec::with_capacity(width * ROWS);
        for y in part * ROWS..((part + 1) * ROWS).min(height) {
            let mut from = place(0, y);
            for start in (0..width).step_by(STEP) {
                let to = place(start + STEP, y);
                let step = ((to.0 - from.0) / STEP as f64, (to.1 - from.1) / STEP as f64);
                for i in 0..STEP.min(width - start) {
                    out.push(sample(photo, from.0 + step.0 * i as f64, from.1 + step.1 * i as f64));
                }
                from = to;
            }
        }
        out
    });
    Grey::new(width, height, parts.concat())
}

/// The tone at a place of a picture, between the four pixels around it; beyond the edges the edge goes on.
pub(super) fn sample(picture: &Grey, x: f64, y: f64) -> u8 {
    let (x, y) = ((x - 0.5).clamp(0.0, (picture.width() - 1) as f64), (y - 0.5).clamp(0.0, (picture.height() - 1) as f64));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(picture.width() - 1), (y0 + 1).min(picture.height() - 1));
    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
    let (upper, lower) = (picture.row(y0), picture.row(y1));
    let mix = |row: &[u8]| f32::from(row[x0]) * (1.0 - fx) + f32::from(row[x1]) * fx;
    (mix(upper) * (1.0 - fy) + mix(lower) * fy + 0.5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::MARKS;
    use crate::sheet::PAGE;

    #[test]
    fn a_plane_takes_the_marks_to_where_they_were_seen() {
        let seen = [(310.0, 150.0), (1420.0, 220.0), (1500.0, 1880.0), (190.0, 1790.0)];
        let plane = Plane::through(&MARKS, &seen).expect("four corners decide it");
        for (mark, want) in MARKS.iter().zip(seen) {
            let got = plane.at(*mark);
            assert!((got.0 - want.0).hypot(got.1 - want.1) < 1e-6, "{got:?} {want:?}");
        }
        assert!(Plane::through(&MARKS, &[(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)]).is_none(), "all in a line");
    }

    #[test]
    fn a_bend_is_found_though_some_lines_were_taken_for_others() {
        let bent = |(x, y): Xy| 1.2 * (y / PAGE.1 * std::f64::consts::PI).sin() + 0.002 * (x - 100.0);
        let places = (0..80).map(|i| (12.0 + f64::from(i % 10) * 20.0, 30.0 + f64::from(i / 10) * 30.0));
        let seen: Vec<(Xy, f64)> = places.enumerate().map(|(i, p)| (p, if i % 9 == 4 { -2.0 } else { bent(p) })).collect();
        let bend = Bend::fitted(PAGE, &seen, &[]);
        for &(p, _) in &seen {
            assert!((bend.at(p).0 - bent(p)).abs() < 0.12, "{p:?}: {} instead of {}", bend.at(p).0, bent(p));
            assert_eq!(bend.at(p).1, 0.0, "too little was seen to say anything");
        }
    }
}
