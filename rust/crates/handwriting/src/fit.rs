//! The way of the pen found again from a blurred photo: lines are drawn as the pen and the photo would show them, and moved
//! until that looks like the photo.
//!
//! The skeleton of the ink says where to begin. It knows only ink and paper, so where strokes meet or nearly touch it cuts
//! corners, loses short ends and closes what is open; the shades of the photo tell more than that. Lengths are pixels.

use vecscribe_geometry::in_parallel;

use crate::trace::{Xy, evenly, far, length, minus, plus, smoothed};

/// How far points of a line are apart.
const STEP: f64 = 2.5;
/// Over so many pixels the edge of a stroke goes from ink to paper before it is blurred.
const EDGE: f64 = 1.0;
/// What a bend costs, and the bend from which on it is a corner that costs hardly more.
const BEND: f64 = 0.15;
const CORNER: f64 = 1.5;
/// What a turn costs, a radian of it, when one of two ways to go is chosen that the photo shows alike.
const TURN: f64 = 0.3;
/// Bends cost so many times more once it is known what lines there are.
const STIFF: f64 = 4.0;
/// What a line costs, one without ends, and a pixel of its length.
const LINE: f64 = 1.5;
const RING: f64 = 0.6;
const LONG: f64 = 0.0064;
/// What it costs for the pen to be pressed harder or less hard than usual, and for that to change on the way: for each point,
/// and the square of a difference that makes its stroke "e" times as wide.
const PRESSED: f64 = 0.045;
const PRESSES: f64 = 6.0;
/// A stroke is wider or narrower than usual by so much at most.
const WIDTHS: std::ops::RangeInclusive<f64> = -1.2..=0.7;
/// So much the paper and the width of the pen are uneven, in shares of the ink.
const UNEVEN: f32 = 0.04;

/// So much more may a drawing differ from the photo where lines are led together that all but touch.
const AGAINST: f64 = 0.6;
/// Two ends that all but touch are seldom two: a line without the gap may cost so much more.
const GAP: f64 = 4.0;
/// From this share of the ink in the middle of a line on it is all ink.
const INKED: f32 = 0.75;
/// And so much where a little hook at the end of a line is left out.
const HOOK: f64 = 2.5;

/// How a pen shows in a photo.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pen {
    /// Half the width of its strokes.
    pub(crate) half: f64,
    /// The deviation of the bell curve that spreads their edges.
    pub(crate) blur: f64,
}

impl Pen {
    /// How much ink the middle of a long line shows.
    pub(crate) fn peak(self) -> f32 {
        let reach = (self.half + EDGE).ceil() as i32;
        let ink = |x: f64| edge(x.abs(), self.half).0 * (-0.5 * (x / self.blur).powi(2)).exp();
        let all: f64 = (-reach * 4..=reach * 4).map(|i| ink(f64::from(i) / 4.0)).sum::<f64>() / 4.0;
        ((all / (self.blur * std::f64::consts::TAU.sqrt())) as f32).clamp(0.1, 1.0)
    }
}

/// The ink of a letter as a photo shows it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Shot {
    /// Where it is in the picture of its place: lines are told and given back in the pixels of that.
    at: Xy,
    /// The side of one of its pixels: more than 1 where fewer are enough to see what is there.
    px: f64,
    width: usize,
    height: usize,
    /// How dark each pixel is; 1 is the ink of the sheet.
    ink: Vec<f32>,
    /// How much it counts: nothing where another letter is.
    weight: Vec<f32>,
    /// How many times more than usual bends cost.
    stiff: f64,
    /// How far the photo can be believed: less than 1 where its noise is nearly as dark as the ink.
    sure: f64,
}

/// Lines drawn by the pen.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Fitted {
    /// The first point of a ring is its last one, too.
    pub(crate) lines: Vec<Vec<Xy>>,
    press: Press,
    /// How far it is from the photo, with what its lines cost.
    pub(crate) cost: f64,
}

/// How much wider a stroke is at each point of each line, because the pen is pressed harder there: the logarithm of it.
type Press = Vec<Vec<f64>>;

/// Lines of a pen that is pressed as usual all the time.
fn even(lines: &[Vec<Xy>]) -> Press {
    lines.iter().map(|l| vec![0.0; l.len()]).collect()
}

impl Fitted {
    /// The pen pressed as hard along other lines as near by along these.
    fn press_on(&self, lines: &[Vec<Xy>], pen: Pen) -> Press {
        let at = |p: Xy| {
            let mut best = (3.0 * pen.half, 0.0);
            for (line, press) in self.lines.iter().zip(&self.press) {
                for (w, by) in line.windows(2).zip(press.windows(2)) {
                    let on = on_segment(w[0], w[1], p);
                    let d = far(plus(w[0], minus(w[1], w[0]), on), p);
                    if d < best.0 {
                        best = (d, by[0] + (by[1] - by[0]) * on);
                    }
                }
            }
            best.1
        };
        lines.iter().map(|l| l.iter().map(|&p| at(p)).collect()).collect()
    }
}

/// What a pixel is nearest to.
#[derive(Debug, Clone, Copy)]
struct Near {
    line: u32,
    /// The point its segment begins with, and how far along that.
    from: u32,
    along: f32,
    far: f32,
    /// Half the width of the stroke there.
    half: f32,
}

const NOWHERE: Near = Near { line: 0, from: 0, along: 0.0, far: f32::INFINITY, half: 1.0 };

/// A drawing of lines.
struct Drawn {
    near: Vec<Near>,
    /// How much ink there is, blurred.
    ink: Vec<f32>,
    /// How dark the ink of this letter is.
    dark: f32,
    /// How much of its ink the middle of a line shows.
    peak: f32,
}

fn is_ring(line: &[Xy]) -> bool {
    line.len() > 3 && line[0] == line[line.len() - 1]
}

/// The place on a line nearest to a point, and how far it is.
pub(crate) fn nearest(line: &[Xy], p: Xy) -> (f64, Xy) {
    let mut best = (far(line[0], p), line[0]);
    for w in line.windows(2) {
        let on = on_segment(w[0], w[1], p);
        let at = plus(w[0], minus(w[1], w[0]), on);
        let d = far(at, p);
        if d < best.0 {
            best = (d, at);
        }
    }
    best
}

/// How far along a segment the place nearest to a point is, 0 to 1.
fn on_segment(a: Xy, b: Xy, p: Xy) -> f64 {
    let (along, to) = (minus(b, a), minus(p, a));
    let long = along.0 * along.0 + along.1 * along.1;
    if long < 1e-9 { 0.0 } else { ((to.0 * along.0 + to.1 * along.1) / long).clamp(0.0, 1.0) }
}

impl Shot {
    pub(crate) fn new(at: (usize, usize), width: usize, height: usize, ink: Vec<f32>, weight: Vec<f32>) -> Self {
        assert!(ink.len() == width * height && weight.len() == ink.len(), "a value for each of {width}x{height} pixels");
        Self { at: (at.0 as f64, at.1 as f64), px: 1.0, width, height, ink, weight, stiff: 1.0, sure: 1.0 }
    }

    /// With pixels twice as large, and a pen that shows in them as this one does.
    fn halved(&self, pen: Pen) -> (Self, Pen) {
        let (width, height) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let (mut ink, mut weight) = (vec![0.0; width * height], vec![0.0; width * height]);
        for (y, row) in self.ink.chunks_exact(self.width).enumerate() {
            for (x, &seen) in row.iter().enumerate() {
                let (i, much) = (y / 2 * width + x / 2, self.weight[y * self.width + x]);
                ink[i] += much * seen;
                weight[i] += much;
            }
        }
        for (ink, weight) in ink.iter_mut().zip(&mut weight) {
            *ink /= weight.max(1e-6);
            *weight /= 4.0;
        }
        // the mean of two pixels is a little blur of its own
        let pen = Pen { blur: pen.blur.hypot(0.5 * self.px), ..pen };
        (Self { px: 2.0 * self.px, width, height, ink, weight, ..*self }, pen)
    }

