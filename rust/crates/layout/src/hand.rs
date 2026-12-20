//! What makes writing look like a hand: no two letters alike, letters that hold together.

use std::f64::consts::PI;

use vecscribe_geometry::{Point, Stroke, distance};
use vecscribe_parts::random::PythonRandom;

/// Heights of small letters a point of a letter moves at most, about.
const BEND: f64 = 0.085;
/// Heights above the line: a bar up there ("т", "г") is not joined.
const HIGH: f64 = 0.7;
/// From the side of a letter, where a joining line may begin.
const OUT: f64 = 0.45;
/// From the side of a letter, where a joining line may end.
const IN: f64 = 0.35;

/// Heights of small letters; a narrower letter ("i") is bent as if it were so wide.
const LEAST_WIDTH: f64 = 0.4;

/// A soft change of a letter's shape: its waist, its width, its arms and tails.
#[derive(Debug, Clone, PartialEq)]
pub struct Bend(Option<Bent>);

#[derive(Debug, Clone, PartialEq)]
struct Bent {
    by_chance: [f64; 9],
    most: f64,
    width: f64,
    broad: f64,
    arms: f64,
    tails: f64,
}

/// What the bending of a point takes from its place in the letter alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Wave {
    across: f64,
    along: f64,
}

impl Wave {
    /// Of a point of a letter of this width.
    pub(crate) fn new(p: Point, width: f64) -> Self {
        let (u, v) = (p.x / width.max(LEAST_WIDTH), -p.y); // v: 0 on the line, 1 the height of a small letter
        Self { across: (2.0 * PI * u).sin(), along: (PI * v).sin() }
    }
}

impl Bend {
    /// Nine numbers of chance are used up, also when nothing is bent.
    pub fn new(random: &mut PythonRandom, width: f64, amount: f64) -> Self {
        let r: [f64; 9] = std::array::from_fn(|_| random.uniform(-1.0, 1.0));
        Self((amount > 0.0).then(|| Bent {
            by_chance: r,
            most: BEND * amount,
            width: width.max(LEAST_WIDTH),
            broad: 1.0 + 0.08 * amount * r[0],
            arms: 0.16 * amount * r[1],
            tails: 0.22 * amount * r[2],
        }))
    }

    /// Where a point of the letter goes.
    #[must_use]
    pub fn at(&self, p: Point) -> Point {
        match &self.0 {
            Some(b) => self.at_wave(p, Wave::new(p, b.width)),
            None => p,
        }
    }

    /// [`Bend::at`] of a point whose wave is known already: a sine takes longer than all the rest.
    pub(crate) fn at_wave(&self, p: Point, wave: Wave) -> Point {
        let Some(b) = &self.0 else { return p };
        let r = &b.by_chance;
        let (u, v) = (p.x / b.width, -p.y);
        let dx = b.most * (r[3] * (PI * (v + r[4])).sin() + 0.5 * r[5] * wave.across);
        let mut dy = b.most * (r[6] * (PI * (u + r[7])).sin() + 0.5 * r[8] * wave.along);
        if v > 1.0 {
            dy -= b.arms * (v - 1.0);
        } else if v < 0.0 {
            dy -= b.tails * v;
        }
        Point::new(p.x * b.broad + dx, p.y + dy)
    }
}

/// A stroke of a letter made longer, up to the next letter.
#[derive(Debug, Clone, PartialEq)]
pub struct Joined {
    /// Which stroke of the first letter it goes on with.
    pub index: usize,
    /// The longer stroke.
    pub stroke: Stroke,
}

/// Where a stroke ends, and the direction it leaves in.
#[derive(Debug, Clone, Copy)]
struct End {
    at: Point,
    to: Point,
}

