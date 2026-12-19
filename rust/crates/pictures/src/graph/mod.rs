//! Graphs of functions the way they are drawn by hand: axes with arrows, ticks, curves, points.

mod places;
mod read;
mod scale;
mod trace;

use std::sync::Arc;

use serde_json::{Map, Value};
use vecscribe_fonts::StrokeFont;
use vecscribe_geometry::Point;
use vecscribe_geometry::python::{largest, max, min, smallest, sum};
use vecscribe_parts::random::NumpyRandom;

use crate::DrawError;
use crate::lettering::{Sheet, dashed};
use crate::numpy::clip;
use places::{Box4, Ink, Places, dense};
use read::{Curve, Graph, Kind, LEAST, Pieces, Range, read_graph};
use scale::{Ticks, ticks, x_range, y_range};
use trace::{P, clipped, trace};

/// Mm, a graph nobody gave a width.
const WIDTH: f64 = 100.0;
/// Height to width.
const RATIO: f64 = 0.7;
/// Mm between the first points of a curve.
const ROUGH: f64 = 0.25;
/// Strokes of a graph: more would be a black spot.
const MAX_STROKES: usize = 15_000;
/// Mm, further away nothing is exact any more.
const FAR: f64 = 1e6;
/// Mm an axis goes on after the last value.
const BEYOND: f64 = 6.5;
/// And before the first one.
const BEFORE: f64 = 2.0;
/// Mm, length and half the width of an arrow.
const ARROW: (f64, f64) = (2.6, 0.9);
/// Mm to both sides.
const TICK: f64 = 0.9;
/// Mm between a tick and its figures.
const AIR: f64 = 0.9;
/// Mm, half the size of a point.
const CROSS: f64 = 1.1;
/// Solid, dashed, dotted, dash-dot.
const STYLES: [&[f64]; 4] = [&[], &[3.0, 1.5], &[0.3, 1.2], &[4.0, 1.2, 0.3, 1.2]];
const GRID: [f64; 2] = [0.8, 2.6];
/// Size of an exponent, in heights of capitals.
const RAISED: f64 = 0.68;
/// And how far up it stands.
const RAISED_BY: f64 = 0.5;

/// A graph on paper.
#[derive(Debug, Clone, PartialEq)]
pub struct Plotted {
    /// Mm from the top left corner.
    pub strokes: Vec<Vec<Point>>,
    /// Mm.
    pub width: f64,
    /// Mm.
    pub height: f64,
    /// Letters no font has.
    pub missing: Vec<String>,
}

/// The least width a graph is drawn with, mm.
pub const LEAST_GRAPH: f64 = LEAST;

fn small(message: &str) -> DrawError {
    let mut values = Map::new();
    values.insert("least".into(), Value::from(LEAST as i64));
    DrawError::new("graph_small", values, message)
}

/// Draws what is written in a ```graph block within `width` by `height` mm.
///
/// `comma`: the decimal sign of the note; `asked`: the width the text asks for.
///
/// # Errors
///
/// What cannot be read or drawn, with the code a translation finds it by.
pub fn draw_graph(
    data: &[u8],
    fonts: &[Arc<StrokeFont>],
    width: f64,
    height: f64,
    comma: bool,
    asked: Option<f64>,
) -> Result<Plotted, DrawError> {
    let g = read_graph(data, comma)?;
    let wanted = [asked, g.width].into_iter().flatten().find(|&v| v != 0.0).unwrap_or(WIDTH);
    let w = min(width, max(LEAST, wanted));
    let h = min(height, g.height.filter(|&v| v != 0.0).unwrap_or_else(|| max(LEAST, RATIO * w)));
    if min(w, h) < LEAST {
        return Err(small(&format!("there is no room for a graph: it needs {LEAST:.0} mm")));
    }
    Drawing::new(g, fonts, w, h)?.drawn()
}

/// A line of a graph and its dashes.
#[doc(hidden)]
pub type GraphLine = (Vec<Point>, Vec<f64>);

/// The lines of a graph before they are cut into dashes, and their dashes; for comparing with Python.
///
/// # Errors
///
/// As [`draw_graph`].
#[doc(hidden)]
pub fn graph_lines(
    data: &[u8],
    fonts: &[Arc<StrokeFont>],
    width: f64,
    height: f64,
    comma: bool,
) -> Result<Vec<GraphLine>, DrawError> {
    let g = read_graph(data, comma)?;
    let mut drawing = Drawing::new(g, fonts, width, height)?;
    drawing.keep_lines = true;
    drawing.drawn()?;
    Ok(drawing.kept)
}

