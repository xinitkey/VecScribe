//! `ruling.py`: tables of a PDF, found by the lines drawn around their cells.

use std::collections::HashMap;

use vecscribe_geometry::Point;
use vecscribe_geometry::python::{largest, max, min, smallest, sum};
use vecscribe_pictures::DrawError;
use vecscribe_text::is_space;
use vecscribe_text::model::{Align, Block, Cell, Span};
use vecscribe_text::tables::{header_rows, make_table};

use crate::pdf::Paths;

/// Where across, from, to.
type Segment = (f64, f64, f64);
/// A row and a column.
type Place = (usize, usize);

/// Mm: lines that are meant to be one.
const NEAR: f64 = 0.8;
/// Mm: a filled box that is a line.
const THIN: f64 = 0.9;
/// Mm.
const MIN_LENGTH: f64 = 1.5;
const MAX_PAIRS: usize = 3_000_000;
/// Of the page in one cell: a frame around the page.
const PAGE_PART: f64 = 0.55;

/// Takes what is drawn on a page, like a sheet, and keeps the straight lines.
#[derive(Debug, Default)]
pub(crate) struct Lines {
    /// y, x0, x1.
    across: Vec<Segment>,
    /// x, y0, y1.
    down: Vec<Segment>,
}

impl Lines {
    fn add_line(&mut self, points: &[Point]) {
        for pair in points.windows(2) {
            let (Point { x: x0, y: y0 }, Point { x: x1, y: y1 }) = (pair[0], pair[1]);
            if (y1 - y0).abs() < 0.3 && (x1 - x0).abs() > MIN_LENGTH {
                self.across.push(((y0 + y1) / 2.0, min(x0, x1), max(x0, x1)));
            } else if (x1 - x0).abs() < 0.3 && (y1 - y0).abs() > MIN_LENGTH {
                self.down.push(((x0 + x1) / 2.0, min(y0, y1), max(y0, y1)));
            }
        }
    }
}

impl Paths for Lines {
    fn line(&mut self, points: Vec<Point>, _weight: f64, _dashes: Vec<f64>, _start: f64) -> Result<(), DrawError> {
        self.add_line(&points);
        Ok(())
    }

    fn fill(&mut self, loops: Vec<Vec<Point>>, _weight: f64) -> Result<(), DrawError> {
        for lp in &loops {
            let xs = || lp.iter().map(|p| p.x);
            let ys = || lp.iter().map(|p| p.y);
            let (Some(x0), Some(x1), Some(y0), Some(y1)) = (smallest(xs()), largest(xs()), smallest(ys()), largest(ys())) else {
                continue;
            };
            if y1 - y0 < THIN {
                let y = (y0 + y1) / 2.0;
                self.add_line(&[Point::new(x0, y), Point::new(x1, y)]);
            } else if x1 - x0 < THIN {
                let x = (x0 + x1) / 2.0;
                self.add_line(&[Point::new(x, y0), Point::new(x, y1)]);
            }
        }
        Ok(())
    }
}

/// A table: where its lines are, and its cells.
#[derive(Debug, Clone)]
pub(crate) struct Grid {
    /// Of its columns' edges, mm from the left.
    xs: Vec<f64>,
    /// Of its rows' edges, mm from the top.
    pub(crate) ys: Vec<f64>,
    /// Of every place that begins a cell: rows down, columns across.
    cells: Vec<Option<(usize, usize)>>,
    /// The place that begins the cell of a place.
    owner: Vec<Place>,
    /// What stands in the cell that begins at a place.
    texts: Vec<String>,
    /// From where to where it stands.
    reach: Vec<Option<(f64, f64)>>,
}

impl Grid {
    fn columns(&self) -> usize {
        self.xs.len() - 1
    }

    fn at(&self, (r, c): Place) -> usize {
        r * self.columns() + c
    }