/// The way from a letter to the next one, both standing on the line.
///
/// Strokes of a font have no natural direction, so both ends of each are tried. Only an end that runs out to the right
/// and one that comes in from the left are joined. A letter that has none stands alone, as in most hands.
#[must_use]
pub fn join(a: &[Stroke], b: &[Stroke], x_height: f64, line: f64) -> Option<Joined> {
    let xh = x_height;
    let right = a.iter().flatten().map(|p| p.x).reduce(f64::max)?;
    let left = b.iter().flatten().map(|p| p.x).reduce(f64::min)?;
    let outs = a.iter().enumerate().flat_map(|(i, s)| ends(s, xh).map(move |(turned, end)| (i, turned, end)));
    let outs = outs.filter_map(|(i, turned, end)| Some((i, turned, end?)));
    let outs = outs.filter(|(.., e)| !(e.at.x < right - OUT * xh || e.to.x < 0.25 || line - e.at.y > HIGH * xh));
    let mut best: Option<(f64, usize, bool, End, End)> = None;
    for (i, turned, out) in outs {
        for into in b.iter().flat_map(|s| ends(s, xh)).filter_map(|(_, end)| end) {
            if into.at.x > left + IN * xh || into.to.x > 0.35 {
                continue;
            }
            let (dx, dy) = (into.at.x - out.at.x, into.at.y - out.at.y);
            let reach = length(dx, dy);
            if !(0.02 * xh < dx && dx < 1.0 * xh && reach < 1.15 * xh && dy < 0.35 * xh) {
                continue;
            }
            let facing = (out.to.x * dx + out.to.y * dy) / reach;
            let coming = -(into.to.x * dx + into.to.y * dy) / reach;
            if facing < 0.3 || coming < -0.1 {
                continue;
            }
            let cost = reach / xh + 0.5 * (1.0 - facing) + 0.4 * (1.0 - coming) + 0.3 * (line - out.at.y).abs() / xh;
            if best.is_none_or(|b| cost < b.0) {
                best = Some((cost, i, turned, out, into));
            }
        }
    }
    let (_, index, turned, out, into) = best?;
    let mut stroke = a[index].clone();
    if turned {
        stroke.reverse();
    }
    stroke.extend(curve(out, into, xh));
    Some(Joined { index, stroke })
}

/// Points of the curve from one end to the other, without the first.
fn curve(out: End, into: End, xh: f64) -> impl Iterator<Item = Point> {
    let (p0, end) = (out.at, into.at);
    let d = length(end.x - p0.x, end.y - p0.y);
    let c0 = Point::new(p0.x + out.to.x * 0.4 * d, p0.y + out.to.y * 0.4 * d);
    let c1 = Point::new(end.x + into.to.x * 0.4 * d, end.y + into.to.y * 0.4 * d);
    let n = ((d / (0.12 * xh)) as usize).max(3);
    (1..=n).map(move |k| {
        let t = k as f64 / n as f64;
        let m = 1.0 - t;
        let cube = |v: f64| v.powf(3.0); // as Python does, which powi would not always equal
        let on = |p0: f64, c0: f64, c1: f64, end: f64| cube(m) * p0 + 3.0 * m * m * t * c0 + 3.0 * m * t * t * c1 + cube(t) * end;
        Point::new(on(p0.x, c0.x, c1.x, end.x), on(p0.y, c0.y, c1.y, end.y))
    })
}

/// Both ends of a stroke, as it is and turned; none for a dot or a ring.
fn ends(stroke: &[Point], xh: f64) -> [(bool, Option<End>); 2] {
    let (Some(&first), Some(&last)) = (stroke.first(), stroke.last()) else { return [(false, None), (true, None)] };
    if stroke.len() < 2 || distance(first, last) < 0.08 * xh {
        return [(false, None), (true, None)];
    }
    [(false, leaving(stroke.iter().rev(), xh)), (true, leaving(stroke.iter(), xh))]
}

/// The first of the points, and the direction from those after it.
fn leaving<'p>(mut backwards: impl Iterator<Item = &'p Point>, xh: f64) -> Option<End> {
    let &at = backwards.next()?;
    backwards.find_map(|&p| {
        let d = distance(p, at);
        (d > 0.12 * xh).then(|| End { at, to: Point::new((at.x - p.x) / d, (at.y - p.y) / d) })
    })
}

fn length(dx: f64, dy: f64) -> f64 {
    distance(Point::new(dx, dy), Point::ORIGIN)
}