    /// The middle of a column or a row of its pixels.
    fn middle(&self, i: usize) -> f64 {
        i as f64 * self.px + (self.px - 1.0) / 2.0
    }

    /// Lines in the pixels of its place as lines in its own.
    pub(crate) fn inside(&self, lines: &[Vec<Xy>]) -> Vec<Vec<Xy>> {
        lines.iter().map(|l| l.iter().map(|&p| minus(p, self.at)).collect()).collect()
    }

    /// The same back again.
    pub(crate) fn outside(&self, lines: &[Vec<Xy>]) -> Vec<Vec<Xy>> {
        lines.iter().map(|l| l.iter().map(|&p| plus(p, self.at, 1.0)).collect()).collect()
    }

    /// Blurred like the photo.
    fn blurred(&self, values: &[f32], blur: f64) -> Vec<f32> {
        let blur = blur / self.px;
        let reach = (2.6 * blur).ceil().max(1.0) as usize;
        let bell: Vec<f32> = (0..=reach).map(|i| (-0.5 * (i as f64 / blur.max(0.1)).powi(2)).exp() as f32).collect();
        let all = bell[0] + 2.0 * bell[1..].iter().sum::<f32>();
        let bell: Vec<f32> = bell.into_iter().map(|b| b / all).collect();
        let (w, h) = (self.width, self.height);
        let mut across = vec![0.0; w * h];
        for (from, to) in
            values.chunks_exact(w).zip(across.chunks_exact_mut(w)).filter(|(from, _)| from.iter().any(|v| *v != 0.0))
        {
            to.iter_mut().zip(from).for_each(|(o, v)| *o = v * bell[0]);
            for (i, &b) in bell.iter().enumerate().skip(1).take_while(|(i, _)| *i < w) {
                to[i..].iter_mut().zip(from).for_each(|(o, v)| *o += v * b);
                to[..w - i].iter_mut().zip(&from[i..]).for_each(|(o, v)| *o += v * b);
            }
        }
        let mut out = vec![0.0; w * h];
        for (y, out) in out.chunks_exact_mut(w).enumerate() {
            let row = |y: usize| &across[y * w..(y + 1) * w];
            out.iter_mut().zip(row(y)).for_each(|(o, v)| *o = v * bell[0]);
            for (i, &b) in bell.iter().enumerate().skip(1) {
                match (y.checked_sub(i), y + i < h) {
                    (Some(up), true) => {
                        out.iter_mut().zip(row(up)).zip(row(y + i)).for_each(|((o, u), d)| *o += (u + d) * b);
                    }
                    (Some(one), false) => out.iter_mut().zip(row(one)).for_each(|(o, v)| *o += v * b),
                    (None, true) => out.iter_mut().zip(row(y + i)).for_each(|(o, v)| *o += v * b),
                    (None, false) => break,
                }
            }
        }
        out
    }

    fn drawn(&self, lines: &[Vec<Xy>], press: &[Vec<f64>], pen: Pen) -> Drawn {
        let mut near = vec![NOWHERE; self.width * self.height];
        for (n, (line, press)) in lines.iter().zip(press).enumerate() {
            let last = line.len().saturating_sub(1).max(1);
            for from in 0..last {
                let to = (from + 1).min(line.len() - 1);
                let (a, b) = (line[from], line[to]);
                let reach = pen.half * press[from].max(press[to]).exp() + EDGE;
                // of two strokes that share a pixel the one that covers more of it counts: the wider one goes farther
                let wide = (-(press[from] + press[to])).exp() as f32;
                let span = |a: f64, b: f64, most: usize| {
                    let pixel = |v: f64| (v - self.middle(0)) / self.px;
                    // nothing of what lies outside
                    let to = (pixel(a.max(b) + reach).floor().max(-1.0) + 1.0).min(most as f64) as usize;
                    (pixel(a.min(b) - reach).ceil().max(0.0) as usize).min(to)..to
                };
                let along = minus(b, a);
                let long = along.0 * along.0 + along.1 * along.1;
                let per = if long < 1e-9 { 0.0 } else { 1.0 / long };
                let columns = span(a.0, b.0, self.width);
                for y in span(a.1, b.1, self.height) {
                    let row = y * self.width;
                    let down = self.middle(y) - a.1;
                    for (x, known) in columns.clone().zip(&mut near[row + columns.start..row + columns.end]) {
                        let to = (self.middle(x) - a.0, down);
                        let on = ((to.0 * along.0 + to.1 * along.1) * per).clamp(0.0, 1.0);
                        let off = (to.0 - along.0 * on, to.1 - along.1 * on);
                        // the square of it for now, in shares of the width
                        let far = (off.0 * off.0 + off.1 * off.1) as f32 * wide;
                        if far < known.far {
                            *known = Near { line: n as u32, from: from as u32, along: on as f32, far, half: wide };
                        }
                    }
                }
            }
        }
        for n in near.iter_mut().filter(|n| n.far.is_finite()) {
            let (press, from) = (&press[n.line as usize], n.from as usize);
            let to = (from + 1).min(press.len() - 1);
            n.far = (n.far / n.half).sqrt();
            n.half = (pen.half * (press[from] + (press[to] - press[from]) * f64::from(n.along)).exp()) as f32;
        }
        let sharp: Vec<f32> = near.iter().map(|n| edge(f64::from(n.far), f64::from(n.half)).0 as f32).collect();
        let ink = self.blurred(&sharp, pen.blur);
        // of a letter written lighter or harder than most
        let (mut both, mut own) = (0.0, 0.0);
        for ((&seen, &drawn), &weight) in self.ink.iter().zip(&ink).zip(&self.weight) {
            both += weight * drawn * seen;
            own += weight * drawn * drawn;
        }
        let dark = if own > 0.0 { (both / own).clamp(0.4, 3.0) } else { 1.0 };
        Drawn { near, ink, dark, peak: pen.peak() }
    }

    /// How a pixel differs from the drawing, 1 is the middle of a line: where strokes cross, ink may be darker than ink.
    fn off(&self, drawn: &Drawn, i: usize) -> f32 {
        let seen = self.ink[i] / drawn.dark;
        let off = (drawn.ink[i] - if seen > 1.0 { drawn.ink[i].max(1.0) } else { seen }) / drawn.peak;
        // the paper is not quite even, and the pen not everywhere as wide
        off.signum() * (off.abs() - UNEVEN).max(0.0)
    }

    /// The same photo when it can be believed only so far.
    pub(crate) fn believed(&self, sure: f64) -> Self {
        // half of it for the letter to look like its ink, and half for its lines to be calm
        let part = sure.sqrt();
        Self { sure: sure / part, weight: self.weight.iter().map(|w| w * part as f32).collect(), ..self.clone() }
    }

    fn data(&self, drawn: &Drawn) -> f64 {
        let all: f64 = (0..self.ink.len()).map(|i| f64::from(self.weight[i] * self.off(drawn, i).powi(2))).sum();
        all * self.px * self.px
    }

    /// How far a drawing is from the photo, with what its lines cost.
    fn cost(&self, lines: &[Vec<Xy>], press: &[Vec<f64>], pen: Pen) -> f64 {
        self.data(&self.drawn(lines, press, pen)) + shape(lines, self.stiff, None) + pressing(press, None)
    }