struct Drawing {
    g: Graph,
    sheet: Sheet,
    /// Height of capitals and figures, mm.
    cap: f64,
    x: Range,
    y: Range,
    beyond: f64,
    axis_x: f64,
    axis_y: f64,
    labels_right: bool,
    labels_above: bool,
    x_ticks: Ticks,
    y_ticks: Ticks,
    left: f64,
    top: f64,
    w: f64,
    h: f64,
    width: f64,
    height: f64,
    places: Option<Places>,
    keep_lines: bool,
    kept: Vec<GraphLine>,
}

impl Drawing {
    fn new(g: Graph, fonts: &[Arc<StrokeFont>], width: f64, height: f64) -> Result<Self, DrawError> {
        let sheet = Sheet::new(fonts.iter().cloned()).map_err(|e| DrawError::new("TypefaceError", Map::new(), e.to_string()))?;
        let cap = min(3.2, max(2.0, 0.032 * min(width, 1.4 * height)));
        let x = x_range(&g);
        let y = y_range(&g, x, height / width);
        let mut out = Self {
            g,
            sheet,
            cap,
            x,
            y,
            beyond: 0.0,
            axis_x: 0.0,
            axis_y: 0.0,
            labels_right: false,
            labels_above: false,
            x_ticks: Ticks::default(),
            y_ticks: Ticks::default(),
            left: 0.0,
            top: 0.0,
            w: 0.0,
            h: 0.0,
            width,
            height,
            places: None,
            keep_lines: false,
            kept: Vec::new(),
        };
        out.lay_out(width, height)?;
        Ok(out)
    }

    fn drawn(&mut self) -> Result<Plotted, DrawError> {
        let curves: Vec<Vec<Vec<Point>>> = (0..self.g.curves.len()).map(|n| self.curve(n)).collect();
        if curves.iter().all(Vec::is_empty) {
            return Err(DrawError::new("graph_nothing", Map::new(), "nothing of the graph is within its ranges"));
        }
        let ink: Vec<Ink> = curves.iter().map(|strokes| Ink::of(strokes, self.width, self.height)).collect();
        let mut places = Places::new(self.width, self.height, &ink);
        let marked: Vec<Point> = self
            .g
            .curves
            .iter()
            .flat_map(|c| c.points.iter())
            .filter(|&&(x, y)| self.within(x, y))
            .map(|&(x, y)| self.at(x, y))
            .collect();
        places.add(marked.iter().map(|p| [p.x - CROSS, p.y - CROSS, p.x + CROSS, p.y + CROSS]));
        self.places = Some(places);
        self.axes()?;
        let mut styled = 0;
        for (c, strokes) in self.g.curves.clone().iter().zip(&curves) {
            let pattern: &[f64] = if c.kind == Kind::Points { &[] } else { STYLES[styled % STYLES.len()] };
            styled += usize::from(!matches!(c.kind, Kind::Points | Kind::Vertical));
            for stroke in strokes {
                let dashes = if c.kind == Kind::Vertical { Vec::new() } else { pattern.to_vec() };
                self.sheet.add(stroke.clone(), 0.0, dashes)?;
            }
        }
        for p in &marked {
            self.add(&[(p.x - CROSS, p.y - CROSS), (p.x + CROSS, p.y + CROSS)])?;
            self.add(&[(p.x - CROSS, p.y + CROSS), (p.x + CROSS, p.y - CROSS)])?;
        }
        for (n, (c, strokes)) in self.g.curves.clone().iter().zip(&curves).enumerate() {
            if !c.label.is_empty() && !strokes.is_empty() {
                let others = self.places().ink.without(&ink[n]);
                self.label_curve(&c.label, strokes, &others)?;
            }
        }
        if self.g.grid {
            self.grid()?;
        }
        if self.keep_lines {
            self.kept = self.sheet.lines.iter().map(|l| (l.points.clone(), l.dashes.clone())).collect();
        }
        let strokes: Vec<Vec<Point>> =
            self.sheet
                .lines
                .iter()
                .flat_map(|line| {
                    if line.dashes.is_empty() { vec![line.points.clone()] } else { dashed(&line.points, &line.dashes, 0.0) }
                })
                .collect();
        if strokes.len() > MAX_STROKES {
            return Err(DrawError::new("graph_dense", Map::new(), "the curves are too dense to be drawn"));
        }
        Ok(Plotted { strokes, width: self.width, height: self.height, missing: self.sheet.missing() })
    }

