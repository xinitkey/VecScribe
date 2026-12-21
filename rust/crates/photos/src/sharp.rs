//! Lines darker than both their sides, in three sizes at once, so that an eyelid is found as well as a fold of a coat:
//! what the finest drawing (`even`) draws along.

use std::collections::HashSet;

use vecscribe_geometry::python::{cos_sin, hypot, round_to};
use vecscribe_imaging::{Mask, Tracing};

use crate::lines::length;
use crate::portrait::{ANGLE, Plane, blur, gradient, guided, radians, shared, spots, zip};
use crate::{Stroke, steady};

/// The line of a pen, mm, and the pixels it is worked out with.
pub(crate) const PEN: f64 = 0.42;
const PX: f64 = 10.0;
const MOST_PX: f64 = 5_000_000.0;
/// The sizes of the features: a line is darker than both its sides at the first blur against the second, mm; and how
/// much darker it has to be.
const SIZES: [(f64, f64, f64); 3] = [(0.12, 0.28, 0.016), (0.20, 0.44, 0.015), (0.38, 0.85, 0.018)];
/// Shorter features are left to the tones, mm; and those that are not at least so long times so clear.
const LEAST_LINE: f64 = 1.4;
const LEAST_SEEN: f64 = 3.6;
/// What stands out is told by what is around it, so far, mm.
const AROUND: f64 = 3.0;

/// `blur` for the wide ones, whose result has nothing small in it: worked out on a smaller picture.
pub(crate) fn soft(a: &Plane, sigma: f64) -> Plane {
    let f = ((sigma / 3.0) as usize).min(8);
    if f < 2 || a.width < 8 * f || a.height < 8 * f {
        return blur(a, sigma);
    }
    let (width, height) = (a.width.div_ceil(f), a.height.div_ceil(f));
    let small = shared(width * height, |k| {
        let (x0, y0) = (k % width * f, k / width * f);
        let (x1, y1) = ((x0 + f).min(a.width), (y0 + f).min(a.height));
        let sum: f64 = (y0..y1).map(|y| a.v[y * a.width + x0..y * a.width + x1].iter().sum::<f64>()).sum();
        sum / ((x1 - x0) * (y1 - y0)) as f64
    });
    let small = blur(&Plane { width, height, v: small }, sigma / f as f64);
    // between the middles of the four nearest
    let place = |k: usize, n: usize| {
        let c = ((k as f64 + 0.5) / f as f64 - 0.5).clamp(0.0, (n - 1) as f64);
        let first = c as usize;
        (first, (first + 1).min(n - 1), c - first as f64)
    };
    let columns: Vec<(usize, usize, f64)> = (0..a.width).map(|x| place(x, width)).collect();
    a.with(shared(a.v.len(), |i| {
        let (y0, y1, fy) = place(i / a.width, height);
        let (x0, x1, fx) = columns[i % a.width];
        let row = |y: usize| small.v[y * width + x0] * (1.0 - fx) + small.v[y * width + x1] * fx;
        row(y0) * (1.0 - fy) + row(y1) * fy
    }))
}

/// The way of the strokes: along the edges beside them, towards `ANGLE` elsewhere.
fn flow([xx, yy, xy]: &[Plane; 3], px: f64, reach: f64, pull: impl Fn(usize) -> f64 + Sync) -> Plane {
    let both = |p: &Plane| zip(&soft(p, px * reach), &soft(p, px * 3.0 * reach), |p, q| p + 0.25 * q);
    let (xx, yy, xy) = (both(xx), both(yy), both(xy));
    let (cos, sin) = cos_sin(radians(ANGLE));
    let (nx, ny) = (-round_to(sin, 12), round_to(cos, 12));
    xx.with(shared(xx.v.len(), |i| {
        let pull = pull(i);
        let y = 2.0 * (xy.v[i] + pull * nx * ny);
        let x = xx.v[i] + pull * nx * nx - yy.v[i] - pull * ny * ny;
        steady(0.5 * y.atan2(x) + std::f64::consts::PI / 2.0, 20)
    }))
}

/// Which way the tone changes in every place, faint edges counting nearly as much as clear ones: along x, along y and
/// both together.
pub(crate) fn slopes(v: &Plane, px: f64) -> [Plane; 3] {
    let calm = blur(&guided(v, px * 0.45, 0.0015), px * 0.25);
    let (gy, gx) = gradient(&calm);
    let strength = zip(&gx, &gy, |x, y| x * x + y * y);
    let weight = zip(&strength, &soft(&strength, px * 4.0), |s, b| 1.0 / (s + 0.7 * b + 1e-6));
    let weighed = |a: &Plane, b: &Plane| zip(&zip(a, b, |a, b| a * b), &weight, |p, w| p * w);
    [weighed(&gx, &gx), weighed(&gy, &gy), weighed(&gx, &gy)]
}