    /// How far a drawing is from the photo.
    fn misfit(&self, lines: &[Vec<Xy>], press: &[Vec<f64>], pen: Pen) -> f64 {
        self.data(&self.drawn(lines, press, pen))
    }

    /// The same, and which way each point and the pen there have to go for it to grow.
    fn slope(&self, lines: &[Vec<Xy>], press: &[Vec<f64>], pen: Pen) -> (f64, Vec<Vec<Xy>>, Press) {
        let drawn = self.drawn(lines, press, pen);
        let off: Vec<f32> = (0..self.ink.len()).map(|i| self.weight[i] * self.off(&drawn, i)).collect();
        let area = self.px * self.px;
        let cost = area * (0..off.len()).map(|i| f64::from(off[i] * self.off(&drawn, i))).sum::<f64>();
        let back = self.blurred(&off, pen.blur);
        let mut ways: Vec<Vec<Xy>> = lines.iter().map(|l| vec![(0.0, 0.0); l.len()]).collect();
        let mut presses = even(lines);
        for (i, n) in drawn.near.iter().enumerate().filter(|(_, n)| n.far.is_finite()) {
            let (_, steep) = edge(f64::from(n.far), f64::from(n.half));
            if steep == 0.0 {
                continue;
            }
            let line = &lines[n.line as usize];
            let (from, along) = (n.from as usize, f64::from(n.along));
            let to = (from + 1).min(line.len() - 1);
            // the ink of the pixel grows with the width of the stroke
            let much = 2.0 * area * f64::from(back[i] / drawn.peak) * steep;
            presses[n.line as usize][from] += much * f64::from(n.half) * (1.0 - along);
            presses[n.line as usize][to] += much * f64::from(n.half) * along;
            if n.far < 1e-3 {
                continue;
            }
            let at = plus(line[from], minus(line[to], line[from]), along);
            let p = (self.middle(i % self.width), self.middle(i / self.width));
            // and falls as the line goes away from it
            let by = -much / f64::from(n.far);
            let way = minus(at, p);
            let ways = &mut ways[n.line as usize];
            ways[from] = plus(ways[from], way, by * (1.0 - along));
            ways[to] = plus(ways[to], way, by * along);
        }
        let cost = cost + shape(lines, self.stiff, Some(&mut ways)) + pressing(press, Some(&mut presses));
        (cost, ways, presses)
    }

    /// The lines moved to where they look most like the photo, and the pen pressed as it shows.
    fn moved(&self, lines: Vec<Vec<Xy>>, press: Press, pen: Pen, times: usize) -> Fitted {
        /// The method is "Adam": each number goes its own way, slowed down where the way keeps changing.
        const FIRST: f64 = 0.85;
        const SECOND: f64 = 0.98;
        /// The logarithm of a width goes so much slower than a place in pixels.
        const SLOWER: f64 = 0.08;
        let (mut lines, mut press) = (lines, press);
        let mut best: Option<Fitted> = None;
        for round in 0..times.div_ceil(ROUND) {
            (lines, press) = lines.iter().zip(&press).map(|(l, p)| spaced(l, p)).unzip();
            let mut speeds: Vec<Vec<(Xy, f64)>> = lines.iter().map(|l| vec![((0.0, 0.0), 0.0); l.len()]).collect();
            let mut presses = speeds.clone();
            let fast = 0.5 * 0.55_f64.powi(round as i32) + 0.04;
            for n in 1..=ROUND {
                let (cost, ways, wider) = self.slope(&lines, &press, pen);
                if best.as_ref().is_none_or(|b| cost < b.cost) {
                    best = Some(Fitted { lines: lines.clone(), press: press.clone(), cost });
                }
                let (a, b) = (1.0 - FIRST.powi(n as i32), 1.0 - SECOND.powi(n as i32));
                let step = |way: Xy, (first, second): &mut (Xy, f64)| {
                    *first = (FIRST * first.0 + (1.0 - FIRST) * way.0, FIRST * first.1 + (1.0 - FIRST) * way.1);
                    *second = SECOND * *second + (1.0 - SECOND) * (way.0 * way.0 + way.1 * way.1);
                    let by = -fast / ((*second / b).sqrt() + 0.05) / a;
                    (first.0 * by, first.1 * by)
                };
                for ((line, mut ways), speeds) in lines.iter_mut().zip(ways).zip(&mut speeds) {
                    let (ring, last) = (is_ring(line), line.len() - 1);
                    if ring {
                        ways[0] = plus(ways[0], ways[last], 1.0);
                    }
                    for ((p, way), speed) in line.iter_mut().zip(ways).zip(speeds) {
                        *p = plus(*p, step(way, speed), 1.0);
                    }
                    if ring {
                        line[last] = line[0];
                    }
                }
                for ((press, ways), speeds) in press.iter_mut().zip(wider).zip(&mut presses) {
                    for ((p, way), speed) in press.iter_mut().zip(ways).zip(speeds) {
                        *p = (*p + SLOWER * step((way, 0.0), speed).0).clamp(*WIDTHS.start(), *WIDTHS.end());
                    }
                }
            }
        }
        let cost = self.cost(&lines, &press, pen);
        match best {
            Some(best) if best.cost <= cost => best,
            _ => Fitted { lines, press, cost },
        }
    }
}

/// Where the points of lines are and how they are spread.
struct Spread {
    middle: Xy,
    /// Down, across, and how far across for each pixel down.
    down: f64,
    across: f64,
    slant: f64,
}

impl Spread {
    fn of(lines: &[Vec<Xy>]) -> Option<Self> {
        let all: f64 = lines.iter().map(|l| length(l)).sum();
        let points: Vec<Xy> = lines.iter().flat_map(|l| evenly(l, (all / 200.0).max(1e-6))).collect();
        let mean = |of: &dyn Fn(Xy) -> f64| points.iter().map(|&p| of(p)).sum::<f64>() / points.len().max(1) as f64;
        let middle = (mean(&|p| p.0), mean(&|p| p.1));
        let down = mean(&|p| (p.1 - middle.1).powi(2));
        let slant = mean(&|p| (p.0 - middle.0) * (p.1 - middle.1)) / down;
        let across = mean(&|p| (p.0 - middle.0 - slant * (p.1 - middle.1)).powi(2));
        (down > 0.0 && across > 0.0).then(|| Self { middle, down: down.sqrt(), across: across.sqrt(), slant })
    }

    /// A point of it as one of a letter that is spread evenly and stands upright.
    fn free(&self, p: Xy) -> Xy {
        let (x, y) = minus(p, self.middle);
        ((x - self.slant * y) / self.across, y / self.down)
    }

    fn at(&self, p: Xy) -> Xy {
        let y = p.1 * self.down;
        plus(self.middle, (p.0 * self.across + self.slant * y, y), 1.0)
    }
}

/// Between two rounds of moving the points of a line are spread evenly again.
const ROUND: usize = 25;

/// How much ink there is at a distance from the middle of a stroke before it is blurred, and how fast that falls.
fn edge(far: f64, half: f64) -> (f64, f64) {
    let t = ((half + EDGE - far) / (2.0 * EDGE)).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t), 6.0 * t * (1.0 - t) / (2.0 * EDGE))
}

