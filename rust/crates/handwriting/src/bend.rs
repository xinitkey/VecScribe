//! How far the lines of the cells are from where they should be: the lens bends straight lines a little, and paper is
//! never quite flat.

use vecscribe_imaging::Grey;

use crate::Sheet;
use crate::plane::Bend;
use crate::sheet::{CELL, PAGE, STRIP, corner};
use crate::squared::{self, SQUARE, Squares};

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
                down.extend(offset(seen, px, REACH, LEAST).map(|by| ((middle, y), by)));
            }
            let (top, bottom) = (y + STRIP + 1.0, y + CELL.1 - 1.0);
            for x in [Some(x), (column + 1 == n).then_some(x + CELL.0)].into_iter().flatten() {
                let seen = |by: f64| mean(dark, px, (x + by, top), (x + by, bottom));
                right.extend(offset(seen, px, REACH, LEAST).map(|by| ((x, (top + bottom) / 2.0), by)));
            }
        }
    }
    Bend::fitted(PAGE, &right, &down)
}

/// The way of a line from one end to the other: in every row of `seen` the place it goes through, the darkest way that
/// moves no more than a place aside from row to row and begins and ends no farther than `ends` from the middle.
pub(crate) fn trail(seen: &[Vec<f64>], ends: usize) -> Vec<usize> {
    let wide = seen.first().map_or(0, Vec::len);
    let at_the_end = |i: usize| i.abs_diff(wide / 2) <= ends;
    let around = |i: usize| i.saturating_sub(1)..(i + 2).min(wide);
    let mut sums: Vec<f64> = Vec::new();
    let mut came: Vec<Vec<usize>> = Vec::with_capacity(seen.len());
    for row in seen {
        if sums.is_empty() {
            sums = (0..wide).map(|i| if at_the_end(i) { row[i] } else { f64::NEG_INFINITY }).collect();
            came.push((0..wide).collect());
            continue;
        }
        // straight on is a little better than aside
        let good = |from: usize, to: usize| sums[from] - if from == to { 0.0 } else { 0.004 };
        let from: Vec<usize> = (0..wide)
            .map(|to| around(to).reduce(|best, i| if good(i, to) > good(best, to) { i } else { best }).unwrap_or(to))
            .collect();
        sums = from.iter().enumerate().map(|(to, &i)| good(i, to) + row[to]).collect();
        came.push(from);
    }
    let last = (0..wide).filter(|&i| at_the_end(i)).max_by(|&a, &b| sums[a].total_cmp(&sums[b]));
    let mut at = last.unwrap_or(0);
    let mut way: Vec<usize> = came
        .iter()
        .rev()
        .map(|from| {
            let here = at;
            at = from.get(at).copied().unwrap_or(0);
            here
        })
        .collect();
    way.reverse();
    way
}

/// Follows the frame on a squared sheet that was straightened by its corners alone.
pub(crate) fn along_frame(dark: &Grey, px: f64, frame: Squares) -> Bend {
    /// Along the frame, millimetres.
    const PART: f64 = 6.0;
    /// How far the sides of a frame on paper that is not flat may be bowed, millimetres.
    const BOWED: f64 = 9.0;
    /// How far from the way it goes roughly its middle is looked for.
    const CLOSE: f64 = 1.2;
    let page = squared::page(frame);
    let [a, _, c, _] = squared::corners(frame);
    let (mut right, mut down) = (Vec::new(), Vec::new());
    let parts = |from: f64, to: f64| {
        let n = ((to - from) / PART).floor();
        (0..n as usize).map(move |i| from + (to - from) * (i as f64 + 0.5) / n)
    };
    // where a side goes roughly, millimetres from its place, from one end to the other
    let rough = |from: f64, to: f64, seen: &dyn Fn(f64, f64) -> f64| -> Vec<f64> {
        let steps = ((to - from) * px / 2.0) as usize;
        let far = (BOWED * px) as i32;
        let rows: Vec<Vec<f64>> = (0..steps)
            .map(|n| {
                let along = from + (to - from) * (n as f64 + 0.5) / steps as f64;
                (-far..=far).map(|by| seen(along, f64::from(by) / px) / 255.0).collect()
            })
            .collect();
        trail(&rows, px as usize).into_iter().map(|i| (i as i32 - far) as f64 / px).collect()
    };
    let near = |way: &[f64], share: f64| way[((share * way.len() as f64) as usize).min(way.len() - 1)];
    let tone = |x: f64, y: f64| f64::from(crate::plane::sample(dark, x * px, y * px));
    for x in [a.0, c.0] {
        let way = rough(a.1, c.1, &|y, by| tone(x + by, y));
        for y in parts(a.1, c.1) {
            let by = near(&way, (y - a.1) / (c.1 - a.1));
            let seen = |more: f64| mean(dark, px, (x + by + more, y - PART / 2.0), (x + by + more, y + PART / 2.0));
            right.extend(offset(seen, px, CLOSE, LEAST).map(|more| ((x, y), by + more)));
        }
    }
    for y in [a.1, c.1] {
        let way = rough(a.0, c.0, &|x, by| tone(x, y + by));
        for x in parts(a.0, c.0) {
            let by = near(&way, (x - a.0) / (c.0 - a.0));
            let seen = |more: f64| mean(dark, px, (x - PART / 2.0, y + by + more), (x + PART / 2.0, y + by + more));
            down.extend(offset(seen, px, CLOSE, LEAST).map(|more| ((x, y), by + more)));
        }
    }
    Bend::fitted(page, &right, &down)
}