    /// The cell a point is in.
    pub(crate) fn find(&self, x: f64, y: f64) -> Option<Place> {
        let (first, last) = (self.xs[0], self.xs[self.xs.len() - 1]);
        let (top, bottom) = (self.ys[0], self.ys[self.ys.len() - 1]);
        if !(first <= x && x <= last && top <= y && y <= bottom) {
            return None;
        }
        let c = (0..self.xs.len() - 1).find(|&i| x <= self.xs[i + 1])?;
        let r = (0..self.ys.len() - 1).find(|&i| y <= self.ys[i + 1])?;
        Some(self.owner[self.at((r, c))])
    }

    /// Adds a letter to a cell.
    pub(crate) fn put(&mut self, place: Place, text: &str, x0: f64, x1: f64) {
        let i = self.at(place);
        self.texts[i].push_str(text);
        let (a, b) = self.reach[i].unwrap_or((x0, x1));
        self.reach[i] = Some((min(a, x0), max(b, x1)));
    }

    /// Adds what stands between letters, a space or nothing.
    pub(crate) fn push(&mut self, place: Place, text: &str) {
        let i = self.at(place);
        self.texts[i].push_str(text);
    }

    /// Cells with something written in them.
    pub(crate) fn filled(&self) -> usize {
        self.texts.iter().filter(|text| text.chars().any(|c| !is_space(c))).count()
    }

    pub(crate) fn block(&self) -> Block {
        let mut rows: Vec<Vec<Option<Cell>>> = Vec::new();
        for r in 0..self.ys.len() - 1 {
            let mut row = Vec::new();
            for c in 0..self.columns() {
                let Some((down, across)) = self.cells[self.at((r, c))] else {
                    row.push(None);
                    continue;
                };
                let text = self.texts[self.at((r, c))].split(is_space).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
                let spans = if text.is_empty() { Vec::new() } else { vec![Span::new(text)] };
                row.push(Some(Cell { spans, align: self.align(r, c, across), across, down }));
            }
            rows.push(row);
        }
        let texts: Vec<Vec<String>> =
            rows.iter().map(|row| row.iter().map(|cell| cell.as_ref().map(Cell::text).unwrap_or_default()).collect()).collect();
        let header = header_rows(&texts);
        make_table(rows, header, &[], &[])
    }

    fn align(&self, r: usize, c: usize, across: usize) -> Align {
        let Some((from, to)) = self.reach[self.at((r, c))] else { return Align::Left };
        let width = self.xs[c + across] - self.xs[c];
        let (left, right) = (from - self.xs[c], self.xs[c + across] - to);
        if (left - right).abs() < max(1.5, 0.12 * width) && left > 3.0 {
            return Align::Center;
        }
        if right < 0.4 * left && left > 4.0 { Align::Right } else { Align::Left }
    }
}