    fn places(&mut self) -> &mut Places {
        self.places.get_or_insert_with(|| Places::new(0.0, 0.0, &[]))
    }

    fn add(&mut self, points: &[(f64, f64)]) -> Result<(), DrawError> {
        self.sheet.add(points.iter().map(|&(x, y)| Point::new(x, y)).collect(), 0.0, Vec::new())
    }

    // -- geometry --------------------------------------------------------------------------- //
    /// The margins depend on the figures, which depend on the room that is left.
    fn lay_out(&mut self, width: f64, height: f64) -> Result<(), DrawError> {
        let (x, y, cap) = (self.x, self.y, self.cap);
        self.beyond = min(BEYOND, 1.5 + 0.12 * min(width, height));
        let (mut left, mut bottom) = (BEFORE, BEFORE);
        let (mut top, mut right) = (self.beyond, self.beyond);
        // where the axes stand
        self.axis_x = min(max(0.0, x.lo), x.hi);
        self.axis_y = min(max(0.0, y.lo), y.hi);
        self.labels_right = x.hi <= 0.0 && x.lo < 0.0;
        self.labels_above = y.hi <= 0.0 && y.lo < 0.0;
        let (mut w, mut h) = (0.0, 0.0);
        for _ in 0..4 {
            (w, h) = (width - left - right, height - top - bottom);
            if min(w, h) < LEAST / 4.0 {
                return Err(small("there is no room for a graph of this shape"));
            }
            if self.g.equal {
                let k = min(w / (x.hi - x.lo), h / (y.hi - y.lo));
                (w, h) = ((x.hi - x.lo) * k, (y.hi - y.lo) * k);
                if min(w, h) < LEAST / 4.0 {
                    return Err(small("there is no room for a graph of this shape"));
                }
            }
            let comma = self.g.comma;
            let sheet = &mut self.sheet;
            self.x_ticks = ticks(x, w, comma, &mut |labels: &[String]| {
                let widest = largest(labels.iter().map(|l| sheet.text_width(l) * cap)).unwrap_or(0.0);
                max(7.0, widest + 3.0)
            });
            self.y_ticks = ticks(y, h, comma, &mut |_: &[String]| max(6.0, 2.2 * cap));
            let labels = self.y_ticks.labels.clone();
            let beside = largest(labels.iter().map(|l| self.wide(l))).unwrap_or(0.0) + TICK + AIR;
            let below = cap + TICK + AIR + 0.4;
            let from_left = (self.axis_x - x.lo) / (x.hi - x.lo) * w;
            let from_bottom = (self.axis_y - y.lo) / (y.hi - y.lo) * h;
            let half = match (self.x_ticks.labels.first().cloned(), self.x_ticks.values.first()) {
                (Some(label), Some(&value)) => self.wide(&label) / 2.0 - (value - x.lo) / (x.hi - x.lo) * w,
                _ => 0.0,
            };
            left = max(max(BEFORE, half), if self.labels_right { 0.0 } else { beside - from_left });
            right = if self.labels_right { max(self.beyond, beside) } else { self.beyond };
            bottom = max(max(BEFORE, cap / 2.0 + 0.3), if self.labels_above { 0.0 } else { below - from_bottom });
            top = if self.labels_above { max(self.beyond, below) } else { self.beyond };
        }
        (self.left, self.top, self.w, self.h) = (left, top, w, h);
        if self.g.equal {
            (self.width, self.height) = (left + w + right, top + h + bottom);
        } else {
            (self.width, self.height) = (width, height);
            (self.w, self.h) = (width - left - right, height - top - bottom);
        }
        Ok(())
    }

    fn at(&self, x: f64, y: f64) -> Point {
        Point::new(
            self.left + (x - self.x.lo) / (self.x.hi - self.x.lo) * self.w,
            self.top + (self.y.hi - y) / (self.y.hi - self.y.lo) * self.h,
        )
    }

    fn within(&self, x: f64, y: f64) -> bool {
        self.x.lo <= x && x <= self.x.hi && self.y.lo <= y && y <= self.y.hi
    }