/// What the shape of lines costs: their number, length and bends; and which way each point has to go for that to grow.
fn shape(lines: &[Vec<Xy>], stiff: f64, mut ways: Option<&mut Vec<Vec<Xy>>>) -> f64 {
    let mut cost: f64 = lines.iter().map(|l| if is_ring(l) { RING } else { LINE }).sum();
    let bend = BEND * stiff;
    for (n, line) in lines.iter().enumerate() {
        for i in 1..line.len() {
            let along = minus(line[i], line[i - 1]);
            let far = along.0.hypot(along.1);
            cost += LONG * far;
            if let (Some(ways), true) = (ways.as_deref_mut(), far > 1e-9) {
                ways[n][i] = plus(ways[n][i], along, LONG / far);
                ways[n][i - 1] = plus(ways[n][i - 1], along, -LONG / far);
            }
        }
        let last = line.len() - 1;
        let ring = is_ring(line);
        for i in 0..line.len() {
            let (before, after) = match i {
                0 if ring => (last - 1, 1),
                _ if i == 0 || i == last => continue,
                _ => (i - 1, i + 1),
            };
            let bent = plus(plus(line[before], line[after], 1.0), line[i], -2.0);
            let (more, by) = robust(bent, bend, CORNER);
            cost += more;
            if let Some(ways) = ways.as_deref_mut() {
                for (at, times) in [(before, 1.0), (i, -2.0), (after, 1.0)] {
                    ways[n][at] = plus(ways[n][at], bent, by * times);
                }
            }
        }
    }
    cost
}

/// What it costs to press the pen now more, now less; and which way that has to go at each point for the cost to grow.
fn pressing(press: &[Vec<f64>], mut ways: Option<&mut Press>) -> f64 {
    let mut cost = 0.0;
    for (n, press) in press.iter().enumerate() {
        for (i, &by) in press.iter().enumerate() {
            let more = press.get(i + 1).map_or(0.0, |next| next - by);
            cost += PRESSED * by * by + PRESSES * more * more;
            if let Some(ways) = ways.as_deref_mut() {
                ways[n][i] += 2.0 * (PRESSED * by - PRESSES * more);
                if i + 1 < press.len() {
                    ways[n][i + 1] += 2.0 * PRESSES * more;
                }
            }
        }
    }
    cost
}

/// What a difference costs: with its square, but from `most` on hardly more; and how fast that grows with it.
fn robust(off: Xy, price: f64, most: f64) -> (f64, f64) {
    let much = (off.0 * off.0 + off.1 * off.1) / (most * most);
    (price * most * most * much / (1.0 + much), 2.0 * price / (1.0 + much).powi(2))
}

/// A line with its points evenly apart, and how hard the pen is pressed at each of them.
fn spaced(line: &[Xy], press: &[f64]) -> (Vec<Xy>, Vec<f64>) {
    let long = length(line);
    if line.len() < 2 || long < 1e-6 {
        return (line.to_vec(), press.to_vec());
    }
    let ring = is_ring(line);
    let least = if ring { 6.0 } else { 2.0 };
    let mut out = evenly(line, long / (long / STEP).round().max(least));
    let last = out.len() - 1;
    if ring {
        out[last] = out[0];
    }
    let mut gone = vec![0.0];
    line.windows(2).for_each(|w| gone.push(gone[gone.len() - 1] + far(w[0], w[1])));
    let at = |n: usize| {
        let to = long * n as f64 / last as f64;
        let i = gone.partition_point(|&g| g < to).clamp(1, line.len() - 1);
        let on = ((to - gone[i - 1]) / (gone[i] - gone[i - 1]).max(1e-9)).clamp(0.0, 1.0);
        press[i - 1] + (press[i] - press[i - 1]) * on
    };
    let press = (0..=last).map(at).collect();
    (out, press)
}

/// How much a line turns on its way, radians.
fn turning(line: &[Xy]) -> f64 {
    let way = |w: &[Xy]| minus(w[1], w[0]);
    let turn = |(a, b): (Xy, Xy)| (a.0 * b.1 - a.1 * b.0).atan2(a.0 * b.0 + a.1 * b.1).abs();
    line.windows(2).map(way).zip(line.windows(2).skip(1).map(way)).map(turn).sum()
}

/// The two points of a blot farthest from each other.
fn ends_of(blot: &[Xy]) -> (Xy, Xy) {
    let farthest = |from: Xy| blot.iter().copied().max_by(|a, b| far(*a, from).total_cmp(&far(*b, from))).unwrap_or(from);
    let one = farthest(blot[0]);
    (one, farthest(one))
}

/// The photo of a letter as it is, with fewer pixels, and as it is seen from farther and farther away.
pub(crate) struct Views {
    whole: (Shot, Pen),
    /// Enough to try things.
    rough: (Shot, Pen),
    afar: [(Shot, Pen); 4],
}

/// The blurs that show the photo from afar. A letter somebody else writes is brought near by the last and the third one.
const AFAR: [f64; 4] = [1.8, 3.0, 2.5, 4.5];

impl Views {
    pub(crate) fn of(shot: &Shot, pen: Pen) -> Self {
        let rough = shot.halved(pen);
        let afar = AFAR.map(|more| {
            let ink = rough.0.blurred(&rough.0.ink, more);
            let (shot, pen) = (Shot { ink, ..rough.0.clone() }, Pen { blur: rough.1.blur.hypot(more), ..rough.1 });
            if more < 3.0 { (shot, pen) } else { shot.halved(pen) }
        });
        Self { whole: (shot.clone(), pen), rough, afar }
    }

    /// Lines moved to where they look like the photo from afar.
    fn seen_afar(&self, lines: Vec<Vec<Xy>>, press: Press, n: usize) -> Fitted {
        let (shot, pen) = &self.afar[n];
        shot.moved(lines, press, *pen, ROUND)
    }

    /// Lines like those to begin with, moved, and with what the photo shows more or less than they do.
    /// `models` are the lines of the same letter as others write it.
    pub(crate) fn fitted(&self, starts: &[Vec<Vec<Xy>>], models: &[Vec<Vec<Xy>>]) -> Option<Fitted> {
        /// So many of what they lead to are mended.
        const BEST: usize = 4;
        let (shot, pen) = &self.rough;
        let mut tried: Vec<Fitted> = starts
            .iter()
            .filter(|lines| !lines.is_empty() && lines.iter().all(|l| l.len() > 1))
            .map(|lines| shot.moved(lines.clone(), even(lines), *pen, 2 * ROUND))
            .collect();
        let first = tried.first()?.lines.clone();
        tried.extend(models.iter().filter_map(|model| self.like(model, &first)));
        tried.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        // what has come to the same is mended once
        tried.dedup_by(|b, a| b.cost - a.cost < 0.4 && b.lines.len() == a.lines.len());
        tried.truncate(BEST);
        let mut mended: Vec<Fitted> = tried.into_iter().map(|f| self.mended(f)).collect();
        mended.sort_by(|a, b| a.cost.total_cmp(&b.cost));
        mended.dedup_by(|b, a| b.cost - a.cost < 0.1 && b.lines.len() == a.lines.len());
        // the last touches may turn the order round
        let least = mended.first()?.cost;
        let good = mended.into_iter().filter(|f| f.cost < least + 6.0);
        let best = good.map(|f| self.whole.0.finished(f, self.whole.1)).min_by(|a, b| a.cost.total_cmp(&b.cost))?;
        Some(self.whole.0.calm(best, self.whole.1))
    }

    /// The lines of a letter as others write it, brought to the place, size and slant of these, and moved.
    fn like(&self, model: &[Vec<Xy>], lines: &[Vec<Xy>]) -> Option<Fitted> {
        let (from, to) = (Spread::of(model)?, Spread::of(lines)?);
        let brought: Vec<Vec<Xy>> = model.iter().map(|l| l.iter().map(|&p| to.at(from.free(p))).collect()).collect();
        // first from afar, where only the whole of it is seen
        let press = even(&brought);
        let far = self.seen_afar(brought, press, 3);
        let nearer = self.seen_afar(far.lines, far.press, 2);
        Some(self.rough.0.moved(nearer.lines, nearer.press, self.rough.1, ROUND))
    }

