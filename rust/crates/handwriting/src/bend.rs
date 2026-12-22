//! How far the lines of the cells are from where they should be: the lens bends straight lines a little, and paper is
//! never quite flat.

use vecscribe_imaging::Grey;

use crate::Sheet;
use crate::plane::Bend;
use crate::sheet::{CELL, STRIP, corner};

/// How far from its place a line is looked for, millimetres.
const REACH: f64 = 2.4;
/// Around the middle of a line, millimetres: what belongs to it.
const NEAR: f64 = 0.45;
/// A line takes at least so much of the light, 0 to 255.
const LEAST: f64 = 7.0;

type Xy = (f64, f64);

/// Follows the sides of the cells on a straightened sheet.
pub(crate) fn followed(dark: &Grey, px: f64, sheet: Sheet) -> Bend {
    let (mut right, mut down) = (Vec::new(), Vec::new());
    for (row, &n) in sheet.rows().iter().enumerate() {
        for column in 0..n {
            let (x, y) = corner(column, row);
            let middle = x + CELL.0 / 2.0;
            for y in [y, y + STRIP] {
                let seen = |by: f64| mean(dark, px, (x + 1.0, y + by), (x + CELL.0 - 1.0, y + by));
                down.extend(offset(seen, px).map(|by| ((middle, y), by)));
            }
            let (top, bottom) = (y + STRIP + 1.0, y + CELL.1 - 1.0);
            for x in [Some(x), (column + 1 == n).then_some(x + CELL.0)].into_iter().flatten() {
                let seen = |by: f64| mean(dark, px, (x + by, top), (x + by, bottom));
                right.extend(offset(seen, px).map(|by| ((x, (top + bottom) / 2.0), by)));
            }
        }
    }
    Bend::fitted(&right, &down)
}

/// The mean darkness along a line.
fn mean(dark: &Grey, px: f64, from: Xy, to: Xy) -> f64 {
    let steps = ((to.0 - from.0).hypot(to.1 - from.1) * px) as usize;
    let sum: f64 = (0..steps)
        .map(|i| {
            let k = (i as f64 + 0.5) / steps as f64;
            let (x, y) = (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
            f64::from(crate::plane::sample(dark, x * px, y * px))
        })
        .sum();
    sum / steps as f64
}

/// How far from its place the line is, if there is one.
fn offset(seen: impl Fn(f64) -> f64, px: f64) -> Option<f64> {
    let far = (REACH * px) as i32;
    let profile: Vec<(f64, f64)> = (-far..=far).map(|i| f64::from(i) / px).map(|by| (by, seen(by))).collect();
    let mut levels: Vec<f64> = profile.iter().map(|p| p.1).collect();
    levels.sort_by(f64::total_cmp);
    let paper = levels[levels.len() / 2];
    let (at, peak) = profile.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
    if peak - paper < LEAST {
        return None;
    }
    let line = profile.iter().filter(|p| (p.0 - at).abs() < NEAR).map(|p| (p.0, (p.1 - paper - 0.2 * (peak - paper)).max(0.0)));
    let (sum, weight) = line.fold((0.0, 0.0), |(s, w), (by, v)| (s + by * v, w + v));
    Some(sum / weight)
}