    /// Millimetres from the frame's lower left corner.
    fn frame(&self, xs: &[f64], ys: &[f64]) -> Vec<P> {
        let (x, y) = (self.x, self.y);
        xs.iter()
            .zip(ys)
            .map(|(&a, &b)| {
                let u = (a - x.lo) / (x.hi - x.lo) * self.w;
                let v = (b - y.lo) / (y.hi - y.lo) * self.h;
                (clip(u, -FAR, FAR), clip(v, -FAR, FAR))
            })
            .collect()
    }

    /// A curve on paper.
    fn curve(&self, n: usize) -> Vec<Vec<Point>> {
        let c: &Curve = &self.g.curves[n];
        let strokes = match c.kind {
            Kind::Points => {
                return c.points.iter().filter(|&&(x, y)| self.within(x, y)).map(|&(x, y)| vec![self.at(x, y)]).collect();
            }
            Kind::Line if c.points.len() > 1 => {
                let (xs, ys): (Vec<f64>, Vec<f64>) = c.points.iter().copied().unzip();
                clipped(&self.frame(&xs, &ys), self.w, self.h)
            }
            Kind::Line => Vec::new(),
            Kind::Vertical => {
                let x = c.x.as_ref().map_or(f64::NAN, |x| x.at(0.0));
                clipped(&self.frame(&[x, x], &[self.y.lo, self.y.hi]), self.w, self.h)
            }
            Kind::Function | Kind::Parametric => {
                let Some(y) = &c.y else { return Vec::new() };
                let count = if c.kind == Kind::Function { 60.max(2000.min((self.w / ROUGH).ceil() as usize)) } else { 1000 };
                // not quite evenly, or a wave might be met only where it is zero
                let shaken = NumpyRandom::new(1).uniform_many(-0.3, 0.3, count - 1);
                let s: Vec<f64> =
                    (0..=count).map(|k| k as f64 + if k == 0 || k == count { 0.0 } else { shaken[k - 1] }).collect();
                let (t, x, count) = (self.g.t, self.x, count as f64);
                let at = |s: &[f64]| -> Vec<P> {
                    match &c.x {
                        Some(curve_x) => {
                            let ts: Vec<f64> = s.iter().map(|s| t.lo + s / count * (t.hi - t.lo)).collect();
                            self.frame(&curve_x.values(&ts), &y.values(&ts))
                        }
                        None => {
                            let xs: Vec<f64> = s.iter().map(|s| x.lo + s / count * (x.hi - x.lo)).collect();
                            self.frame(&xs, &y.values(&xs))
                        }
                    }
                };
                trace(&at, s, self.w, self.h)
            }
        };
        let bottom = self.top + self.h;
        strokes
            .into_iter()
            .filter(|stroke| stroke.len() > 1)
            .map(|stroke| stroke.into_iter().map(|p| Point::new(self.left + p.x, bottom - p.y)).collect())
            .collect()
    }

    // -- axes --------------------------------------------------------------------------------- //
    /// Nothing of it goes through letters, figures or the axes.
    fn grid(&mut self) -> Result<(), DrawError> {
        let (x0, x1, y0, y1) = (self.x.lo, self.x.hi, self.y.lo, self.y.hi);
        let mut lines = Vec::new();
        for &x in self.x_ticks.values.iter().filter(|&&x| (x - self.axis_x).abs() > 1e-9 * (x1 - x0)) {
            lines.push([self.at(x, y0), self.at(x, y1)]);
        }
        for &y in self.y_ticks.values.iter().filter(|&&y| (y - self.axis_y).abs() > 1e-9 * (y1 - y0)) {
            lines.push([self.at(x0, y), self.at(x1, y)]);
        }
        for line in lines {
            for dash in dashed(&line, &GRID, 0.0) {
                let (a, b) = (dash[0], dash[dash.len() - 1]);
                let b4 = [min(a.x, b.x), min(a.y, b.y), max(a.x, b.x), max(a.y, b.y)];
                if self.places().met(b4, 0.9, 0.4) == 0 {
                    self.sheet.add(dash, 0.0, Vec::new())?;
                }
            }
        }
        Ok(())
    }