    /// With lines added where ink is left over, cut where there is none, and without those that explain nothing.
    fn mended(&self, mut now: Fitted) -> Fitted {
        /// So many times at most.
        const TIMES: usize = 6;
        /// So many of what is seen from afar are looked at closely.
        const NEAR: usize = 6;
        /// Of the other ways to go on where lines meet, so many.
        const WAYS: usize = 3;
        /// From here on, a logarithm, a stroke is much wider than the pen.
        const PRESSED_HARD: f64 = 0.2;
        let (shot, pen) = &self.rough;
        for _ in 0..TIMES {
            let drawn = shot.drawn(&now.lines, &now.press, *pen);
            let mut others: Vec<Vec<Vec<Xy>>> = Vec::new();
            others.extend(shot.added(&now.lines, &drawn, *pen));
            // a stroke beside another can hide under one drawn too wide
            if now.press.iter().flatten().any(|by| *by > PRESSED_HARD) {
                others.extend(shot.added(&now.lines, &shot.drawn(&now.lines, &even(&now.lines), *pen), *pen));
            }
            others.extend(shot.cut(&now.lines, &drawn, *pen));
            others.extend(joined(&now.lines, 5.0 * pen.half).into_iter().map(|(_, lines)| lines));
            others.extend((0..now.lines.len()).filter(|_| now.lines.len() > 1).map(|n| {
                let mut less = now.lines.clone();
                less.remove(n);
                less
            }));
            // all of them are looked at from afar, and the most promising ones moved
            let seen = |f: Fitted| Fitted { cost: shot.cost(&f.lines, &f.press, *pen), ..f };
            let near: Vec<Fitted> = others
                .into_iter()
                .filter(|lines| !lines.is_empty())
                .map(|lines| (now.press_on(&lines, *pen), lines))
                .flat_map(|(press, lines)| [0, 1].map(|n| self.seen_afar(lines.clone(), press.clone(), n)))
                .map(seen)
                .collect();
            let least = now.cost - 0.5;
            let best = |mut near: Vec<Fitted>, most: usize| {
                near.sort_by(|a, b| a.cost.total_cmp(&b.cost));
                let moved = near.into_iter().take(most).map(|f| shot.moved(f.lines, f.press, *pen, ROUND));
                moved.min_by(|a, b| a.cost.total_cmp(&b.cost)).filter(|b| b.cost < least)
            };
            // where lines meet, they may go on in another way. That covers the same ink: there is nothing to see from afar
            let ways = || -> Vec<Fitted> {
                let ways = regrouped(&now.lines, pen.half).into_iter().chain(parted(&now.lines, pen.half));
                let ways = ways.chain(led(&now.lines, pen.half));
                ways.map(|lines| seen(Fitted { press: now.press_on(&lines, *pen), lines, cost: 0.0 })).collect()
            };
            let better = best(near, NEAR).or_else(|| best(ways(), WAYS));
            let Some(better) = better else { break };
            now = better;
        }
        now
    }
}

impl Shot {
    /// Moved until nothing changes any more, with its rings closed and its ends led to where they belong.
    fn finished(&self, rough: Fitted, pen: Pen) -> Fitted {
        let whole = self.closed(self.moved(rough.lines, rough.press, pen, 3 * ROUND), pen);
        self.ended(self.moved(whole.lines, whole.press, pen, 3 * ROUND), pen)
    }

    /// The lines without the trembling that a blurred photo does not show: where it leaves a choice, the pen went smoothly.
    /// Lines are found while bends cost little, or else a stroke would be missed for its corners; now they cost more.
    fn calm(&self, found: Fitted, pen: Pen) -> Fitted {
        /// How far they are smoothed before they are moved, in the blur of the photo: corners come back by themselves.
        const SMOOTHER: [f64; 4] = [2.4, 1.6, 0.9, 0.0];
        let stiff = Self { stiff: STIFF / self.sure, ..self.clone() };
        let ways = SMOOTHER.map(|smoother| {
            let smooth = |l: &Vec<Xy>| if smoother > 0.0 { evenly(&smoothed(l, smoother * pen.blur), STEP) } else { l.clone() };
            let lines: Vec<Vec<Xy>> = found.lines.iter().map(smooth).collect();
            let press = found.press_on(&lines, pen);
            let calm = stiff.moved(lines, press, pen, 3 * ROUND);
            Fitted { cost: self.cost(&calm.lines, &calm.press, pen), ..calm }
        });
        // where the photo is sharp it speaks for the corners as they were found
        let trembling = |f: &Fitted| f.cost + TURN / self.sure * f.lines.iter().map(|l| turning(l)).sum::<f64>();
        ways.into_iter().chain([found]).min_by(|a, b| trembling(a).total_cmp(&trembling(b))).expect("there are some")
    }

    /// Whether the photo shows ink all the way from one place to another, as much as in the middle of a line.
    fn inked(&self, from: Xy, to: Xy, pen: Pen) -> bool {
        let dark = self.drawn(&[vec![from, to]], &[vec![0.0; 2]], pen).dark * pen.peak();
        evenly(&[from, to], 1.0).into_iter().all(|(x, y)| {
            let pixel = |v: f64| ((v - self.middle(0)) / self.px).round().max(0.0) as usize;
            let (x, y) = (pixel(x), pixel(y));
            x < self.width && y < self.height && self.ink[y * self.width + x] > INKED * dark
        })
    }

    /// The lines with ends led together that only just miss each other, where the photo does not speak against it.
    fn closed(&self, mut now: Fitted, pen: Pen) -> Fitted {
        loop {
            let misfit = self.misfit(&now.lines, &now.press, pen);
            let better = joined(&now.lines, 3.5 * pen.half)
                .into_iter()
                .map(|((a, b), lines)| (self.inked(a, b, pen), self.moved(lines.clone(), now.press_on(&lines, pen), pen, ROUND)))
                .filter(|(_, b)| b.cost < now.cost + GAP)
                .filter(|(inked, b)| *inked || self.misfit(&b.lines, &b.press, pen) < misfit + AGAINST)
                .map(|(_, b)| b)
                .min_by(|a, b| a.cost.total_cmp(&b.cost));
            let Some(better) = better else { return now };
            now = better;
        }
    }

    /// The lines with their ends put right: without the little hook where the pen has rested, and led on to a line they head
    /// for and nearly reach. Both only where the photo does not speak against it.
    fn ended(&self, whole: Fitted, pen: Pen) -> Fitted {
        let misfit = |lines: &[Vec<Xy>]| self.misfit(lines, &whole.press_on(lines, pen), pen);
        let mut lines = whole.lines.clone();
        let mut now = misfit(&lines);
        for n in 0..lines.len() {
            if is_ring(&lines[n]) {
                continue;
            }
            for back in [false, true] {
                if back {
                    lines[n].reverse();
                }
                if let Some(less) = unhooked(&lines[n], 2.2 * pen.half) {
                    let hooked = std::mem::replace(&mut lines[n], less);
                    let then = misfit(&lines);
                    if then < now + HOOK {
                        now = then;
                    } else {
                        lines[n] = hooked;
                    }
                }
                let others = lines.iter().enumerate().filter(|(i, _)| *i != n).map(|(_, l)| l.as_slice());
                if let Some((to, onwards)) = ahead(&lines[n], others, pen) {
                    lines[n].push(to);
                    let then = misfit(&lines);
                    // for a line to turn back at its end the photo has to speak
                    let end = lines[n][lines[n].len() - 2];
                    if then < now + AGAINST && (onwards || self.inked(end, to, pen)) {
                        now = then;
                    } else {
                        lines[n].pop();
                    }
                }
                if back {
                    lines[n].reverse();
                }
            }
        }
        let press = whole.press_on(&lines, pen);
        Fitted { cost: self.cost(&lines, &press, pen), press, lines }
    }

