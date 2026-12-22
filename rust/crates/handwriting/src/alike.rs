//! How near the strokes of one letter are to those of another.

use vecscribe_geometry::{Point, Stroke, distance};

/// The straight pieces of a stroke; a dot is one without length.
fn pieces(stroke: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    let dot = (stroke.len() == 1).then(|| (stroke[0], stroke[0]));
    dot.into_iter().chain(stroke.windows(2).map(|w| (w[0], w[1])))
}

/// The distance that all but `share` of the points along some strokes are within from others.
pub(crate) fn off(from: &[Stroke], to: &[Stroke], share: f64) -> f64 {
    let mut far = Vec::new();
    for (a, b) in from.iter().flat_map(|s| pieces(s)) {
        let steps = (distance(a, b) / 0.1).ceil().max(1.0) as usize;
        for i in 0..steps {
            let k = i as f64 / steps as f64;
            far.push(nearest(Point::new(a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k), to));
        }
    }
    far.sort_by(f64::total_cmp);
    far.get(((far.len() as f64 * (1.0 - share)) as usize).min(far.len().saturating_sub(1))).copied().unwrap_or(f64::INFINITY)
}

fn nearest(p: Point, strokes: &[Stroke]) -> f64 {
    let mut best = f64::INFINITY;
    for (a, b) in strokes.iter().flat_map(|s| pieces(s)) {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let long = dx * dx + dy * dy;
        let k = if long > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
        best = best.min((p.x - a.x - k * dx).hypot(p.y - a.y - k * dy));
    }
    best
}

/// The least and the greatest x and y.
fn bounds(strokes: &[Stroke]) -> Option<(Point, Point)> {
    let mut points = strokes.iter().flatten();
    let first = *points.next()?;
    Some(
        points.fold((first, first), |(a, b), p| (Point::new(a.x.min(p.x), a.y.min(p.y)), Point::new(b.x.max(p.x), b.y.max(p.y)))),
    )
}

/// From the top of the ink to its bottom.
pub(crate) fn height(strokes: &[Stroke]) -> Option<f64> {
    bounds(strokes).map(|(a, b)| b.y - a.y)
}

/// Whether two letters are one piece of writing in two photos, or as good as one: millimetres.
pub(crate) fn same(a: &[Stroke], b: &[Stroke]) -> bool {
    /// Two photos of a letter differ by less, a hand that writes it again by more.
    const SAME: f64 = 0.3;
    let (Some((p, q)), Some((r, s))) = (bounds(a), bounds(b)) else { return false };
    if ((q.x - p.x) - (s.x - r.x)).abs() > 4.0 * SAME || ((q.y - p.y) - (s.y - r.y)).abs() > 4.0 * SAME {
        return false;
    }
    let by = Point::new((p.x + q.x - r.x - s.x) / 2.0, (p.y + q.y - r.y - s.y) / 2.0);
    let moved: Vec<Stroke> = b.iter().map(|s| s.iter().map(|p| Point::new(p.x + by.x, p.y + by.y)).collect()).collect();
    off(a, &moved, 0.05).max(off(&moved, a, 0.05)) < SAME
}
