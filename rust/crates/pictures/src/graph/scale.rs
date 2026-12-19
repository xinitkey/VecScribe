//! Ranges nobody gave, and the ticks on the axes.

use std::f64::consts::PI;

use vecscribe_geometry::python::{max, min};

use super::read::{Curve, Graph, Kind, Range};
use crate::numpy::{linspace, percentile};

/// Values of a curve that is not a function of x.
pub(crate) fn along(curve: &Curve, t: Range) -> (Vec<f64>, Vec<f64>) {
    if curve.kind == Kind::Parametric
        && let (Some(x), Some(y)) = (&curve.x, &curve.y)
    {
        let ts = linspace(t.lo, t.hi, 801);
        return (x.values(&ts), y.values(&ts));
    }
    (curve.points.iter().map(|p| p.0).collect(), curve.points.iter().map(|p| p.1).collect())
}

fn finite(values: impl IntoIterator<Item = f64>) -> Vec<f64> {
    values.into_iter().filter(|v| v.is_finite() && v.abs() < 1e9).collect()
}

fn lowest(values: &[f64]) -> f64 {
    values.iter().copied().fold(f64::INFINITY, f64::min)
}

fn highest(values: &[f64]) -> f64 {
    values.iter().copied().fold(f64::NEG_INFINITY, f64::max)
}

pub(crate) fn x_range(g: &Graph) -> Range {
    if let Some(x) = g.x {
        return x;
    }
    let mut found = Vec::new();
    for c in g.curves.iter().filter(|c| matches!(c.kind, Kind::Parametric | Kind::Points | Kind::Line)) {
        found.extend(along(c, g.t).0);
    }
    for c in g.curves.iter().filter(|c| c.kind == Kind::Vertical) {
        found.extend(c.x.as_ref().map(|x| x.at(0.0)));
    }
    let mut found = finite(found);
    if g.curves.iter().any(|c| matches!(c.kind, Kind::Function | Kind::Vertical)) {
        if found.is_empty() || lowest(&found) >= -5.0 && highest(&found) <= 5.0 {
            return Range::new(-5.0, 5.0);
        }
        found.extend([-5.0, 5.0]);
    }
    if found.is_empty() { Range::new(-5.0, 5.0) } else { around(lowest(&found), highest(&found)) }
}

/// `shape`: height to width, for equal scales.
pub(crate) fn y_range(g: &Graph, x: Range, shape: f64) -> Range {
    if let Some(y) = g.y {
        return y;
    }
    let (mut lows, mut highs) = (Vec::new(), Vec::new());
    for c in &g.curves {
        let (lo, hi) = if c.kind == Kind::Function {
            let Some(y) = &c.y else { continue };
            let xs: Vec<f64> = (0..1000).map(|k| x.lo + (x.hi - x.lo) * (f64::from(k) + 0.5) / 1000.0).collect();
            let mut values = finite(y.values(&xs));
            if values.is_empty() {
                continue;
            }
            values.sort_by(f64::total_cmp);
            let [q5, q10, q90, q95] = [5.0, 10.0, 90.0, 95.0].map(|q| percentile(&values, q));
            let (mut lo, mut hi) = (values[0], values[values.len() - 1]);
            if q95 > q5 {
                // a pole would leave nothing of the rest
                if hi > q95 + 2.5 * (q95 - q5) {
                    hi = q90 + 0.6 * (q90 - q10);
                }
                if lo < q5 - 2.5 * (q95 - q5) {
                    lo = q10 - 0.6 * (q90 - q10);
                }
            }
            (lo, hi)
        } else {
            let values = finite(along(c, g.t).1);
            if values.is_empty() {
                continue;
            }
            (lowest(&values), highest(&values))
        };
        lows.push(lo);
        highs.push(hi);
    }
    if lows.is_empty() {
        return Range::new(-5.0, 5.0);
    }
    let lo = lows.iter().copied().reduce(min).unwrap_or(-5.0);
    let hi = highs.iter().copied().reduce(max).unwrap_or(5.0);
    let mut r = around(lo, hi);
    let most = shape * (x.hi - x.lo);
    if g.equal && r.hi - r.lo > most && g.curves.iter().any(|c| c.kind == Kind::Function) {
        let k = most / (r.hi - r.lo);
        r = if r.lo <= 0.0 && 0.0 <= r.hi { Range::new(r.lo * k, r.hi * k) } else { Range::new(r.lo, r.lo + most) };
    }
    r
}