    /// The pixels that hang together where a drawing is wrong, if there are so many: the three largest blots.
    fn blots(&self, wrong: impl Fn(usize) -> bool, least: f64) -> Vec<Vec<Xy>> {
        let wrong: Vec<bool> = (0..self.ink.len()).map(|i| self.weight[i] > 0.0 && wrong(i)).collect();
        let place = |(x, y): (usize, usize)| (self.middle(x), self.middle(y));
        let mut out: Vec<Vec<Xy>> = crate::blobs::blobs(&wrong, self.width)
            .iter()
            .map(|b| b.runs.iter().flat_map(|&(y, from, to)| (from..to).map(move |x| (x, y))).map(place).collect())
            .filter(|b: &Vec<Xy>| b.len() as f64 * self.px * self.px > least)
            .collect();
        out.sort_by_key(|b| std::cmp::Reverse(b.len()));
        out.truncate(3);
        out
    }

    /// The lines with one more, or with one that goes on, where there is ink they do not cover.
    fn added(&self, lines: &[Vec<Xy>], drawn: &Drawn, pen: Pen) -> Vec<Vec<Vec<Xy>>> {
        let mut out = Vec::new();
        for blot in self.blots(|i| self.off(drawn, i) < -0.22, 0.5 * pen.half * pen.half) {
            let beside = |p: Xy| lines.iter().map(|l| nearest(l, p)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((0.0, p));
            let Some(tip) = blot.iter().copied().max_by(|a, b| beside(*a).0.total_cmp(&beside(*b).0)) else { continue };
            let (_, root) = beside(tip);
            if far(tip, root) > 1.0 {
                let mut more = lines.to_vec();
                more.push(vec![root, tip]);
                out.push(more);
            }
            for (n, line) in lines.iter().enumerate().filter(|(_, l)| !is_ring(l)) {
                for back in [false, true] {
                    let end = if back { line[0] } else { line[line.len() - 1] };
                    if far(end, tip) < 5.0 * pen.half {
                        let mut on = lines.to_vec();
                        if back {
                            on[n].insert(0, tip);
                        } else {
                            on[n].push(tip);
                        }
                        out.push(on);
                    }
                }
            }
            let (a, b) = ends_of(&blot);
            if far(a, b) > 2.0 * pen.half {
                let mut more = lines.to_vec();
                more.push(vec![a, b]);
                out.push(more);
            }
        }
        out
    }

    /// The lines without the part that goes over paper.
    fn cut(&self, lines: &[Vec<Xy>], drawn: &Drawn, pen: Pen) -> Vec<Vec<Vec<Xy>>> {
        let mut out = Vec::new();
        for blot in self.blots(|i| self.off(drawn, i) > 0.18, 0.35 * pen.half * pen.half) {
            let count = blot.len() as f64;
            let middle = blot.iter().fold((0.0, 0.0), |m, p| plus(m, *p, 1.0 / count));
            for (n, line) in lines.iter().enumerate() {
                if nearest(line, middle).0 > 1.5 * pen.half {
                    continue;
                }
                for reach in [1.0, 1.8] {
                    let parts = without(line, middle, reach * pen.half);
                    let mut less = lines.to_vec();
                    less.remove(n);
                    less.extend(parts.into_iter().filter(|p| length(p) > pen.half));
                    out.push(less);
                }
            }
        }
        out
    }
}

/// Which way a line goes at its last point.
fn heading(line: &[Xy], over: f64) -> Xy {
    let end = line[line.len() - 1];
    let before = line.iter().rev().copied().find(|&p| far(p, end) >= over).unwrap_or(line[0]);
    let way = minus(end, before);
    let long = way.0.hypot(way.1).max(1e-9);
    (way.0 / long, way.1 / long)
}

/// A line without its end where that turns back within so short a way.
fn unhooked(line: &[Xy], reach: f64) -> Option<Vec<Xy>> {
    let mut long = 0.0;
    for i in (1..line.len() - 1).rev() {
        long += far(line[i], line[i + 1]);
        if long > reach {
            return None;
        }
        let (on, off) = (heading(&line[..=i], 4.0), minus(line[line.len() - 1], line[i]));
        if on.0 * off.0 + on.1 * off.1 < 0.1 * off.0.hypot(off.1) && length(&line[..=i]) > 2.0 * reach {
            return Some(line[..=i].to_vec());
        }
    }
    None
}

/// The place on another line, or on an earlier part of its own, that a line all but reaches, and whether that
/// lies ahead of it.
fn ahead<'a>(line: &'a [Xy], others: impl Iterator<Item = &'a [Xy]>, pen: Pen) -> Option<(Xy, bool)> {
    let end = line[line.len() - 1];
    let way = heading(line, 1.5 * pen.half);
    // of its own line what comes just before the end does not count
    let mut own = evenly(line, 1.0);
    own.truncate(own.len().saturating_sub((6.0 * pen.half) as usize));
    let mine = (own.len() > 1).then(|| nearest(&own, end));
    others
        .map(|l| nearest(l, end))
        .chain(mine)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .filter(|&(d, to)| {
            let on = minus(to, end);
            d > 0.3 && d < 3.4 * pen.half && on.0 * way.0 + on.1 * way.1 > -0.8 * d
        })
        .map(|(_, to)| {
            let on = minus(to, end);
            (to, on.0 * way.0 + on.1 * way.1 > 0.0)
        })
}

/// Two ends of lines, and the lines when those are led together.
type Joined = ((Xy, Xy), Vec<Vec<Xy>>);

/// The lines with two of their free ends that are this close to each other led together, and where those ends are.
fn joined(lines: &[Vec<Xy>], most: f64) -> Vec<Joined> {
    let ends: Vec<(usize, bool)> =
        lines.iter().enumerate().filter(|(_, l)| !is_ring(l)).flat_map(|(n, _)| [(n, false), (n, true)]).collect();
    let end = |(n, last): (usize, bool)| if last { lines[n][lines[n].len() - 1] } else { lines[n][0] };
    let mut out = Vec::new();
    for (i, &a) in ends.iter().enumerate() {
        for &b in &ends[i + 1..] {
            let gap = far(end(a), end(b));
            if gap > most {
                continue;
            }
            let mut together = lines.to_vec();
            if a.0 == b.0 {
                if length(&lines[a.0]) > 2.0 * gap {
                    together[a.0].push(lines[a.0][0]);
                    out.push(((end(a), end(b)), together));
                }
                continue;
            }
            let (mut first, mut second) = (lines[a.0].clone(), lines[b.0].clone());
            if !a.1 {
                first.reverse();
            }
            if b.1 {
                second.reverse();
            }
            first.extend(second);
            together[a.0] = first;
            together.remove(b.0);
            out.push(((end(a), end(b)), together));
        }
    }
    out
}

