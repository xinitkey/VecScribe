//! Cleaning strokes up: simplify, order, join.
//!
//! Fewer points mean less data on a slow link, and a better order means fewer and shorter moves with the pen up.

use super::{Point, Stroke, distance};

/// Reading order may cost so many times the travel of the shortest order found.
const READING_ORDER_ALLOWANCE: f64 = 3.0;
/// Side of the squares in which the ends of strokes are looked up, mm.
const CELL: f64 = 8.0;
/// No machine is that large; drawings beyond it keep their order, mm.
const FARTHEST: f64 = 1e6;

/// In which order strokes are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Order {
    /// Reading order for text, the nearest stroke next for drawings; touching strokes are joined.
    #[default]
    Best,
    /// As they come, none of them joined or reversed.
    AsGiven,
}

/// Leaves out points nearer to the line than the tolerance (Ramer, Douglas and Peucker); both ends stay.
#[must_use]
pub fn simplify(stroke: &[Point], tolerance: f64) -> Stroke {
    let mut points = stroke.to_vec();
    Simplifier::default().simplify(&mut points, tolerance);
    points
}

/// The lists [`simplify`] needs, kept from one stroke to the next: a sheet has hundreds of them.
#[derive(Default)]
struct Simplifier {
    keep: Vec<bool>,
    /// Ends of parts that are still to be looked at.
    open: Vec<(usize, usize)>,
}

impl Simplifier {
    fn simplify(&mut self, points: &mut Stroke, tolerance: f64) {
        points.dedup();
        if tolerance <= 0.0 || points.len() < 3 {
            return;
        }
        let last = points.len() - 1;
        self.keep.clear();
        self.keep.resize(points.len(), false);
        self.keep[0] = true;
        self.keep[last] = true;
        let limit = tolerance * tolerance;
        self.open.push((0, last));
        while let Some((lo, hi)) = self.open.pop() {
            let mut worst = limit;
            let mut farthest = None;
            let chord = Chord::new(points[lo], points[hi]);
            for (i, &p) in points[lo + 1..hi].iter().enumerate() {
                let d = chord.distance_squared(p);
                if d > worst {
                    worst = d;
                    farthest = Some(lo + 1 + i);
                }
            }
            if let Some(i) = farthest {
                self.keep[i] = true;
                // nothing lies between neighbours
                self.open.extend([(lo, i), (i, hi)].into_iter().filter(|(lo, hi)| hi - lo > 1));
            }
        }
        let mut keep = self.keep.iter();
        points.retain(|_| keep.next() == Some(&true));
    }
}

/// The straight line between two points.
struct Chord {
    from: Point,
    dx: f64,
    dy: f64,
    /// Its length, squared.
    length: f64,
}

impl Chord {
    fn new(from: Point, to: Point) -> Self {
        let (dx, dy) = (to.x - from.x, to.y - from.y);
        Self { from, dx, dy, length: dx * dx + dy * dy }
    }

    fn distance_squared(&self, p: Point) -> f64 {
        let Self { from: a, dx, dy, length } = *self;
        let t = if length == 0.0 { 0.0 } else { (((p.x - a.x) * dx + (p.y - a.y) * dy) / length).clamp(0.0, 1.0) };
        let (ex, ey) = (p.x - a.x - t * dx, p.y - a.y - t * dy);
        ex * ex + ey * ey
    }
}

/// How far the pen travels up from `start` through all strokes; empty ones count for nothing.
#[must_use]
pub fn travel_length(strokes: &[Stroke], start: Point) -> f64 {
    let mut at = start;
    let mut total = 0.0;
    for (&first, &last) in strokes.iter().filter_map(|s| ends(s)) {
        total += distance(at, first);
        at = last;
    }
    total
}

fn ends(stroke: &[Point]) -> Option<(&Point, &Point)> {
    stroke.first().zip(stroke.last())
}

/// Which way a stroke is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    Forward,
    Backward,
}

/// The strokes to draw, by their numbers, and which way each goes.
type Plan = Vec<(usize, Way)>;