/// Round numbers a little outside; from zero on if that is not far away.
fn around(mut lo: f64, mut hi: f64) -> Range {
    if hi - lo < 1e-9 * max(max(1.0, lo.abs()), hi.abs()) {
        (lo, hi) = (lo - max(1.0, lo.abs() / 2.0), hi + max(1.0, hi.abs() / 2.0));
    }
    if 0.0 < lo && lo <= hi / 2.0 {
        lo = 0.0;
    }
    if lo / 2.0 <= hi && hi < 0.0 {
        hi = 0.0;
    }
    let (air, step) = (0.05 * (hi - lo), round_up((hi - lo) / 25.0));
    Range::new(
        if lo == 0.0 { 0.0 } else { ((lo - air) / step).floor() * step },
        if hi == 0.0 { 0.0 } else { ((hi + air) / step).ceil() * step },
    )
}

/// 1, 2 or 5 and noughts.
fn round_up(value: f64) -> f64 {
    let power = 10f64.powf(value.log10().floor());
    [1.0, 2.0, 5.0, 10.0].into_iter().map(|k| k * power).find(|&v| v >= value * (1.0 - 1e-9)).unwrap_or(10.0 * power)
}

/// Where the ticks of an axis are and what they say.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Ticks {
    pub(crate) values: Vec<f64>,
    pub(crate) labels: Vec<String>,
    /// The labels are in units of 10 to this power.
    pub(crate) power: i32,
}

/// Steps in parts of pi: 1/6, 1/4, 1/2, then 1, 2, 5, 10 ...
fn pi_steps() -> Vec<(i64, i64)> {
    let mut out = vec![(1, 6), (1, 4), (1, 2)];
    for n in 0..12 {
        for k in [1, 2, 5] {
            out.push((k * 10_i64.pow(n), 1));
        }
    }
    out
}

/// As many as there is room for; `room`: how far apart they have to be for their labels, mm.
pub(crate) fn ticks(r: Range, length: f64, comma: bool, room: &mut dyn FnMut(&[String]) -> f64) -> Ticks {
    let least = (r.hi - r.lo) / length * 4.0; // 4 mm
    let numbers = |step: f64| {
        let first = (r.lo / step - 1e-6).ceil() as i64;
        let last = (r.hi / step + 1e-6).floor() as i64;
        first..=last
    };
    let mut out = Ticks::default();
    let mut fits = |found: Ticks, step: f64, out: &mut Ticks| {
        let enough = step * length / (r.hi - r.lo) >= room(&found.labels);
        *out = found;
        enough
    };
    if r.pi {
        for (num, den) in pi_steps() {
            let step = num as f64 / den as f64 * PI;
            if step >= least {
                let values = numbers(step).map(|k| k as f64 * step).collect();
                let labels = numbers(step).map(|k| parts_of_pi(k * num, den)).collect();
                if fits(Ticks { values, labels, power: 0 }, step, &mut out) {
                    break;
                }
            }
        }
        return out;
    }
    let largest = max(r.lo.abs(), r.hi.abs());
    let power = if largest >= 1e5 || largest < 1e-2 { largest.log10().floor() as i32 } else { 0 };
    let mut step = round_up(least);
    for _ in 0..40 {
        let shown = step / 10f64.powf(f64::from(power));
        let decimals = (-(shown.log10() + 1e-6).floor()).max(0.0) as usize;
        let labels = numbers(step)
            .map(|k| {
                let mut s = format!("{:.*}", decimals, k as f64 * shown);
                if decimals > 0 {
                    s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
                }
                let zero = s.is_empty() || s.parse::<f64>().is_ok_and(|v| v == 0.0);
                let s = if zero { "0".to_owned() } else { s };
                if comma { s.replace('.', ",") } else { s }
            })
            .collect();
        let values = numbers(step).map(|k| k as f64 * step).collect();
        if fits(Ticks { values, labels, power }, step, &mut out) {
            break;
        }
        step = round_up(step * 1.5);
    }
    out
}

fn gcd(a: i64, b: i64) -> i64 {
    if b == 0 { a.abs() } else { gcd(b, a % b) }
}

fn parts_of_pi(num: i64, den: i64) -> String {
    if num == 0 {
        return "0".to_owned();
    }
    let g = gcd(num, den);
    let (num, den) = (num / g, den / g);
    let top = if num.abs() == 1 { "π".to_owned() } else { format!("{}π", num.abs()) };
    let sign = if num < 0 { "-" } else { "" };
    let below = if den > 1 { format!("/{den}") } else { String::new() };
    format!("{sign}{top}{below}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_and_ranges() {
        assert_eq!([round_up(0.3), round_up(1.0), round_up(1.01), round_up(7.0)], [0.5, 1.0, 2.0, 10.0]);
        assert_eq!(around(-4.2, 9.7), Range::new(-5.0, 11.0));
        assert_eq!(around(3.0, 3.0), Range::new(0.0, 4.800000000000001));
        assert_eq!([parts_of_pi(0, 1), parts_of_pi(-3, 6), parts_of_pi(4, 2), parts_of_pi(1, 4)], ["0", "-π/2", "2π", "π/4"]);
    }
}
