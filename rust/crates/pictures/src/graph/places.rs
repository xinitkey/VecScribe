//! Where labels may stand: not on a curve, not on another label.

use vecscribe_geometry::Point;

use crate::numpy::{interp, linspace, maximum, minimum};

/// Mm, squares for finding room for labels.
pub(crate) const CELL: f64 = 0.5;
/// Of a square with a curve in it under a label.
const INK_COST: f64 = 8.0;
/// Of another label under a label.
const BOX_COST: f64 = 80.0;

/// Left, top, right, bottom.
pub(crate) type Box4 = [f64; 4];

/// Points along a stroke, close to each other.
pub(crate) fn dense(stroke: &[Point], step: f64) -> Vec<Point> {
    let mut along = vec![0.0];
    let mut total = 0.0;
    for pair in stroke.windows(2) {
        total += (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y);
        along.push(total);
    }
    let last = along[along.len() - 1];
    let at = linspace(0.0, last, (last / step).ceil() as usize + 1);
    let xs: Vec<f64> = stroke.iter().map(|p| p.x).collect();
    let ys: Vec<f64> = stroke.iter().map(|p| p.y).collect();
    interp(&at, &along, &xs).into_iter().zip(interp(&at, &along, &ys)).map(|(x, y)| Point::new(x, y)).collect()
}

/// Squares with a curve in them, to be counted quickly.
#[derive(Debug, Clone)]
pub(crate) struct Ink {
    rows: usize,
    columns: usize,
    cells: Vec<i64>,
    sums: Vec<i64>,
}

impl Ink {
    fn new(rows: usize, columns: usize, cells: Vec<i64>) -> Self {
        let mut sums = vec![0; (rows + 1) * (columns + 1)];
        for r in 0..rows {
            for c in 0..columns {
                let at = (r + 1) * (columns + 1) + c + 1;
                sums[at] = cells[r * columns + c] + sums[at - columns - 1] + sums[at - 1] - sums[at - columns - 2];
            }
        }
        Self { rows, columns, cells, sums }
    }

    pub(crate) fn of(strokes: &[Vec<Point>], width: f64, height: f64) -> Self {
        let (rows, columns) = ((height / CELL) as usize + 2, (width / CELL) as usize + 2);
        let mut cells = vec![0; rows * columns];
        let index = |v: f64, size: usize| {
            let i = (v / CELL) as i64; // towards nought, as numpy's astype
            let i = if i < 0 { i + size as i64 } else { i }; // numpy counts from the end
            usize::try_from(i).ok().filter(|&i| i < size)
        };
        for stroke in strokes {
            for p in dense(stroke, CELL / 2.0) {
                if let (Some(r), Some(c)) = (index(p.y, rows), index(p.x, columns)) {
                    cells[r * columns + c] = 1;
                }
            }
        }
        Self::new(rows, columns, cells)
    }

    /// All of them together, and all but one.
    pub(crate) fn sum(inks: &[Self]) -> Self {
        let (rows, columns) = inks.first().map_or((0, 0), |i| (i.rows, i.columns));
        let mut cells = vec![0; rows * columns];
        for ink in inks {
            for (cell, v) in cells.iter_mut().zip(&ink.cells) {
                *cell += v;
            }
        }
        Self::new(rows, columns, cells)
    }

    pub(crate) fn without(&self, other: &Self) -> Self {
        let cells = self.cells.iter().zip(&other.cells).map(|(a, b)| a - b).collect();
        Self::new(self.rows, self.columns, cells)
    }

    /// The squares under a box, with air around it.
    pub(crate) fn within(&self, b: Box4, air: f64) -> i64 {
        let most = [self.columns, self.rows];
        let edge = |n: usize, v: f64| {
            let far = n > 1;
            let i = ((v + if far { air } else { -air }) / CELL) as i64 + i64::from(far);
            usize::try_from(i.max(0)).unwrap_or(0).min(most[n % 2])
        };
        let (x0, y0, x1, y1) = (edge(0, b[0]), edge(1, b[1]), edge(2, b[2]), edge(3, b[3]));
        let s = |r: usize, c: usize| self.sums[r * (self.columns + 1) + c];
        s(y1, x1) - s(y0, x1) - s(y1, x0) + s(y0, x0)
    }
}

/// What labels should not run into.
#[derive(Debug, Clone)]
pub(crate) struct Places {
    width: f64,
    height: f64,
    pub(crate) ink: Ink,
    boxes: Vec<Box4>,
}

impl Places {
    pub(crate) fn new(width: f64, height: f64, curves: &[Ink]) -> Self {
        Self { width, height, ink: Ink::sum(curves), boxes: Vec::new() }
    }

    pub(crate) fn add(&mut self, boxes: impl IntoIterator<Item = Box4>) {
        self.boxes.extend(boxes);
    }

    /// How many boxes this one meets.
    pub(crate) fn met(&self, b: Box4, air_x: f64, air_y: f64) -> i64 {
        let meets =
            |o: &Box4| minimum(b[2], o[2]) - maximum(b[0], o[0]) > -air_x && minimum(b[3], o[3]) - maximum(b[1], o[1]) > -air_y;
        self.boxes.iter().filter(|o| meets(o)).count() as i64
    }

    fn cost(&self, b: Box4, air: f64) -> f64 {
        if b[0] < -0.01 || b[1] < -0.01 || b[2] > self.width + 0.01 || b[3] > self.height + 0.01 {
            return 1000.0;
        }
        INK_COST * self.ink.within(b, air) as f64 + BOX_COST * self.met(b, air, air) as f64
    }

    /// The cheapest box, the first of equal ones; it is taken.
    pub(crate) fn choose(&mut self, choices: &[(Box4, f64)], air: f64) -> Box4 {
        let mut best: Option<(f64, usize)> = None;
        for (n, &(b, extra)) in choices.iter().enumerate() {
            let cost = self.cost(b, air) + extra;
            if best.is_none_or(|(least, _)| cost < least) {
                best = Some((cost, n));
            }
        }
        let chosen = best.map_or([0.0; 4], |(_, n)| choices[n].0);
        self.boxes.push(chosen);
        chosen
    }
}
