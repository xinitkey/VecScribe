//! A point, a stroke, and the distance of two points.

/// A point in millimetres, of the sheet or of the machine.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// To the right on a sheet, along the first axis on the machine.
    pub x: f64,
    /// Down on a sheet, along the second axis on the machine.
    pub y: f64,
}

impl Point {
    /// Where the machine starts and ends.
    pub const ORIGIN: Self = Self::new(0.0, 0.0);

    /// A point of two coordinates.
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }
}

impl From<(f64, f64)> for Point {
    fn from((x, y): (f64, f64)) -> Self {
        Self { x, y }
    }
}

/// A line of points drawn with the pen down; a single point is a dot.
pub type Stroke = Vec<Point>;

/// The distance of two points, as exact as `math.dist` of Python.
///
/// `f64::hypot` is off by the last bit now and then, which is enough to draw two strokes in the other order.
#[must_use]
#[inline]
pub fn distance(p: Point, q: Point) -> f64 {
    let (a, b) = ((p.x - q.x).abs(), (p.y - q.y).abs());
    let (x, y) = if a >= b { (a, b) } else { (b, a) };
    if y == 0.0 || !x.is_finite() || !y.is_finite() {
        return x.hypot(y);
    }
    // squares must neither overflow nor vanish
    let scale = match x {
        _ if x > 1e140 => 2.0_f64.powi(-600),
        _ if x < 1e-140 => 2.0_f64.powi(600),
        _ => 1.0,
    };
    let (x, y) = (x * scale, y * scale);
    let ((xx, xe), (yy, ye)) = (square(x), square(y));
    let sum = xx + yy;
    let lost = (xx - sum) + yy; // xx >= yy, so this is what the sum left out
    let root = sum.sqrt();
    let (rr, re) = square(root);
    (root + ((sum - rr) - re + (lost + xe + ye)) / (2.0 * root)) / scale
}

/// The square, and what it lacks to the exact one (Dekker).
fn square(v: f64) -> (f64, f64) {
    const SPLIT: f64 = 134_217_729.0; // 2^27 + 1
    let t = SPLIT * v;
    let high = t - (t - v);
    let low = v - high;
    let product = v * v;
    (product, ((high * high - product) + 2.0 * high * low) + low * low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distances_are_exact_where_they_can_be() {
        for (p, q, want) in [
            ((0.0, 0.0), (3.0, 4.0), 5.0),
            ((1.0, 1.0), (1.0, 1.0), 0.0),
            ((0.0, 0.0), (0.0, -7.25), 7.25),
            ((5.0, 12.0), (0.0, 0.0), 13.0),
            ((164.292, 90.074), (0.0, 0.0), 187.36378182562393),
            ((12.843, 209.188), (0.0, 0.0), 209.58187419955954),
            ((74.576, 266.79), (0.0, 0.0), 277.0171183807961),
            ((9.495, 76.318), (0.0, 0.0), 76.90638561914088),
            ((244.448, 158.407), (0.0, 0.0), 291.286117679851),
            ((65.562, 0.982), (0.0, 0.0), 65.56935387816476),
            ((0.0, 0.0), (1.0, 1.0), std::f64::consts::SQRT_2),
            ((0.0, 0.0), (3.0 * 2.0_f64.powi(600), 4.0 * 2.0_f64.powi(600)), 5.0 * 2.0_f64.powi(600)),
            ((0.0, 0.0), (3.0 * 2.0_f64.powi(-700), 4.0 * 2.0_f64.powi(-700)), 5.0 * 2.0_f64.powi(-700)),
        ] {
            assert_eq!(distance(p.into(), q.into()), want, "{p:?} {q:?}");
        }
        assert!(distance(Point::new(f64::NAN, 0.0), Point::ORIGIN).is_nan());
    }
}