/// Follows the lines of the paper itself, beginning from what the frame has shown; what the frame has shown when there
/// are none to be seen.
pub(crate) fn along_squares(dark: &Grey, px: f64, frame: Squares, bend: &Bend) -> Bend {
    /// Squares a part of a line is long.
    const PART: usize = 2;
    /// No further than to half of the next line, and lines of paper are pale.
    const NEAR_BY: f64 = 1.7;
    const PALE: f64 = 4.0;
    let (across, down) = frame;
    let middle = |i: usize| (i * PART) as f64 * SQUARE + PART as f64 * SQUARE / 2.0;
    let half = PART as f64 * SQUARE / 2.0 - 0.4;
    let origin = squared::at(0, 0);
    let (mut to_right, mut to_down) = (Vec::new(), Vec::new());
    for column in 1..across {
        for part in 0..down / PART {
            let p = (origin.0 + column as f64 * SQUARE, origin.1 + middle(part));
            let off = bend.at(p);
            let seen = |by: f64| mean(dark, px, (p.0 + off.0 + by, p.1 + off.1 - half), (p.0 + off.0 + by, p.1 + off.1 + half));
            to_right.extend(offset(seen, px, NEAR_BY, PALE).map(|by| (p, off.0 + by)));
        }
    }
    for row in 1..down {
        for part in 0..across / PART {
            let p = (origin.0 + middle(part), origin.1 + row as f64 * SQUARE);
            let off = bend.at(p);
            let seen = |by: f64| mean(dark, px, (p.0 + off.0 - half, p.1 + off.1 + by), (p.0 + off.0 + half, p.1 + off.1 + by));
            to_down.extend(offset(seen, px, NEAR_BY, PALE).map(|by| (p, off.1 + by)));
        }
    }
    let enough = |seen: usize, lines: usize, parts: usize| 2 * seen > (lines - 1) * parts;
    if !enough(to_right.len(), across, down / PART) || !enough(to_down.len(), down, across / PART) {
        return *bend;
    }
    Bend::fitted(squared::page(frame), &to_right, &to_down)
}

/// The same line, so far to its side.
pub(crate) fn across(from: Xy, to: Xy, by: f64) -> (Xy, Xy) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let side = if dx.abs() > dy.abs() { (0.0, by) } else { (by, 0.0) };
    ((from.0 + side.0, from.1 + side.1), (to.0 + side.0, to.1 + side.1))
}

/// The mean darkness along a line.
pub(crate) fn mean(dark: &Grey, px: f64, from: Xy, to: Xy) -> f64 {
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
fn offset(seen: impl Fn(f64) -> f64, px: f64, reach: f64, least: f64) -> Option<f64> {
    let far = (reach * px) as i32;
    let profile: Vec<(f64, f64)> = (-far..=far).map(|i| f64::from(i) / px).map(|by| (by, seen(by))).collect();
    let mut levels: Vec<f64> = profile.iter().map(|p| p.1).collect();
    levels.sort_by(f64::total_cmp);
    let paper = levels[levels.len() / 2];
    let (at, peak) = profile.iter().copied().max_by(|a, b| a.1.total_cmp(&b.1))?;
    if peak - paper < least {
        return None;
    }
    let line = profile.iter().filter(|p| (p.0 - at).abs() < NEAR).map(|p| (p.0, (p.1 - paper - 0.2 * (peak - paper)).max(0.0)));
    let (sum, weight) = line.fold((0.0, 0.0), |(s, w), (by, v)| (s + by * v, w + v));
    Some(sum / weight)
}