/// The other ways to go on where two lines meet: each takes the rest of the other one, forwards or backwards.
/// Where a line goes back over itself then, that is left out.
fn regrouped(lines: &[Vec<Xy>], half: f64) -> Vec<Vec<Vec<Xy>>> {
    let mut out = Vec::new();
    for a in 0..lines.len() {
        for b in a + 1..lines.len() {
            let (one, two) = (&lines[a], &lines[b]);
            if is_ring(one) || is_ring(two) {
                continue;
            }
            let pairs = (0..one.len()).flat_map(|i| (0..two.len()).map(move |j| (i, j)));
            let Some((i, j)) = pairs.min_by(|&(i, j), &(k, l)| far(one[i], two[j]).total_cmp(&far(one[k], two[l]))) else {
                continue;
            };
            if far(one[i], two[j]) > 3.0 * half {
                continue;
            }
            // all four go from where the lines meet
            let back = |line: &[Xy]| line.iter().rev().copied().collect::<Vec<Xy>>();
            let (one, two) = ([back(&one[..=i]), one[i..].to_vec()], [back(&two[..=j]), two[j..].to_vec()]);
            for (c, d) in [(0, 1), (1, 0)] {
                let led = |from: &[Xy], on: &[Xy]| [back(from), on.to_vec()].concat();
                let pair = [led(&one[0], &two[c]), led(&one[1], &two[d])];
                let straight = pair.clone().map(|line| unfolded(&line, 1.5 * half).unwrap_or(line));
                let mut ways = vec![pair];
                if ways[0] != straight {
                    ways.push(straight);
                }
                for pair in ways {
                    let others = lines.iter().enumerate().filter(|(n, _)| *n != a && *n != b).map(|(_, l)| l.clone());
                    let long = pair.into_iter().filter(|l| length(l) > half);
                    let all: Vec<Vec<Xy>> = others.chain(long).collect();
                    if !all.is_empty() {
                        out.push(all);
                    }
                }
            }
        }
    }
    out
}

/// The lines with one free end led to a line near it: that only gets a branch there, or one of its two parts goes on in
/// the line that was led to it.
fn led(lines: &[Vec<Xy>], half: f64) -> Vec<Vec<Vec<Xy>>> {
    let mut out = Vec::new();
    for (a, line) in lines.iter().enumerate().filter(|(_, l)| !is_ring(l)) {
        for begins in [true, false] {
            let mut from = line.clone();
            if !begins {
                from.reverse();
            }
            for (b, other) in lines.iter().enumerate().filter(|(b, _)| *b != a) {
                let near = |i: &usize| far(other[*i], from[0]);
                let Some(at) = (0..other.len()).min_by(|i, j| near(i).total_cmp(&near(j))) else { continue };
                if near(&at) > 5.0 * half {
                    continue;
                }
                let mut branch = lines.to_vec();
                branch[a] = [&other[at..=at], &from[..]].concat();
                out.push(branch.clone());
                if is_ring(other) || at == 0 || at + 1 == other.len() {
                    continue;
                }
                let back: Vec<Xy> = other[at..].iter().rev().copied().collect();
                for (goes_on, rest) in [(&other[..=at], &other[at..]), (&back[..], &other[..=at])] {
                    let mut all = branch.clone();
                    all[a] = [goes_on, &from[..]].concat();
                    all[b] = rest.to_vec();
                    all.retain(|l| length(l) > half);
                    out.push(all);
                }
            }
        }
    }
    out
}

/// Where a line turns back most sharply, if it does.
fn turn_of(line: &[Xy]) -> Option<usize> {
    let ahead = |&t: &usize| {
        let (a, b) = (minus(line[t], line[t.saturating_sub(2)]), minus(line[(t + 2).min(line.len() - 1)], line[t]));
        (a.0 * b.0 + a.1 * b.1) / (a.0.hypot(a.1) * b.0.hypot(b.1)).max(1e-9)
    };
    (1..line.len().saturating_sub(1)).min_by(|a, b| ahead(a).total_cmp(&ahead(b))).filter(|t| ahead(t) < -0.5)
}

/// A line that turns back over itself without the shorter one of its two ways, all of which is this near to the other.
fn unfolded(line: &[Xy], near: f64) -> Option<Vec<Xy>> {
    let turn = turn_of(line)?;
    let (first, second) = (&line[..=turn], &line[turn..]);
    let (short, long) = if length(first) < length(second) { (first, second) } else { (second, first) };
    short.iter().all(|&p| nearest(long, p).0 < near).then(|| long.to_vec())
}

/// The lines with one that turns back over itself parted there: one of its two ways has all of it, the other begins
/// where it leaves the first. It may go on in another line then.
fn parted(lines: &[Vec<Xy>], half: f64) -> Vec<Vec<Vec<Xy>>> {
    let mut out = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        let Some(turn) = turn_of(line) else { continue };
        let back: Vec<Xy> = line[..=turn].iter().rev().copied().collect();
        let on = line[turn..].to_vec();
        for (whole, other) in [(&back, &on), (&on, &back)] {
            let Some(leaves) = other.iter().position(|&p| nearest(whole, p).0 > 1.5 * half) else { continue };
            let mut all = lines.to_vec();
            all[n] = whole.clone();
            all.push(other[leaves.saturating_sub(1)..].to_vec());
            all.retain(|l| l.len() > 1 && length(l) > half);
            out.extend(joined(&all, 5.0 * half).into_iter().map(|(_, lines)| lines));
            out.push(all);
        }
    }
    out
}

/// What is left of a line without what is near a place.
fn without(line: &[Xy], place: Xy, reach: f64) -> Vec<Vec<Xy>> {
    let mut points = evenly(line, 1.0);
    if is_ring(line) {
        // begun at the gap it is one line
        points.pop();
        let at = (0..points.len()).min_by(|&i, &j| far(points[i], place).total_cmp(&far(points[j], place))).unwrap_or(0);
        points.rotate_left(at);
        points.push(points[0]);
    }
    let parts = points.split(|&p| far(p, place) < reach).filter(|part| part.len() > 1);
    parts.map(<[Xy]>::to_vec).collect()
}

/// How the pen shows in the photo by which these letters look most like their lines.
pub(crate) fn pen_of(letters: &[(Shot, Vec<Vec<Xy>>)], first: Pen) -> Pen {
    let all = |pen: Pen, letters: &[(&Shot, Fitted)]| {
        let costs = in_parallel(letters.len(), |i| letters[i].0.cost(&letters[i].1.lines, &letters[i].1.press, pen));
        costs.iter().sum::<f64>()
    };
    let mut pen = first;
    let first = |lines: &Vec<Vec<Xy>>| Fitted { lines: lines.clone(), press: even(lines), cost: 0.0 };
    let mut moved: Vec<(&Shot, Fitted)> = letters.iter().map(|(shot, lines)| (shot, first(lines))).collect();
    for round in 0..3 {
        let fits = in_parallel(moved.len(), |i| {
            let (shot, Fitted { lines, press, .. }) = &moved[i];
            shot.moved(lines.clone(), press.clone(), pen, ROUND)
        });
        moved.iter_mut().zip(fits).for_each(|(m, fit)| m.1 = fit);
        let mut cost = all(pen, &moved);
        let mut by = [0.25, 0.12, 0.06][round];
        while by > 0.02 {
            let near =
                [(1.0 + by, 1.0), (1.0 - by, 1.0), (1.0, 1.0 + by), (1.0, 1.0 - by), (1.0 + by, 1.0 - by), (1.0 - by, 1.0 + by)];
            let tried = near.map(|(half, blur)| {
                let pen = Pen { half: (pen.half * half).clamp(2.0, 9.0), blur: (pen.blur * blur).clamp(0.6, 6.0) };
                (all(pen, &moved), pen)
            });
            match tried.into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).filter(|t| t.0 < cost) {
                Some(better) => (cost, pen) = better,
                None => by /= 2.0,
            }
        }
    }
    pen
}

#[cfg(test)]
mod tests {
    use super::*;

    const PEN: Pen = Pen { half: 3.0, blur: 1.8 };

    /// What a photo of these lines shows.
    fn shot(lines: &[Vec<Xy>]) -> Shot {
        let paper = Shot::new((0, 0), 70, 70, vec![0.0; 4900], vec![1.0; 4900]);
        let ink = paper.drawn(lines, &even(lines), PEN).ink;
        Shot { ink, ..paper }
    }

