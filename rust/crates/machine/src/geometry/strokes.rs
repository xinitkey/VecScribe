//! Cleaning strokes up: simplify, order, join.
//!
//! Fewer points mean less data on a slow link, and a better order means fewer and shorter moves with the pen up.

use std::collections::HashMap;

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
    points.dedup();
    if tolerance <= 0.0 || points.len() < 3 {
        return points;
    }
    let last = points.len() - 1;
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[last] = true;
    let limit = tolerance * tolerance;
    let mut open = vec![(0, last)];
    while let Some((lo, hi)) = open.pop() {
        let mut worst = limit;
        let mut farthest = None;
        for (i, &p) in points.iter().enumerate().take(hi).skip(lo + 1) {
            let d = segment_distance_squared(p, points[lo], points[hi]);
            if d > worst {
                worst = d;
                farthest = Some(i);
            }
        }
        if let Some(i) = farthest {
            keep[i] = true;
            open.push((lo, i));
            open.push((i, hi));
        }
    }
    points.into_iter().zip(keep).filter_map(|(p, kept)| kept.then_some(p)).collect()
}

fn segment_distance_squared(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx * dx + dy * dy;
    let t = if length == 0.0 { 0.0 } else { (((p.x - a.x) * dx + (p.y - a.y) * dy) / length).clamp(0.0, 1.0) };
    let (ex, ey) = (p.x - a.x - t * dx, p.y - a.y - t * dy);
    ex * ex + ey * ey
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

/// Keeps the order, but draws a stroke backwards when that is closer.
fn flip_greedily(strokes: &[Stroke], start: Point) -> Vec<Stroke> {
    let mut at = start;
    let mut out = Vec::with_capacity(strokes.len());
    for stroke in strokes {
        let Some((&first, &last)) = ends(stroke) else { continue };
        let mut stroke = stroke.clone();
        if distance(at, last) < distance(at, first) {
            stroke.reverse();
            at = first;
        } else {
            at = last;
        }
        out.push(stroke);
    }
    out
}

/// Which way a stroke is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    Forward,
    Backward,
}

type Key = (i64, i64);

/// The ends of strokes by the square they lie in, for finding the nearest one.
struct EndGrid<'s> {
    strokes: &'s [Stroke],
    cells: HashMap<Key, Vec<(usize, Way)>>,
    low: Key,
    high: Key,
}

impl<'s> EndGrid<'s> {
    /// None for no strokes at all, or only empty ones.
    fn new(strokes: &'s [Stroke]) -> Option<Self> {
        let mut cells: HashMap<Key, Vec<(usize, Way)>> = HashMap::new();
        for (i, stroke) in strokes.iter().enumerate() {
            if let Some((&first, &last)) = ends(stroke) {
                cells.entry(key(first)).or_default().push((i, Way::Forward));
                cells.entry(key(last)).or_default().push((i, Way::Backward));
            }
        }
        let low = (cells.keys().map(|k| k.0).min()?, cells.keys().map(|k| k.1).min()?);
        let high = (cells.keys().map(|k| k.0).max()?, cells.keys().map(|k| k.1).max()?);
        Some(Self { strokes, cells, low, high })
    }

    fn remove(&mut self, index: usize) {
        let Some((&first, &last)) = ends(&self.strokes[index]) else { return };
        for (point, way) in [(first, Way::Forward), (last, Way::Backward)] {
            if let Some(cell) = self.cells.get_mut(&key(point)) {
                cell.retain(|&end| end != (index, way));
                if cell.is_empty() {
                    self.cells.remove(&key(point));
                }
            }
        }
    }

    /// The stroke whose end is nearest, and from which end it is drawn; of equal ones the first.
    fn nearest(&self, p: Point) -> Option<(usize, Way)> {
        let at = key(p);
        // a start outside the drawing must still reach its far side
        let outside = [self.low.0 - at.0, at.0 - self.high.0, self.low.1 - at.1, at.1 - self.high.1, 0];
        let reach = (self.high.0 - self.low.0).max(self.high.1 - self.low.1) + 1;
        let farthest = reach + outside.into_iter().max().unwrap_or(0);
        let mut best: Option<(f64, usize, Way)> = None;
        for ring in 0..=farthest {
            if best.is_some_and(|(d, ..)| d <= (ring - 1) as f64 * CELL) {
                break;
            }
            for cell in ring_cells(at, ring).filter_map(|k| self.cells.get(&k)) {
                for &(index, way) in cell {
                    let Some((&first, &last)) = ends(&self.strokes[index]) else { continue };
                    let d = distance(p, if way == Way::Backward { last } else { first });
                    if best.is_none_or(|b| d < b.0 || (d == b.0 && (index, way) < (b.1, b.2))) {
                        best = Some((d, index, way));
                    }
                }
            }
        }
        best.map(|(_, index, way)| (index, way))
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

fn nearest_neighbour(strokes: &[Stroke], start: Point) -> Vec<Stroke> {
    let Some(mut grid) = EndGrid::new(strokes) else { return Vec::new() };
    let mut at = start;
    let mut out = Vec::with_capacity(strokes.len());
    while let Some((index, way)) = grid.nearest(at) {
        let mut stroke = strokes[index].clone();
        if way == Way::Backward {
            stroke.reverse();
        }
        at = stroke.last().copied().unwrap_or(at);
        out.push(stroke);
        grid.remove(index);
    }
    out
}

/// Reading order for text, the nearest stroke next for drawings; empty strokes are left out.
///
/// Text written line by line looks natural, dries before the next line and survives an interruption, so it may cost
/// some travel with the pen up.
#[must_use]
pub fn order_strokes(strokes: &[Stroke], start: Point) -> Vec<Stroke> {
    let written = flip_greedily(strokes, start);
    let too_far = |p: &Point| !(p.x.abs() <= FARTHEST && p.y.abs() <= FARTHEST);
    if written.len() < 2 || strokes.iter().flatten().chain([&start]).any(too_far) {
        return written;
    }
    let nearest = nearest_neighbour(strokes, start);
    if travel_length(&written, start) <= READING_ORDER_ALLOWANCE * travel_length(&nearest, start) { written } else { nearest }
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
    let cleaned: Vec<Stroke> = strokes.iter().filter(|s| !s.is_empty()).map(|s| simplify(s, simplify_by)).collect();
    match order {
        Order::AsGiven => cleaned,
        Order::Best => {
            let ordered = order_strokes(&cleaned, Point::ORIGIN);
            if join_by > 0.0 { join_strokes(ordered, join_by) } else { ordered }
        }
    }
}