    fn axes(&mut self) -> Result<(), DrawError> {
        let cap = self.cap;
        let a = self.at(self.axis_x, self.axis_y);
        let (ax, ay) = (a.x, a.y);
        let crossing = self.axis_x == 0.0 && 0.0 == self.axis_y;
        let x_begin = self.left - if crossing || (ax - self.left).abs() > 0.1 { BEFORE } else { 0.0 };
        let y_begin = self.top + self.h + if crossing || (ay - self.top - self.h).abs() > 0.1 { BEFORE } else { 0.0 };
        let (x_begin, y_begin) = (max(0.0, x_begin), min(self.height, y_begin));
        let (x_end, y_end) = (self.left + self.w + self.beyond, self.top - self.beyond);
        let (long, half) = ARROW;
        self.add(&[(x_begin, ay), (x_end, ay)])?;
        self.add(&[(x_end - long, ay - half), (x_end, ay), (x_end - long, ay + half)])?;
        self.add(&[(ax, y_begin), (ax, y_end)])?;
        self.add(&[(ax - half, y_end + long), (ax, y_end), (ax + half, y_end + long)])?;
        self.places().add([
            [x_begin, ay - 0.2, x_end, ay + 0.2],
            [ax - 0.2, y_end, ax + 0.2, y_begin],
            [x_end - long, ay - half, x_end, ay + half],
            [ax - half, y_end, ax + half, y_end + long],
        ]);
        for value in self.x_ticks.values.clone() {
            if (value - self.axis_x).abs() > 1e-9 * (self.x.hi - self.x.lo) {
                let px = self.at(value, 0.0).x;
                self.add(&[(px, ay - TICK), (px, ay + TICK)])?;
            }
        }
        for value in self.y_ticks.values.clone() {
            if (value - self.axis_y).abs() > 1e-9 * (self.y.hi - self.y.lo) {
                let py = self.at(0.0, value).y;
                self.add(&[(ax - TICK, py), (ax + TICK, py)])?;
            }
        }
        let off = TICK + AIR;
        let x_ticks = self.x_ticks.clone();
        for (&value, label) in x_ticks.values.iter().zip(&x_ticks.labels) {
            if label != "0" || !crossing {
                let (px, wide) = (self.at(value, 0.0).x, self.wide(label));
                let (mut rows, aside) = (vec![ay + off, ay - off - cap], wide / 2.0 + 0.7);
                if self.labels_above {
                    rows.reverse();
                }
                let corners: Vec<(f64, f64)> =
                    rows.iter().flat_map(|&y| [0.0, aside, -aside].map(|dx| (px + dx - wide / 2.0, y))).collect();
                self.figure(label, &corners)?;
            }
        }
        let y_ticks = self.y_ticks.clone();
        for (&value, label) in y_ticks.values.iter().zip(&y_ticks.labels) {
            if label != "0" || !crossing {
                let (py, wide) = (self.at(0.0, value).y, self.wide(label));
                let (mut columns, aside) = (vec![ax - off - wide, ax + off], cap / 2.0 + 0.7);
                if self.labels_right {
                    columns.reverse();
                }
                let corners: Vec<(f64, f64)> =
                    columns.iter().flat_map(|&x| [0.0, -aside, aside].map(|dy| (x, py + dy - cap / 2.0))).collect();
                self.figure(label, &corners)?;
            }
        }
        if crossing {
            let wide = self.wide("0");
            let corners: Vec<(f64, f64)> =
                [ay + AIR, ay - AIR - cap].iter().flat_map(|&y| [(ax - AIR - wide, y), (ax + AIR, y)]).collect();
            self.figure("0", &corners)?;
        }
        let x_power = self.x_ticks.power;
        self.name_axis("x", x_power, &[(x_end, ay + 1.5), (x_end, ay + 2.5), (x_end, ay - 1.6 - cap)], true)?;
        let y_power = self.y_ticks.power;
        self.name_axis("y", y_power, &[(ax - 1.6, y_end), (ax + 1.6, y_end)], false)
    }

    /// At the first corner, unless there is a curve.
    fn figure(&mut self, label: &str, corners: &[(f64, f64)]) -> Result<(), DrawError> {
        let wide = self.wide(label);
        let cap = self.cap;
        let choices: Vec<(Box4, f64)> =
            corners.iter().enumerate().map(|(n, &(x, y))| ([x, y, x + wide, y + cap], 1.5 * n as f64)).collect();
        let chosen = self.places().choose(&choices, 0.2);
        self.write(&[(label.to_owned(), false)], chosen)
    }

