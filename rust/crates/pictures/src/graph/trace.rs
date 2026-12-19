//! A curve followed inside its frame: more points where it bends, gaps where it jumps or has no values.

use vecscribe_geometry::Point;
use vecscribe_machine::geometry::simplify;

use crate::numpy::{clip, insert, maximum, minimum, nan_to_inf};

/// Mm, how far a chord may be from its curve.
const FLAT: f64 = 0.015;
/// Of the distance between points where a curve bends.
const HALVINGS: usize = 12;
/// Points of a curve.
const MAX_SAMPLES: usize = 12_000;
/// Mm between neighbouring points that may be a jump.
const JUMP: f64 = 0.3;

/// A point in mm from the frame's lower left corner; NaN: none.
pub(crate) type P = (f64, f64);

/// Parameters -> points.
pub(crate) type At<'a> = dyn Fn(&[f64]) -> Vec<P> + 'a;

fn none(p: P) -> bool {
    p.0.is_nan() || p.1.is_nan()
}

fn length(dx: f64, dy: f64) -> f64 {
    dx.hypot(dy)
}

/// The curve inside the frame, broken where it jumps or has no values.
pub(crate) fn trace(at: &At<'_>, s: Vec<f64>, w: f64, h: f64) -> Vec<Vec<Point>> {
    let mut p = at(&s);
    let mut s = s;
    for _ in 0..2 {
        (s, p) = with_ends(at, s, p);
        (s, p) = refined(at, s, p, w, h);
    }
    let (s, p) = with_ends(at, s, p);
    let (_, p) = parted(at, s, p);
    let mut out = Vec::new();
    let mut start = None;
    for (k, &q) in p.iter().enumerate().chain(std::iter::once((p.len(), &(f64::NAN, f64::NAN)))) {
        match (none(q), start) {
            (false, None) => start = Some(k),
            (true, Some(a)) => {
                out.extend(clipped(&p[a..k], w, h));
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// With the last points that have values, where a region without values begins.
fn with_ends(at: &At<'_>, s: Vec<f64>, p: Vec<P>) -> (Vec<f64>, Vec<P>) {
    let i: Vec<usize> = (0..p.len().saturating_sub(1)).filter(|&k| none(p[k + 1]) != none(p[k])).collect();
    if i.is_empty() {
        return (s, p);
    }
    let mut good: Vec<f64> = i.iter().map(|&k| if none(p[k]) { s[k + 1] } else { s[k] }).collect();
    let mut bad: Vec<f64> = i.iter().map(|&k| if none(p[k]) { s[k] } else { s[k + 1] }).collect();
    for _ in 0..60 {
        let middle: Vec<f64> = good.iter().zip(&bad).map(|(g, b)| (g + b) / 2.0).collect();
        let found = at(&middle);
        for (j, &q) in found.iter().enumerate() {
            if none(q) {
                bad[j] = middle[j];
            } else {
                good[j] = middle[j];
            }
        }
    }
    let at_good = at(&good);
    let places: Vec<usize> = i.iter().map(|k| k + 1).collect();
    (insert(&s, &places, &good), insert(&p, &places, &at_good))
}

/// With more points where the curve bends.
fn refined(at: &At<'_>, mut s: Vec<f64>, mut p: Vec<P>, w: f64, h: f64) -> (Vec<f64>, Vec<P>) {
    let mut todo = vec![true; s.len().saturating_sub(1)];
    for _ in 0..HALVINGS {
        let i: Vec<usize> = (0..todo.len()).filter(|&k| todo[k] && !none(p[k + 1]) && !none(p[k])).collect();
        if i.is_empty() {
            break;
        }
        let middle: Vec<f64> = i.iter().map(|&k| (s[k] + s[k + 1]) / 2.0).collect();
        let m = at(&middle);
        let mut split = Vec::with_capacity(i.len());
        for (j, &k) in i.iter().enumerate() {
            let (a, b, mm) = (p[k], p[k + 1], m[j]);
            let out_of = |v: [f64; 3], most: f64| v.iter().all(|&x| x < -1.0) || v.iter().all(|&x| x > most + 1.0);
            let unseen = out_of([a.0, mm.0, b.0], w) || out_of([a.1, mm.1, b.1], h);
            split.push(none(mm) || distance(mm, a, b) > FLAT && !unseen);
        }
        let k: Vec<usize> = i.iter().zip(&split).filter(|&(_, &yes)| yes).map(|(&k, _)| k).collect();
        if s.len() + k.len() > MAX_SAMPLES {
            break;
        }
        let new_s: Vec<f64> = middle.iter().zip(&split).filter(|&(_, &yes)| yes).map(|(&v, _)| v).collect();
        let new_p: Vec<P> = m.iter().zip(&split).filter(|&(_, &yes)| yes).map(|(&v, _)| v).collect();
        let places: Vec<usize> = k.iter().map(|k| k + 1).collect();
        s = insert(&s, &places, &new_s);
        p = insert(&p, &places, &new_p);
        todo = vec![false; s.len() - 1];
        for (n, &k) in k.iter().enumerate() {
            todo[k + n] = true;
            todo[k + n + 1] = true;
        }
    }
    (s, p)
}

/// From a point to a segment.
fn distance(m: P, a: P, b: P) -> f64 {
    let d = (b.0 - a.0, b.1 - a.1);
    let dot = (m.0 - a.0) * d.0 + (m.1 - a.1) * d.1;
    let along = clip(dot / maximum(d.0 * d.0 + d.1 * d.1, 1e-30), 0.0, 1.0);
    length(m.0 - a.0 - along * d.0, m.1 - a.1 - along * d.1)
}

/// With a gap wherever the curve jumps: there the points stay apart however close their parameters are.
fn parted(at: &At<'_>, s: Vec<f64>, p: Vec<P>) -> (Vec<f64>, Vec<P>) {
    let mut i: Vec<usize> =
        (0..p.len().saturating_sub(1)).filter(|&k| length(p[k + 1].0 - p[k].0, p[k + 1].1 - p[k].1) > JUMP).collect();
    let (mut a, mut b): (Vec<f64>, Vec<f64>) = (i.iter().map(|&k| s[k]).collect(), i.iter().map(|&k| s[k + 1]).collect());
    let (mut pa, mut pb): (Vec<P>, Vec<P>) = (i.iter().map(|&k| p[k]).collect(), i.iter().map(|&k| p[k + 1]).collect());
    for _ in 0..60 {
        if i.is_empty() {
            return (s, p);
        }
        let middle: Vec<f64> = a.iter().zip(&b).map(|(x, y)| (x + y) / 2.0).collect();
        let m = at(&middle);
        let mut keep = Vec::with_capacity(i.len());
        for j in 0..i.len() {
            let left = length(m[j].0 - pa[j].0, m[j].1 - pa[j].1);
            let right = length(pb[j].0 - m[j].0, pb[j].1 - m[j].1);
            if nan_to_inf(left) >= nan_to_inf(right) {
                (b[j], pb[j]) = (middle[j], m[j]);
            } else {
                (a[j], pa[j]) = (middle[j], m[j]);
            }
            let apart = length(pb[j].0 - pa[j].0, pb[j].1 - pa[j].1);
            keep.push(apart.is_nan() || apart >= JUMP / 2.0);
        }
        kept(&mut i, &keep);
        kept(&mut a, &keep);
        kept(&mut b, &keep);
        kept(&mut pa, &keep);
        kept(&mut pb, &keep);
    }
    let places: Vec<usize> = i.iter().flat_map(|&k| [k + 1; 3]).collect();
    let new_s: Vec<f64> = a.iter().zip(&b).flat_map(|(&a, &b)| [a, a, b]).collect();
    let new_p: Vec<P> = pa.iter().zip(&pb).flat_map(|(&a, &b)| [a, (f64::NAN, f64::NAN), b]).collect();
    (insert(&s, &places, &new_s), insert(&p, &places, &new_p))
}

/// Keeps the values whose flag is set.
fn kept<T>(values: &mut Vec<T>, keep: &[bool]) {
    let mut flags = keep.iter();
    values.retain(|_| flags.next().copied().unwrap_or(false));
}

/// The parts of a run of points inside the frame of `w` by `h`, simplified.
pub(crate) fn clipped(run: &[P], w: f64, h: f64) -> Vec<Vec<Point>> {
    let segments = run.len().saturating_sub(1);
    let mut enter = vec![0.0; segments];
    let mut leave = vec![1.0; segments];
    for k in 0..segments {
        let (a, d) = (run[k], (run[k + 1].0 - run[k].0, run[k + 1].1 - run[k].1));
        for (a, d, most) in [(a.0, d.0, w), (a.1, d.1, h)] {
            let (near, far) = ((0.0 - a) / d, (most - a) / d);
            let still = d == 0.0;
            let inside = a >= -1e-9 && a <= most + 1e-9;
            let (near, far) = (minimum(near, far), maximum(near, far));
            enter[k] = maximum(enter[k], if still { if inside { 0.0 } else { 2.0 } } else { near });
            leave[k] = minimum(leave[k], if still { 1.0 } else { far });
        }
    }
    let mut out: Vec<Vec<Point>> = Vec::new();
    let mut end: Option<usize> = None;
    for k in (0..segments).filter(|&k| enter[k] < leave[k]) {
        let (a, d) = (run[k], (run[k + 1].0 - run[k].0, run[k + 1].1 - run[k].1));
        let place = |t: f64| Point::new(clip(a.0 + t * d.0, 0.0, w), clip(a.1 + t * d.1, 0.0, h));
        let (p, q) = (place(enter[k]), place(leave[k]));
        if !(end == Some(k) && enter[k] == 0.0) || out.is_empty() {
            out.push(vec![p]);
        }
        if let Some(current) = out.last_mut() {
            current.push(q);
        }
        end = (leave[k] == 1.0).then_some(k + 1);
    }
    // in parts: a wild curve has thousands of points
    out.into_iter()
        .map(|line| {
            let mut kept = Vec::new();
            for n in (0..line.len().saturating_sub(1)).step_by(300) {
                let part = simplify(&line[n..(n + 301).min(line.len())], FLAT);
                kept.extend(part.into_iter().skip(usize::from(n > 0)));
            }
            kept
        })
        .collect()
}