/// The tables the lines of a page make, from the top.
pub(crate) fn grids(lines: &Lines, page_area: f64) -> Vec<Grid> {
    if lines.across.len().saturating_mul(lines.down.len()) > MAX_PAIRS {
        return Vec::new();
    }
    let mut out: Vec<Grid> = connected(lines).into_iter().filter_map(|(h, v)| grid(&h, &v, page_area)).collect();
    out.sort_by(|a, b| a.ys[0].partial_cmp(&b.ys[0]).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Groups of lines that touch each other: those across, those down.
fn connected(lines: &Lines) -> Vec<(Vec<Segment>, Vec<Segment>)> {
    let (h, v) = (&lines.across, &lines.down);
    let mut parent: Vec<usize> = (0..h.len() + v.len()).collect();
    let root = |parent: &mut Vec<usize>, mut i: usize| {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    };
    for (i, &(y, x0, x1)) in h.iter().enumerate() {
        for (j, &(x, y0, y1)) in v.iter().enumerate() {
            if x0 - NEAR <= x && x <= x1 + NEAR && y0 - NEAR <= y && y <= y1 + NEAR {
                // `parent[root(i)] = root(len(h) + j)`: the value first
                let to = root(&mut parent, h.len() + j);
                let from = root(&mut parent, i);
                parent[from] = to;
            }
        }
    }
    // in the order their first lines come, those across first
    let mut keys: HashMap<usize, usize> = HashMap::new();
    let mut groups: Vec<(Vec<Segment>, Vec<Segment>)> = Vec::new();
    for i in 0..h.len() + v.len() {
        let key = root(&mut parent, i);
        let at = *keys.entry(key).or_insert_with(|| {
            groups.push((Vec::new(), Vec::new()));
            groups.len() - 1
        });
        if i < h.len() {
            groups[at].0.push(h[i]);
        } else {
            groups[at].1.push(v[i - h.len()]);
        }
    }
    groups.retain(|(h, v)| !h.is_empty() && !v.is_empty());
    groups
}

/// Values nearer than [`NEAR`] to the one before, as their mean.
fn clusters(mut values: Vec<f64>) -> Vec<f64> {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<Vec<f64>> = Vec::new();
    for v in values {
        match out.last_mut() {
            Some(last) if v - last[last.len() - 1] < NEAR => last.push(v),
            _ => out.push(vec![v]),
        }
    }
    out.into_iter().map(|g| sum(g.iter().copied()) / g.len() as f64).collect()
}

/// Most of the way from a to b is drawn.
fn covered(segments: &[Segment], at: f64, a: f64, b: f64) -> bool {
    let mut parts: Vec<(f64, f64)> =
        segments.iter().filter(|s| (s.0 - at).abs() < NEAR && s.1 < b && s.2 > a).map(|s| (max(a, s.1), min(b, s.2))).collect();
    parts.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    let (mut drawn, mut end) = (0.0, a);
    for (p, q) in parts {
        drawn += max(0.0, q - max(p, end));
        end = max(end, q);
    }
    drawn > 0.7 * (b - a)
}

fn grid(h: &[Segment], v: &[Segment], page_area: f64) -> Option<Grid> {
    let ends = |segments: &[Segment]| Some((smallest(segments.iter().map(|s| s.1))?, largest(segments.iter().map(|s| s.2))?));
    let ((left, right), (top, bottom)) = (ends(h)?, ends(v)?);
    let xs = clusters(v.iter().map(|s| s.0).chain([left, right]).collect());
    let ys = clusters(h.iter().map(|s| s.0).chain([top, bottom]).collect());
    let (rows, columns) = (ys.len().checked_sub(1)?, xs.len().checked_sub(1)?);
    if rows < 1 || columns < 1 || rows * columns < 2 || rows * columns > 5000 {
        return None;
    }
    let at = |(r, c): Place| r * columns + c;
    let mut parent: Vec<Place> = (0..rows).flat_map(|r| (0..columns).map(move |c| (r, c))).collect();
    let root = |parent: &[Place], mut p: Place| {
        while parent[at(p)] != p {
            p = parent[at(p)];
        }
        p
    };
    let join = |parent: &mut Vec<Place>, a: Place, b: Place| {
        let (a, b) = (root(parent, a), root(parent, b));
        parent[at(a.max(b))] = a.min(b);
    };
    for r in 0..rows {
        for c in 0..columns {
            if c + 1 < columns && !covered(v, xs[c + 1], ys[r], ys[r + 1]) {
                join(&mut parent, (r, c), (r, c + 1));
            }
            if r + 1 < rows && !covered(h, ys[r + 1], xs[c], xs[c + 1]) {
                join(&mut parent, (r, c), (r + 1, c));
            }
        }
    }
    let mut keys: HashMap<Place, usize> = HashMap::new();
    let mut groups: Vec<Vec<Place>> = Vec::new();
    for r in 0..rows {
        for c in 0..columns {
            let key = root(&parent, (r, c));
            let i = *keys.entry(key).or_insert_with(|| {
                groups.push(Vec::new());
                groups.len() - 1
            });
            groups[i].push((r, c));
        }
    }
    let mut cells = vec![None; rows * columns];
    let mut owner: Vec<Place> = (0..rows).flat_map(|r| (0..columns).map(move |c| (r, c))).collect();
    let mut count = 0;
    for places in &groups {
        let r0 = places.iter().map(|p| p.0).min().unwrap_or(0);
        let c0 = places.iter().map(|p| p.1).min().unwrap_or(0);
        let down = places.iter().map(|p| p.0).max().unwrap_or(0) - r0 + 1;
        let across = places.iter().map(|p| p.1).max().unwrap_or(0) - c0 + 1;
        if down * across == places.len() {
            if (xs[c0 + across] - xs[c0]) * (ys[r0 + down] - ys[r0]) > PAGE_PART * page_area {
                return None;
            }
            cells[at((r0, c0))] = Some((down, across));
            count += 1;
            for &p in places {
                owner[at(p)] = (r0, c0);
            }
        } else {
            for &p in places {
                cells[at(p)] = Some((1, 1));
                owner[at(p)] = p;
                count += 1;
            }
        }
    }
    (count > 1).then(|| Grid {
        texts: vec![String::new(); rows * columns],
        reach: vec![None; rows * columns],
        xs,
        ys,
        cells,
        owner,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ruled(lines: &mut Lines, xs: &[f64], ys: &[f64]) {
        for &y in ys {
            lines.add_line(&[Point::new(xs[0], y), Point::new(xs[xs.len() - 1], y)]);
        }
        for &x in xs {
            lines.add_line(&[Point::new(x, ys[0]), Point::new(x, ys[ys.len() - 1])]);
        }
    }

    #[test]
    fn a_ruled_table_is_found_with_its_cells() {
        let mut lines = Lines::default();
        ruled(&mut lines, &[20.0, 60.0, 100.0], &[30.0, 40.0, 50.0, 60.0]);
        let mut found = grids(&lines, 210.0 * 297.0);
        assert_eq!(found.len(), 1);
        let grid = &mut found[0];
        assert_eq!((grid.xs.clone(), grid.ys.clone()), (vec![20.0, 60.0, 100.0], vec![30.0, 40.0, 50.0, 60.0]));
        assert_eq!(grid.find(30.0, 35.0), Some((0, 0)));
        assert_eq!(grid.find(70.0, 55.0), Some((2, 1)));
        assert_eq!(grid.find(10.0, 55.0), None);
        for (place, text, x0) in [((0, 0), "Name", 22.0), ((0, 1), "Price", 62.0), ((1, 0), "Tea", 22.0), ((1, 1), "12", 95.0)] {
            grid.put(place, text, x0, x0 + 3.0);
        }
        assert_eq!(grid.filled(), 4);
        let block = grid.block();
        let vecscribe_text::model::Kind::Table(table) = &block.kind else { panic!("a table") };
        assert_eq!(table.header, 1);
        assert_eq!(table.rows[1][1].as_ref().map(|c| c.align), Some(Align::Right));
        assert_eq!(table.rows[2][0].as_ref().map(Cell::text), Some(String::new()));
    }

    #[test]
    fn a_frame_around_the_page_is_no_table_and_cells_without_a_line_between_are_one() {
        let mut frame = Lines::default();
        ruled(&mut frame, &[10.0, 200.0], &[10.0, 250.0, 287.0]);
        assert!(grids(&frame, 210.0 * 297.0).is_empty());
        let mut lines = Lines::default();
        ruled(&mut lines, &[20.0, 100.0], &[30.0, 40.0, 50.0]);
        lines.add_line(&[Point::new(60.0, 40.0), Point::new(60.0, 50.0)]);
        let found = grids(&lines, 210.0 * 297.0);
        assert_eq!(found[0].cells, vec![Some((1, 2)), None, Some((1, 1)), Some((1, 1))]);
    }

    #[test]
    fn thin_filled_boxes_are_lines() {
        let mut lines = Lines::default();
        let square = |x0: f64, y0: f64, x1: f64, y1: f64| {
            vec![Point::new(x0, y0), Point::new(x1, y0), Point::new(x1, y1), Point::new(x0, y1), Point::new(x0, y0)]
        };
        lines.fill(vec![square(10.0, 20.0, 80.0, 20.5), square(10.0, 10.0, 10.5, 50.0), square(0.0, 0.0, 5.0, 5.0)], 0.0).ok();
        assert_eq!(lines.across, vec![(20.25, 10.0, 80.0)]);
        assert_eq!(lines.down, vec![(10.25, 10.0, 50.0)]);
    }
}