    fn off(lines: &[Vec<Xy>], truth: &[Vec<Xy>]) -> f64 {
        let one_way = |from: &[Vec<Xy>], to: &[Vec<Xy>]| {
            let points = from.iter().flat_map(|l| evenly(l, 1.0));
            points.map(|p| to.iter().map(|l| nearest(l, p).0).fold(f64::INFINITY, f64::min)).fold(0.0, f64::max)
        };
        one_way(lines, truth).max(one_way(truth, lines))
    }

    /// The stem of a "k", and its arms.
    fn k() -> Vec<Vec<Xy>> {
        vec![vec![(25.0, 12.0), (18.0, 55.0)], vec![(46.0, 12.0), (22.0, 34.0), (44.0, 54.0)]]
    }

    #[test]
    fn a_point_and_the_pen_go_the_way_the_cost_falls() {
        let seen = shot(&k());
        let lines = vec![vec![(24.0, 14.0), (21.0, 30.0), (19.0, 52.0)], vec![(45.0, 15.0), (24.0, 35.0), (42.0, 52.0)]];
        let press = vec![vec![0.1, -0.2, 0.0], vec![0.0, 0.1, -0.3]];
        let (_, ways, presses) = seen.slope(&lines, &press, PEN);
        // how dark the ink is follows from the lines, too; that hardly matters
        let dark = seen.drawn(&lines, &press, PEN).dark;
        let cost = |lines: &[Vec<Xy>], press: &[Vec<f64>]| {
            let drawn = Drawn { dark, ..seen.drawn(lines, press, PEN) };
            seen.data(&drawn) + shape(lines, 1.0, None) + pressing(press, None)
        };
        let alike = |measured: f64, told: f64| (measured - told).abs() < 0.1 * measured.abs().max(told.abs()) + 0.4;
        for (n, i) in [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)] {
            for (dx, dy) in [(0.01, 0.0), (0.0, 0.01)] {
                let by = |by: f64| {
                    let mut lines = lines.clone();
                    lines[n][i] = plus(lines[n][i], (dx, dy), by);
                    cost(&lines, &press)
                };
                let (measured, told) = ((by(1.0) - by(-1.0)) / 0.02, (ways[n][i].0 * dx + ways[n][i].1 * dy) * 100.0);
                assert!(alike(measured, told), "{n} {i}: {measured} {told}");
            }
            let by = |by: f64| {
                let mut press = press.clone();
                press[n][i] += by;
                cost(&lines, &press)
            };
            let (measured, told) = ((by(0.002) - by(-0.002)) / 0.004, presses[n][i]);
            assert!(alike(measured, told), "{n} {i} pressed: {measured} {told}");
        }
    }

    #[test]
    fn a_stroke_pressed_harder_and_harder_is_one_line() {
        let line = vec![vec![(20.0, 12.0), (25.0, 24.0), (30.0, 36.0), (35.0, 48.0), (40.0, 58.0)]];
        let press = vec![vec![-0.7, -0.4, 0.0, 0.3, 0.5]];
        let paper = Shot::new((0, 0), 70, 70, vec![0.0; 4900], vec![1.0; 4900]);
        let seen = Shot { ink: paper.drawn(&line, &press, PEN).ink, ..paper };
        // as the skeleton finds it: its thin beginning is lost
        let found = Views::of(&seen, PEN).fitted(&[vec![vec![(29.0, 34.0), (40.0, 58.0)]]], &[]).expect("it is there");
        assert!(found.lines.len() == 1 && off(&found.lines, &line) < 1.5, "{}: {:?}", off(&found.lines, &line), found.lines);
    }

    #[test]
    fn lines_near_the_ink_are_drawn_to_it() {
        let seen = shot(&k());
        let start = vec![vec![(22.0, 15.0), (22.0, 50.0)], vec![(43.0, 15.0), (25.0, 30.0), (41.0, 50.0)]];
        let found = Views::of(&seen, PEN).fitted(&[start], &[]).expect("it is there");
        assert!(off(&found.lines, &k()) < 1.5, "{}: {:?}", off(&found.lines, &k()), found.lines);
    }

    #[test]
    fn a_stroke_that_was_lost_is_found_again() {
        // the stem ends where the arms begin
        let start = vec![vec![(46.0, 12.0), (24.0, 34.0), (18.0, 55.0)], vec![(22.0, 36.0), (44.0, 54.0)]];
        let found = Views::of(&shot(&k()), PEN).fitted(&[start], &[]).expect("it is there");
        assert!(off(&found.lines, &k()) < 1.8, "{}: {:?}", off(&found.lines, &k()), found.lines);
    }

    #[test]
    fn a_gap_that_the_photo_does_not_show_is_closed() {
        let round: Vec<Xy> = (0..=24)
            .map(|i| f64::from(i) / 24.0 * std::f64::consts::TAU)
            .map(|a| (35.0 + 15.0 * a.cos(), 35.0 + 20.0 * a.sin()))
            .collect();
        let mut ring = vec![round.clone()];
        ring[0][24] = ring[0][0];
        // the middle of the line is missing over somewhat more than its width
        let open = vec![round[1..23].to_vec()];
        let found = Views::of(&shot(&ring), PEN).fitted(&[open], &[]).expect("it is there");
        assert!(found.lines.len() == 1 && is_ring(&found.lines[0]), "{:?}", found.lines);
        // one that it does show stays
        let wide = vec![round[2..21].to_vec()];
        let found = Views::of(&shot(&wide), PEN).fitted(&[vec![round]], &[]).expect("it is there");
        assert!(found.lines.iter().all(|l| !is_ring(l)), "{:?}", found.lines);
    }

    #[test]
    fn a_line_is_led_on_to_the_one_it_all_but_reaches() {
        let bar = vec![(20.0, 35.0), (43.0, 35.0)];
        let stem = vec![(49.0, 15.0), (49.0, 55.0)];
        let whole = vec![vec![(20.0, 35.0), (49.0, 35.0)], stem.clone()];
        let fitted = |lines: Vec<Vec<Xy>>| Fitted { press: even(&lines), lines, cost: 0.0 };
        let ended = shot(&whole).ended(fitted(vec![bar, stem]), PEN).lines;
        assert!(far(ended[0][ended[0].len() - 1], (49.0, 35.0)) < 0.1, "{ended:?}");
        // the end of a stem beside another line is no such end
        let two = vec![vec![(30.0, 55.0), (30.0, 20.0)], vec![(38.0, 15.0), (38.0, 55.0)]];
        assert_eq!(shot(&two).ended(fitted(two.clone()), PEN).lines, two);
    }

    #[test]
    fn a_little_hook_at_the_end_is_left_out() {
        let hooked = [(20.0, 20.0), (30.0, 30.0), (40.0, 40.0), (50.0, 50.0), (47.0, 46.0)];
        assert_eq!(unhooked(&hooked, 6.0).as_deref(), Some(&hooked[..4]));
        // a tail that is long enough to have been meant stays
        let tail = [(20.0, 20.0), (30.0, 30.0), (40.0, 40.0), (50.0, 50.0), (60.0, 40.0)];
        assert_eq!(unhooked(&tail, 6.0), None);
    }

    #[test]
    fn what_is_open_does_not_stay_closed() {
        let open = vec![vec![
            (20.0, 20.0),
            (30.0, 12.0),
            (42.0, 17.0),
            (38.0, 28.0),
            (31.0, 31.0),
            (42.0, 40.0),
            (36.0, 54.0),
            (18.0, 55.0),
        ]];
        let mut closed = open.clone();
        closed[0].insert(0, (31.0, 31.0));
        let found = Views::of(&shot(&open), PEN).fitted(&[closed], &[]).expect("it is there");
        assert!(off(&found.lines, &open) < 2.0, "{}: {:?}", off(&found.lines, &open), found.lines);
    }
}
