//! `ImageDraw.line(points, fill, width)` of Pillow 13 for widths of 2 and more: every segment a filled
//! quadrilateral, as `ImagingDrawWideLine` and `polygon_generic` make it.
//!
//! Pillow for Apple arm64 is compiled so that `(y - y0) * dx + x0` of an edge is one fused multiply-add of floats;
//! that is followed here.

/// `ROUND_UP` of a double.
fn round_up(f: f64) -> i64 {
    if f >= 0.0 { (f + 0.5).floor() as i64 } else { -((f.abs() + 0.5).floor() as i64) }
}

/// `ROUND_DOWN` of a double.
fn round_down(f: f64) -> i64 {
    if f >= 0.0 { (f - 0.5).ceil() as i64 } else { -((f.abs() - 0.5).ceil() as i64) }
}

/// `ROUND_UP` of a float: the half is added in floats.
fn round_up32(f: f32) -> i64 {
    if f >= 0.0 { f64::from(f + 0.5).floor() as i64 } else { -(f64::from(f.abs() + 0.5).floor() as i64) }
}

/// `ROUND_DOWN` of a float.
fn round_down32(f: f32) -> i64 {
    if f >= 0.0 { f64::from(f - 0.5).ceil() as i64 } else { -(f64::from(f.abs() - 0.5).ceil() as i64) }
}

/// Half away from nought, as `roundf`.
fn nearest(f: f32) -> i64 {
    let r = f64::from(f.abs() + 0.5).floor() as i64;
    if f >= 0.0 { r } else { -r }
}

#[derive(Debug, Clone, Copy)]
struct Edge {
    x0: i64,
    y0: i64,
    ymin: i64,
    ymax: i64,
    dx: f32,
}

impl Edge {
    fn at(&self, y: i64) -> f32 {
        ((y - self.y0) as f32).mul_add(self.dx, self.x0 as f32)
    }
}

/// Ink on a picture of `width` × `height`; only what is within it is inked.
struct Canvas {
    width: i64,
    height: i64,
    ink: Vec<bool>,
}

impl Canvas {
    fn hline(&mut self, x0: i64, y: i64, x1: i64) {
        if y < 0 || y >= self.height {
            return;
        }
        let (x0, x1) = (x0.max(0), x1.min(self.width - 1));
        for x in x0..=x1 {
            self.ink[(y * self.width + x) as usize] = true;
        }
    }

    fn point(&mut self, x: i64, y: i64) {
        if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
            self.ink[(y * self.width + x) as usize] = true;
        }
    }

    /// `ImagingDrawWideLine`.
    fn wide_line(&mut self, (x0, y0): (i64, i64), (x1, y1): (i64, i64), width: i64) {
        let (dx, dy) = (x1 - x0, y1 - y0);
        if dx == 0 && dy == 0 {
            self.point(x0, y0);
            return;
        }
        let big = (dx as f64).hypot(dy as f64);
        let small = (width - 1) as f64 / 2.0;
        let (ratio_max, ratio_min) = (round_up(small) as f64 / big, round_down(small) as f64 / big);
        let dxmin = round_down(ratio_min * dy as f64);
        let dxmax = round_down(ratio_max * dy as f64);
        let dymin = round_down(ratio_min * dx as f64);
        let dymax = round_down(ratio_max * dx as f64);
        let v = [(x0 - dxmin, y0 + dymax), (x1 - dxmin, y1 + dymax), (x1 + dxmax, y1 - dymin), (x0 + dxmax, y0 - dymin)];
        self.polygon(&v);
    }

    /// `polygon_generic` of a quadrilateral, filled.
    fn polygon(&mut self, v: &[(i64, i64); 4]) {
        let mut edges: Vec<Edge> = Vec::new();
        let (mut ymin, mut ymax) = (self.height - 1, 0);
        for k in 0..4 {
            let ((px, py), (qx, qy)) = (v[k], v[(k + 1) % 4]);
            let (e_ymin, e_ymax) = (py.min(qy), py.max(qy));
            ymin = ymin.min(e_ymin);
            ymax = ymax.max(e_ymax);
            if py == qy {
                self.hline(px.min(qx), py, px.max(qx));
                continue;
            }
            let dx = (qx - px) as f32 / (qy - py) as f32;
            edges.push(Edge { x0: px, y0: py, ymin: e_ymin, ymax: e_ymax, dx });
        }
        let (ymin, ymax) = (ymin.max(0), ymax.min(self.height));
        for y in ymin..=ymax {
            let mut xx: Vec<f32> = Vec::new();
            for (i, e) in edges.iter().enumerate() {
                if !(e.ymin <= y && y <= e.ymax) {
                    continue;
                }
                xx.push(e.at(y));
                let last = xx.len() - 1;
                if y == e.ymax && y < ymax {
                    // needed to draw consistent polygons
                    xx.push(xx[last]);
                } else if (y == e.ymin || y == e.ymax) && e.dx != 0.0 {
                    // connect discontiguous corners
                    for o in &edges[..i] {
                        if (y != o.ymin && y != o.ymax) || o.dx == 0.0 {
                            continue;
                        }
                        if nearest(xx[last]) == nearest(o.at(y)) {
                            let off = if y == e.ymax { -1 } else { 1 };
                            let ad = e.at(y + off);
                            if o.ymin <= y + off && y + off <= o.ymax {
                                let ao = o.at(y + off);
                                if xx[last] > ad + 1.0 && xx[last] > ao + 1.0 {
                                    xx[last] = (nearest(if ao > ad { ao } else { ad }) + 1) as f32;
                                } else if xx[last] < ad - 1.0 && xx[last] < ao - 1.0 {
                                    xx[last] = (nearest(if ao < ad { ao } else { ad }) - 1) as f32;
                                }
                            }
                            break;
                        }
                    }
                }
            }
            xx.sort_by(f32::total_cmp);
            for &[from, to] in xx.as_chunks::<2>().0 {
                self.hline(round_up32(from), y, round_down32(to));
            }
        }
    }
}

/// `ImageDraw.Draw(Image.new("L", (width, height))).line(stroke, fill=1, width=pen)` for every stroke, `pen` at
/// least 2: where the ink is.  Points are in pixels; Pillow cuts them to whole ones towards nought.
///
/// # Panics
/// When `pen` is less than 2.
pub fn wide_lines(width: usize, height: usize, strokes: &[Vec<(f64, f64)>], pen: u32) -> Vec<bool> {
    assert!(pen >= 2, "thin lines are drawn another way");
    let mut canvas = Canvas { width: width as i64, height: height as i64, ink: vec![false; width * height] };
    for s in strokes {
        for w in s.windows(2) {
            let cut = |(x, y): (f64, f64)| (x.trunc() as i64, y.trunc() as i64);
            canvas.wide_line(cut(w[0]), cut(w[1]), i64::from(pen));
        }
    }
    canvas.ink
}