/// Keeps the order, but draws a stroke backwards when that is closer; empty ones are left out. Tells the travel, too.
fn flip_greedily(strokes: &[Stroke], start: Point) -> (Plan, f64) {
    let mut at = start;
    let mut travel = 0.0;
    let mut plan = Vec::with_capacity(strokes.len());
    for (index, stroke) in strokes.iter().enumerate() {
        let Some((&first, &last)) = ends(stroke) else { continue };
        let (to_first, to_last) = (distance(at, first), distance(at, last));
        if to_last < to_first {
            plan.push((index, Way::Backward));
            travel += to_last;
            at = first;
        } else {
            plan.push((index, Way::Forward));
            travel += to_first;
            at = last;
        }
    }
    (plan, travel)
}

type Key = (i64, i64);

/// The end of a stroke from which it may be drawn.
#[derive(Debug, Clone, Copy)]
struct End {
    cell: Key,
    at: Point,
    index: usize,
    way: Way,
}

/// The ends of strokes by the square they lie in, for finding the nearest one.
struct EndGrid<'s> {
    strokes: &'s [Stroke],
    /// So many rows of so many lists, a power of two; squares farther apart than that share one.
    side: i64,
    lists: Vec<Vec<End>>,
    /// Strokes that are not taken yet.
    left: usize,
    low: Key,
    high: Key,
}

impl<'s> EndGrid<'s> {
    /// As many lists in a row as a sheet of 2 m has squares.
    const MOST: i64 = 256;

    /// None for no strokes at all, or only empty ones.
    fn new(strokes: &'s [Stroke]) -> Option<Self> {
        let both = || strokes.iter().filter_map(|s| ends(s)).flat_map(|(&first, &last)| [key(first), key(last)]);
        let low = (both().map(|k| k.0).min()?, both().map(|k| k.1).min()?);
        let high = (both().map(|k| k.0).max()?, both().map(|k| k.1).max()?);
        let side = ((high.0 - low.0).max(high.1 - low.1) + 1).min(Self::MOST).cast_unsigned().next_power_of_two().cast_signed();
        let lists = vec![Vec::new(); (side * side) as usize];
        let mut grid = Self { strokes, side, lists, left: 0, low, high };
        for (index, stroke) in strokes.iter().enumerate() {
            if let Some((&first, &last)) = ends(stroke) {
                for (at, way) in [(first, Way::Forward), (last, Way::Backward)] {
                    let cell = key(at);
                    let list = grid.list(cell);
                    grid.lists[list].push(End { cell, at, index, way });
                }
                grid.left += 1;
            }
        }
        Some(grid)
    }

    /// Where the ends of a square are kept.
    fn list(&self, (x, y): Key) -> usize {
        ((y & (self.side - 1)) * self.side + (x & (self.side - 1))) as usize
    }

    fn remove(&mut self, index: usize) {
        let Some((&first, &last)) = ends(&self.strokes[index]) else { return };
        for point in [first, last] {
            let list = self.list(key(point));
            self.lists[list].retain(|end| end.index != index);
        }
        self.left -= 1;
    }

    /// The end that is nearest, and how far it is; of equal ones the first.
    fn nearest(&self, p: Point) -> Option<(f64, End)> {
        if self.left == 0 {
            return None;
        }
        let at = key(p);
        // a start outside the drawing must still reach its far side
        let outside = [self.low.0 - at.0, at.0 - self.high.0, self.low.1 - at.1, at.1 - self.high.1, 0];
        let reach = (self.high.0 - self.low.0).max(self.high.1 - self.low.1) + 1;
        let farthest = reach + outside.into_iter().max().unwrap_or(0);
        let mut best: Option<(f64, End)> = None;
        for ring in 0..=farthest {
            if best.is_some_and(|(d, _)| d <= (ring - 1) as f64 * CELL) {
                break;
            }
            for cell in ring_cells(at, ring).filter(|k| self.holds(*k)) {
                for &end in self.lists[self.list(cell)].iter().filter(|end| end.cell == cell) {
                    let d = distance(p, end.at);
                    if best.is_none_or(|(least, b)| d < least || (d == least && (end.index, end.way) < (b.index, b.way))) {
                        best = Some((d, end));
                    }
                }
            }
        }
        best
    }

    /// Whether the square lies among those with ends in them.
    fn holds(&self, (x, y): Key) -> bool {
        (self.low.0..=self.high.0).contains(&x) && (self.low.1..=self.high.1).contains(&y)
    }
}