    /// `ends`: the text ends at the place, else it ends there or begins there on the other side.
    fn name_axis(&mut self, name: &str, power: i32, at: &[(f64, f64)], ends: bool) -> Result<(), DrawError> {
        let mut pieces: Pieces = vec![(format!("{name}{}", if power != 0 { ", ×10" } else { "" }), false)];
        if power != 0 {
            pieces.push((power.to_string(), true));
        }
        let (wide, up, down) = self.extent(&pieces)?;
        let ax = self.at(self.axis_x, self.axis_y).x;
        let mut choices = Vec::new();
        for (n, &(x, y)) in at.iter().enumerate() {
            let x0 = max(0.0, min(if ends || x < ax { x - wide } else { x }, self.width - wide));
            choices.push(([x0, y, x0 + wide, y + up + down], 2.0 * n as f64));
        }
        let [x0, y0, x1, y1] = self.places().choose(&choices, 0.2);
        self.write(&pieces, [x0, y0, x1, y1 - down])
    }

    // -- lettering --------------------------------------------------------------------------------- //
    fn wide(&mut self, text: &str) -> f64 {
        self.sheet.text_width(text) * self.cap
    }

    fn measure(&mut self, pieces: &Pieces) -> f64 {
        let cap = self.cap;
        let widths: Vec<f64> = pieces
            .iter()
            .map(|(text, raised)| {
                (self.sheet.text_width(text) * if *raised { RAISED } else { 1.0 } + if *raised { 0.2 } else { 0.08 }) * cap
            })
            .collect();
        sum(widths)
    }

    fn write(&mut self, pieces: &[(String, bool)], b: Box4) -> Result<(), DrawError> {
        let (mut x, baseline, cap) = (b[0], b[3], self.cap);
        for (text, raised) in pieces {
            let (size, up) = if *raised { (RAISED, RAISED_BY) } else { (1.0, 0.0) };
            let start = x;
            self.sheet.text(text, |a, b| Point::new(start + a * size * cap, baseline - (b * size + up) * cap), 0.0)?;
            x += (self.sheet.text_width(text) * size + if *raised { 0.2 } else { 0.08 }) * cap;
        }
        Ok(())
    }

    /// Width, and how far it reaches above and below the line of writing.
    fn extent(&mut self, pieces: &Pieces) -> Result<(f64, f64, f64), DrawError> {
        let before = self.sheet.lines.len();
        self.write(pieces, [0.0; 4])?;
        let ys: Vec<f64> = self.sheet.lines[before..].iter().flat_map(|l| l.points.iter().map(|p| p.y)).collect();
        self.sheet.lines.truncate(before);
        let (top, bottom) = (smallest(ys.iter().copied()).unwrap_or(0.0), largest(ys.iter().copied()).unwrap_or(0.0));
        Ok((self.measure(pieces), -top, bottom))
    }

    /// Near the end of the curve, or where there is room on the way to it.
    fn label_curve(&mut self, pieces: &Pieces, strokes: &[Vec<Point>], others: &Ink) -> Result<(), DrawError> {
        let (wide, up, down) = self.extent(pieces)?;
        if wide > 0.5 * self.width {
            return Ok(());
        }
        let mut path: Vec<Point> = strokes.iter().flat_map(|s| dense(s, 0.6)).collect();
        path.reverse();
        let (gap, high) = (1.0, up + down);
        let mut choices = Vec::new();
        for n in (0..path.len().min(400)).step_by(4) {
            let (x, y) = (path[n].x, path[n].y);
            let around = [(1.0, -1.0), (-1.0, -1.0), (1.0, 1.0), (-1.0, 1.0), (0.0, -1.0), (0.0, 1.0), (1.0, 0.0), (-1.0, 0.0)];
            for (k, (dx, dy)) in around.into_iter().enumerate() {
                let (cx, cy) = (x + dx * (wide / 2.0 + gap), y + dy * (high / 2.0 + gap));
                let b4 = [cx - wide / 2.0, cy - high / 2.0, cx + wide / 2.0, cy + high / 2.0];
                // not where it could be taken for the name of another curve
                let away =
                    6.0 * f64::from(u8::from(others.within(b4, 1.2) > 0)) + 4.0 * f64::from(u8::from(others.within(b4, 2.4) > 0));
                choices.push((b4, 0.15 * n as f64 + 0.3 * k as f64 + away));
            }
        }
        let [x0, y0, x1, y1] = self.places().choose(&choices, 0.6);
        self.write(pieces, [x0, y0, x1, y1 - down])
    }
}