/// Lines darker than both their sides, in three sizes.
pub(crate) fn features(v: &Plane, slopes: &[Plane; 3], px: f64, darker: f64) -> Vec<Stroke> {
    let (width, height) = (v.width, v.height);
    let shade = soft(v, px * 1.2);
    let more = std::hint::black_box(2.0_f64).powf(-darker / 25.0);
    let mut clear = vec![0.0_f64; v.v.len()]; // so many times darker than it has to be
    for (inner, outer, level) in SIZES {
        let way = flow(slopes, px, (inner * 4.0).max(0.6), |_| 0.03);
        let calm = guided(v, px * inner.max(0.2), 0.001);
        let thin = zip(&blur(&calm, px * inner), &blur(&calm, px * outer), |a, b| a - b);
        let turned: Vec<(f64, f64)> = shared(v.v.len(), |i| {
            let (c, s) = cos_sin(way.v[i]);
            (steady(c, 20), steady(s, 20))
        });
        // averaged along the flow, so that a line goes on and a speck does not count
        let steps = ((inner * 3.2 * px) as usize).clamp(4, 14);
        let along = |start: usize| {
            let mut total = 0.0;
            for side in [1.0, -1.0] {
                let (mut x, mut y) = ((start % width) as f64, (start / width) as f64);
                let (mut dx, mut dy) = (side * turned[start].0, side * turned[start].1);
                for _ in 0..steps {
                    let iy = (y as i64).clamp(0, height as i64 - 1) as usize;
                    let ix = (x as i64).clamp(0, width as i64 - 1) as usize;
                    let at = iy * width + ix;
                    total += thin.v[at];
                    let (ex, ey) = turned[at];
                    let turn = if ex * dx + ey * dy < 0.0 { -1.0 } else { 1.0 };
                    (dx, dy) = (ex * turn, ey * turn);
                    (x, y) = (x + dx, y + dy);
                }
            }
            total / (2 * steps) as f64
        };
        let line = v.with(shared(v.v.len(), |i| (-along(i)).max(0.0)));
        // a line among many like it is a texture
        let others = soft(&line, px * AROUND);
        let found: Vec<f64> = shared(v.v.len(), |i| {
            line.v[i] / (more * (level * (0.5 + 0.5 * (shade.v[i] / 0.6).clamp(0.0, 1.4)) + 1.3 * others.v[i]))
        });
        clear.iter_mut().zip(found).for_each(|(c, f)| *c = c.max(f));
    }
    let mut mask: Vec<bool> = clear.iter().map(|&c| c > 1.0).collect();
    let rim = (px as usize).max(2); // the edge of the picture is no line of it
    for (i, m) in mask.iter_mut().enumerate() {
        let (x, y) = (i % width, i / width);
        *m &= y >= rim && y + rim < height && x >= rim && x + rim < width;
    }
    if !mask.contains(&true) {
        return Vec::new();
    }
    Mask::new(width, height, mask)
        .centerlines(Tracing::default())
        .into_iter()
        .filter(|s| {
            let seen = |&(x, y): &(f64, f64)| clear[(y as usize).min(height - 1) * width + (x as usize).min(width - 1)];
            let (long, clear) = (length(s) / px, s.iter().map(seen).sum::<f64>() / s.len().max(1) as f64);
            long >= LEAST_LINE && long * clear >= LEAST_SEEN
        })
        .map(|s| s.into_iter().map(|(x, y)| ((x + 0.5) / px, (y + 0.5) / px)).collect())
        .collect()
}

/// The lines and the small dark spots, such as pupils; where a line goes through a spot, its ink is there already.
pub(crate) fn with_spots(mut lines: Vec<Stroke>, v: &Plane, px: f64) -> Vec<Stroke> {
    let cell = |x: f64, y: f64| ((x / 0.5).floor() as i64, (y / 0.5).floor() as i64);
    let mut drawn: HashSet<(i64, i64)> = HashSet::new();
    for seg in lines.iter().flat_map(|s| s.windows(2)) {
        let ((ax, ay), (bx, by)) = (seg[0], seg[1]);
        let n = (hypot(bx - ax, by - ay) / 0.25).ceil().max(1.0) as usize;
        drawn.extend((0..=n).map(|k| k as f64 / n as f64).map(|t| cell(ax + (bx - ax) * t, ay + (by - ay) * t)));
    }
    lines.extend(spots(v, px, PEN).into_iter().filter(|spot| {
        let (x, y) = cell(spot[0].0, spot[0].1); // it begins in its middle
        !(x - 1..=x + 1).any(|x| (y - 1..=y + 1).any(|y| drawn.contains(&(x, y))))
    }));
    lines
}

/// Pixels per mm: fewer for a large drawing.
pub(crate) fn resolution(w: f64, h: f64) -> f64 {
    PX.min((MOST_PX / (w * h).max(1.0)).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wide_blur_on_a_smaller_picture_is_nearly_the_same() {
        let plane = Plane { width: 200, height: 150, v: (0..30_000).map(|i| f64::from(u8::from(i % 200 > 90))).collect() };
        let (exact, quick) = (blur(&plane, 14.0), soft(&plane, 14.0));
        let worst = exact.v.iter().zip(&quick.v).map(|(a, b)| (a - b).abs()).fold(0.0, f64::max);
        assert!(worst < 0.03, "{worst}");
    }
}