fn key(p: Point) -> Key {
    ((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64)
}

/// The cells of a square ring around a cell.
fn ring_cells((x, y): Key, r: i64) -> impl Iterator<Item = Key> {
    let rows = (-r..=r).flat_map(move |d| [(x + d, y - r), (x + d, y + r)]).take(if r == 0 { 1 } else { usize::MAX });
    let sides = (-r + 1..r).flat_map(move |d| [(x - r, y + d), (x + r, y + d)]);
    rows.chain(sides)
}

/// Always the nearest stroke next; none as soon as the travel is `enough`.
fn nearest_neighbour(strokes: &[Stroke], start: Point, enough: impl Fn(f64) -> bool) -> Option<Plan> {
    let mut plan = Vec::with_capacity(strokes.len());
    let mut travel = 0.0;
    if enough(travel) {
        return None;
    }
    let Some(mut grid) = EndGrid::new(strokes) else { return Some(plan) };
    let mut at = start;
    while let Some((far, end)) = grid.nearest(at) {
        travel += far;
        if enough(travel) {
            return None;
        }
        let (first, last) = ends(&strokes[end.index])?;
        at = if end.way == Way::Backward { *first } else { *last };
        plan.push((end.index, end.way));
        grid.remove(end.index);
    }
    Some(plan)
}

/// In which order, and which way, strokes are best drawn.
fn best_order(strokes: &[Stroke], start: Point) -> Plan {
    let (written, travel) = flip_greedily(strokes, start);
    let too_far = |p: &Point| !(p.x.abs() <= FARTHEST && p.y.abs() <= FARTHEST);
    if written.len() < 2 || strokes.iter().flatten().chain([&start]).any(too_far) {
        return written;
    }
    // travel only grows: for a text the search ends long before the last stroke
    nearest_neighbour(strokes, start, |nearest| travel <= READING_ORDER_ALLOWANCE * nearest).unwrap_or(written)
}

/// Reading order for text, the nearest stroke next for drawings; empty strokes are left out.
///
/// Text written line by line looks natural, dries before the next line and survives an interruption, so it may cost
/// some travel with the pen up.
#[must_use]
pub fn order_strokes(strokes: &[Stroke], start: Point) -> Vec<Stroke> {
    let in_order = best_order(strokes, start).into_iter().map(|(index, way)| drawn(strokes[index].clone(), way));
    in_order.collect()
}

fn drawn(mut stroke: Stroke, way: Way) -> Stroke {
    if way == Way::Backward {
        stroke.reverse();
    }
    stroke
}

/// Draws strokes that follow each other without lifting the pen when their ends (nearly) touch; dots stay dots.
#[must_use]
pub fn join_strokes(strokes: Vec<Stroke>, tolerance: f64) -> Vec<Stroke> {
    let mut out: Vec<Stroke> = Vec::with_capacity(strokes.len());
    for stroke in strokes {
        match (out.last_mut(), stroke.first()) {
            (Some(before), Some(&first)) if stroke.len() > 1 && before.len() > 1 => {
                let end = before[before.len() - 1];
                if distance(end, first) <= tolerance {
                    before.extend_from_slice(if first == end { &stroke[1..] } else { &stroke });
                    continue;
                }
                out.push(stroke);
            }
            _ => out.push(stroke),
        }
    }
    out
}

/// All of the cleaning up, in coordinates of the machine: ready to become a program.
#[must_use]
pub fn prepare_strokes(strokes: &[Stroke], simplify_by: f64, join_by: f64, order: Order) -> Vec<Stroke> {
    prepare(strokes.to_vec(), simplify_by, join_by, order)
}

/// [`prepare_strokes`] of strokes nobody needs any more: they are changed where they are.
pub(crate) fn prepare(mut strokes: Vec<Stroke>, simplify_by: f64, join_by: f64, order: Order) -> Vec<Stroke> {
    strokes.retain(|s| !s.is_empty());
    let mut simplifier = Simplifier::default();
    for stroke in &mut strokes {
        simplifier.simplify(stroke, simplify_by);
    }
    match order {
        Order::AsGiven => strokes,
        Order::Best => {
            let plan = best_order(&strokes, Point::ORIGIN);
            let ordered = plan.into_iter().map(|(index, way)| drawn(std::mem::take(&mut strokes[index]), way)).collect();
            if join_by > 0.0 { join_strokes(ordered, join_by) } else { ordered }
        }
    }
}
