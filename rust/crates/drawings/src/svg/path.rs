//! The pieces of a path as `svgelements` 1.9.6 makes them: the path data read, shapes made paths, and the points and
//! lengths of curves and arcs.

use vecscribe_geometry::python::{cos_sin, hypot, modulo};

use super::values::{ERROR, Fail, Matrix, TAU, float_end, float_of, value_error};

/// A point of `svgelements`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct P {
    pub(super) x: f64,
    pub(super) y: f64,
}

pub(super) fn p(x: f64, y: f64) -> P {
    P { x, y }
}

/// `Point.__eq__`: within `ERROR`.
fn near(a: P, b: P) -> bool {
    (a.x - b.x).abs() <= ERROR && (a.y - b.y).abs() <= ERROR
}

/// `Point.distance`.
fn distance(a: P, b: P) -> f64 {
    let (dx, dy) = (a.x - b.x, a.y - b.y);
    (dx * dx + dy * dy).sqrt()
}

/// `abs(a - b)`: `math.hypot`.
fn gap(a: P, b: P) -> f64 {
    hypot(a.x - b.x, a.y - b.y)
}

/// `2 * point`: a product of complex numbers.
fn twice(a: P) -> P {
    p(a.x * 2.0 - a.y * 0.0, a.x * 0.0 + a.y * 2.0)
}

fn none() -> Fail {
    Fail::Other("TypeError", "cannot unpack non-iterable NoneType object".to_owned())
}

/// An arc of an ellipse by its centre, the ends of its radii and its sweep (radians).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Arc {
    center: P,
    prx: P,
    pry: P,
    sweep: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Move,
    Line,
    Close,
    Quad(Option<P>),
    Cubic(Option<P>, Option<P>),
    Arc(Arc),
}

/// A piece of a path.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Seg {
    pub(super) kind: Kind,
    pub(super) start: Option<P>,
    pub(super) end: Option<P>,
}

fn seg(kind: Kind, start: Option<P>, end: Option<P>) -> Seg {
    Seg { kind, start, end }
}

impl Arc {
    fn rx(&self) -> f64 {
        distance(self.center, self.prx)
    }

    fn ry(&self) -> f64 {
        distance(self.center, self.pry)
    }

    fn rotation(&self) -> f64 {
        (self.prx.y - self.center.y).atan2(self.prx.x - self.center.x)
    }

    fn angle_at(&self, q: P) -> f64 {
        (q.y - self.center.y).atan2(q.x - self.center.x)
    }

    fn point_at_t(&self, t: f64) -> P {
        let rotation = self.rotation();
        let (a, b, cx, cy) = (self.rx(), self.ry(), self.center.x, self.center.y);
        let (cos_rot, sin_rot) = cos_sin(rotation);
        let (cos_t, sin_t) = cos_sin(t);
        p(cx + a * cos_t * cos_rot - b * sin_t * sin_rot, cy + a * cos_t * sin_rot + b * sin_t * cos_rot)
    }

    /// `t` of an angle around the centre, as `t_at_point` and `point_at_angle` find it.
    fn t_of(&self, angle: f64) -> f64 {
        let (a, b) = (self.rx(), self.ry());
        let mut t = (a * angle.tan()).atan2(b);
        let (quarter, three) = (TAU / 4.0, 3.0 * (TAU / 4.0));
        let around = modulo(angle.abs(), TAU);
        if three >= around && around > quarter {
            t += TAU / 2.0;
        }
        t
    }

    fn start_t(&self, start: P) -> f64 {
        let angle = self.angle_at(start) - self.rotation();
        let on = if self.rx() == self.ry() { self.point_at_t(angle) } else { self.point_at_t(self.t_of(angle)) };
        self.t_of(self.angle_at(on) - self.rotation())
    }

    /// `_svg_parameterize`: the arc of the path data.
    fn of_svg(start: P, rx: f64, ry: f64, rotation: f64, large: bool, sweep_flag: bool, end: P) -> Result<Self, Fail> {
        if near(start, end) || rx == 0.0 || ry == 0.0 {
            return Ok(Self { center: start, prx: start, pry: start, sweep: 0.0 });
        }
        let (mut rx, mut ry) = (rx, ry);
        let (cosr, sinr) = cos_sin(rotation.to_radians_python());
        let (dx, dy) = ((start.x - end.x) / 2.0, (start.y - end.y) / 2.0);
        let x1prim = cosr * dx + sinr * dy;
        let x1prim_sq = x1prim * x1prim;
        let y1prim = -sinr * dx + cosr * dy;
        let y1prim_sq = y1prim * y1prim;
        let (mut rx_sq, mut ry_sq) = (rx * rx, ry * ry);
        let radius_check = (x1prim_sq / rx_sq) + (y1prim_sq / ry_sq);
        if radius_check > 1.0 {
            rx *= radius_check.sqrt();
            ry *= radius_check.sqrt();
            rx_sq = rx * rx;
            ry_sq = ry * ry;
        }
        let (t1, t2) = (rx_sq * y1prim_sq, ry_sq * x1prim_sq);
        if t1 + t2 == 0.0 {
            return Err(Fail::Other("ZeroDivisionError", "float division by zero".to_owned()));
        }
        let mut c = ((rx_sq * ry_sq - t1 - t2) / (t1 + t2)).abs().sqrt();
        if large == sweep_flag {
            c = -c;
        }
        let cxprim = c * rx * y1prim / ry;
        let cyprim = -c * ry * x1prim / rx;
        let center = p(
            (cosr * cxprim - sinr * cyprim) + ((start.x + end.x) / 2.0),
            (sinr * cxprim + cosr * cyprim) + ((start.y + end.y) / 2.0),
        );
        let (ux, uy) = ((x1prim - cxprim) / rx, (y1prim - cyprim) / ry);
        let (vx, vy) = ((-x1prim - cxprim) / rx, (-y1prim - cyprim) / ry);
        let n = ((ux * ux + uy * uy) * (vx * vx + vy * vy)).sqrt();
        if n == 0.0 {
            return Err(Fail::Other("ZeroDivisionError", "float division by zero".to_owned()));
        }
        let d = ((ux * vx + uy * vy) / n).clamp(-1.0, 1.0);
        let mut delta = d.acos() * (180.0 / std::f64::consts::PI);
        if (ux * vy - uy * vx) < 0.0 {
            delta = -delta;
        }
        delta = modulo(delta, 360.0);
        if !sweep_flag {
            delta -= 360.0;
        }
        let mut turn = Matrix::IDENTITY;
        let angle = TAU * rotation / 360.0;
        if center.x == 0.0 && center.y == 0.0 {
            turn.post_cat(&Matrix::rotation(angle));
        } else {
            let mut m = Matrix::IDENTITY;
            m.post_cat(&Matrix { e: -center.x, f: -center.y, ..Matrix::IDENTITY });
            m.post_cat(&Matrix::rotation(angle));
            m.post_cat(&Matrix { e: center.x, f: center.y, ..Matrix::IDENTITY });
            turn.post_cat(&m);
        }
        let moved = |q: P| {
            let (x, y) = turn.apply(q.x, q.y);
            p(x, y)
        };
        Ok(Self {
            center,
            prx: moved(p(center.x + rx, center.y)),
            pry: moved(p(center.x, center.y + ry)),
            sweep: TAU * delta / 360.0,
        })
    }

    /// The arc of a corner of a rounded rectangle: a quarter, from `start` to `end`.
    fn corner(start: P, end: P, rx: f64, ry: f64) -> Self {
        let mut center = p(start.x, end.y);
        let val = (center.y - start.y) * (end.x - center.x) - (center.x - start.x) * (end.y - center.y);
        if !(val != 0.0 && val > 0.0) {
            center = p(end.x, start.y);
        }
        Self { center, prx: p(center.x + rx, center.y), pry: p(center.x, center.y + ry), sweep: TAU / 4.0 }
    }

    /// A quarter of an ellipse around `center`, not turned.
    fn quarter(center: P, rx: f64, ry: f64, sweep: f64) -> Self {
        let polar = |angle: f64, r: f64| {
            let (c, s) = cos_sin(angle);
            p(center.x + c * r, center.y + s * r)
        };
        Self { center, prx: polar(0.0, rx), pry: polar(0.0 + TAU / 4.0, ry), sweep }
    }
}

/// `math.radians`, which multiplies by π/180 once.
trait Radians {
    fn to_radians_python(self) -> f64;
}

impl Radians for f64 {
    fn to_radians_python(self) -> f64 {
        self * (std::f64::consts::PI / 180.0)
    }
}

impl Seg {
    /// `seg.point(t)` of a curve.
    pub(super) fn point(&self, t: f64) -> Result<P, Fail> {
        let (Some(s), Some(e)) = (self.start, self.end) else { return Err(none()) };
        match self.kind {
            Kind::Quad(Some(c)) => {
                let (n, t2) = (1.0 - t, t * t);
                let (n2, nt) = (n * n, n * t);
                Ok(p(n2 * s.x + 2.0 * nt * c.x + t2 * e.x, n2 * s.y + 2.0 * nt * c.y + t2 * e.y))
            }
            Kind::Cubic(Some(c1), Some(c2)) => {
                let t3 = t * t * t;
                let n = 1.0 - t;
                let n3 = n * n * n;
                let (t2n, n2t) = (t * t * n, n * n * t);
                Ok(p(
                    n3 * s.x + 3.0 * (n2t * c1.x + t2n * c2.x) + t3 * e.x,
                    n3 * s.y + 3.0 * (n2t * c1.y + t2n * c2.y) + t3 * e.y,
                ))
            }
            Kind::Arc(arc) => {
                if near(s, e) && arc.sweep == 0.0 {
                    return Ok(s);
                }
                if t == 0.0 {
                    return Ok(s);
                }
                if t == 1.0 {
                    return Ok(e);
                }
                Ok(arc.point_at_t(arc.start_t(s) + arc.sweep * t))
            }
            _ => Err(none()),
        }
    }

    /// `PathSegment.segment_length` with the error asked for and a depth of five at least.
    fn by_halves(&self, from: (f64, P), to: (f64, P), error: f64, depth: u32) -> Result<f64, Fail> {
        let mid = (from.0 + to.0) / 2.0;
        let mid_point = self.point(mid)?;
        let length = gap(to.1, from.1);
        let halves = gap(mid_point, from.1) + gap(to.1, mid_point);
        if (halves - length > error) || depth < 5 {
            return Ok(self.by_halves(from, (mid, mid_point), error, depth + 1)?
                + self.by_halves((mid, mid_point), to, error, depth + 1)?);
        }
        Ok(halves)
    }

    /// `seg.length(error=...)` of a curve.
    pub(super) fn length(&self, error: f64) -> Result<f64, Fail> {
        let whole = || -> Result<f64, Fail> { self.by_halves((0.0, self.point(0.0)?), (1.0, self.point(1.0)?), error, 0) };
        match self.kind {
            Kind::Quad(c) => {
                let (Some(s), Some(e), Some(c)) = (self.start, self.end, c) else { return Err(none()) };
                let c2 = twice(c);
                let a = p(s.x - c2.x + e.x, s.y - c2.y + e.y);
                let b = twice(p(c.x - s.x, c.y - s.y));
                Ok(quad_length(a, b))
            }
            Kind::Cubic(..) => whole(),
            Kind::Arc(arc) => {
                if arc.sweep == 0.0 {
                    return Ok(0.0);
                }
                let (a, b) = (arc.rx(), arc.ry());
                if (a - b).abs() < ERROR {
                    return Ok((arc.rx() * arc.sweep).abs());
                }
                whole()
            }
            _ => Ok(0.0),
        }
    }
}

/// The length of a quadratic Bézier curve in closed form, or by the fallbacks of `svgelements` when that fails.
fn quad_length(a: P, b: P) -> f64 {
    let exact = || -> Option<f64> {
        let big_a = 4.0 * (a.x * a.x + a.y * a.y);
        let big_b = 4.0 * (a.x * b.x + a.y * b.y);
        let big_c = b.x * b.x + b.y * b.y;
        let root = |v: f64| if v < 0.0 { None } else { Some(v.sqrt()) };
        let sabc = 2.0 * root(big_a + big_b + big_c)?;
        let a2 = root(big_a)?;
        let a32 = 2.0 * big_a * a2;
        let c2 = 2.0 * root(big_c)?;
        if a2 == 0.0 {
            return None;
        }
        let ba = big_b / a2;
        if ba + c2 == 0.0 || 4.0 * a32 == 0.0 {
            return None;
        }
        let inner = (2.0 * a2 + ba + sabc) / (ba + c2);
        if inner <= 0.0 {
            return None;
        }
        Some((a32 * sabc + a2 * big_b * (sabc - c2) + (4.0 * big_c * big_a - big_b * big_b) * inner.ln()) / (4.0 * a32))
    };
    exact().unwrap_or_else(|| {
        let (size_a, size_b) = (hypot(a.x, a.y), hypot(b.x, b.y));
        if size_a < 1e-10 {
            size_b
        } else {
            let k = size_b / size_a;
            if k >= 2.0 { size_b - size_a } else { size_a * (k * k / 2.0 - k + 1.0) }
        }
    })
}

/// A path being made: what `Path` of `svgelements` keeps.
#[derive(Debug, Clone, Default)]
pub(super) struct Path {
    pub(super) segs: Vec<Seg>,
}

/// A coordinate pair of the path data, or `z` where one was expected.
#[derive(Clone, Copy)]
enum Coord {
    At(P),
    Z,
}

impl Path {
    fn current(&self) -> Option<P> {
        self.segs.last().and_then(|s| s.end)
    }

    fn z_point(&self) -> Option<P> {
        if let Some(m) = self.segs.iter().rev().find(|s| s.kind == Kind::Move) {
            return m.end.or_else(|| self.segs.first().and_then(|s| s.end));
        }
        self.segs.first().and_then(|s| s.end)
    }

    fn smooth_point(&self) -> Result<Option<P>, Fail> {
        let Some(last) = self.segs.last() else { return Ok(None) };
        let start = self.current();
        let control = match last.kind {
            Kind::Quad(c) => c,
            Kind::Cubic(_, c2) => c2,
            _ => return Ok(start),
        };
        match (control, start) {
            (Some(c), Some(s)) => Ok(Some(p(s.x + (s.x - c.x), s.y + (s.y - c.y)))),
            _ => Err(Fail::Other("AttributeError", "'NoneType' object has no attribute 'reflected_across'".to_owned())),
        }
    }

    fn at(&self, c: Coord) -> Option<P> {
        match c {
            Coord::At(q) => Some(q),
            Coord::Z => self.z_point(),
        }
    }

    /// `Path.append`: joined to the piece before it.
    pub(super) fn append(&mut self, s: Seg) {
        self.segs.push(s);
        let n = self.segs.len();
        if n >= 2 {
            let (first, second) = (self.segs[n - 2], self.segs[n - 1]);
            match (first.end, second.start) {
                (Some(e), None) => self.segs[n - 1].start = Some(e),
                (None, Some(s)) => self.segs[n - 2].end = Some(s),
                (Some(e), Some(s)) if !near(e, s) => self.segs[n - 1].start = Some(e),
                _ => {}
            }
        }
        if s.kind == Kind::Close {
            let to = self.segs[..n].iter().rev().find(|x| x.kind == Kind::Move).map_or_else(|| self.segs[0].end, |m| m.end);
            self.segs[n - 1].end = to;
        }
    }

    fn line(&mut self, to: Coord) {
        let s = seg(Kind::Line, self.current(), self.at(to));
        self.append(s);
    }

    /// The path data `d`, as `SVGLexicalParser` reads it; what was read before an error stays.
    pub(super) fn parse(&mut self, d: &str) -> Result<(), Fail> {
        let mut lexer = Lexer { s: d.chars().collect(), pos: 0, inline_close: false };
        lexer.run(self)
    }
}

struct Lexer {
    s: Vec<char>,
    pos: usize,
    /// Whether a `z` stood where a number was expected.
    inline_close: bool,
}

fn skip_char(c: char) -> bool {
    matches!(c, ' ' | ',' | '\t' | '\n' | '\x0c' | '\r')
}

enum Token {
    Float(usize),
    Close,
    Skip(usize),
}

impl Lexer {
    fn token(&self) -> Option<Token> {
        if let Some(end) = float_end(&self.s, self.pos) {
            return Some(Token::Float(end));
        }
        match self.s.get(self.pos) {
            Some('z' | 'Z') => Some(Token::Close),
            Some(c) if skip_char(*c) => {
                let mut end = self.pos;
                while self.s.get(end).is_some_and(|c| skip_char(*c)) {
                    end += 1;
                }
                Some(Token::Skip(end))
            }
            _ => None,
        }
    }

    fn command(&mut self) -> Option<char> {
        while self.pos < self.s.len() {
            let c = self.s[self.pos];
            if "MmZzLlHhVvCcSsQqTtAa".contains(c) {
                self.pos += 1;
                return Some(c);
            }
            if !skip_char(c) {
                return None;
            }
            while self.s.get(self.pos).is_some_and(|c| skip_char(*c)) {
                self.pos += 1;
            }
        }
        None
    }

    fn more(&mut self) -> bool {
        while self.pos < self.s.len() {
            match self.token() {
                None => return false,
                Some(Token::Close) => {
                    self.inline_close = true;
                    return false;
                }
                Some(Token::Skip(end)) => self.pos = end,
                Some(Token::Float(_)) => return true,
            }
        }
        false
    }

    fn number(&mut self) -> Option<f64> {
        while self.pos < self.s.len() {
            match self.token() {
                None => break,
                Some(Token::Close) => {
                    self.inline_close = true;
                    return None;
                }
                Some(Token::Skip(end)) => self.pos = end,
                Some(Token::Float(end)) => {
                    let text: String = self.s[self.pos..end].iter().collect();
                    self.pos = end;
                    return Some(float_of(&text));
                }
            }
        }
        None
    }

    fn flag(&mut self) -> Option<bool> {
        while self.pos < self.s.len() {
            match self.s[self.pos] {
                '0' | '1' => {
                    self.pos += 1;
                    return Some(self.s[self.pos - 1] == '1');
                }
                c if skip_char(c) => {
                    while self.s.get(self.pos).is_some_and(|c| skip_char(*c)) {
                        self.pos += 1;
                    }
                }
                _ => break,
            }
        }
        None
    }

    fn coord(&mut self) -> Result<Option<P>, Fail> {
        let Some(x) = self.number() else { return Ok(None) };
        let Some(y) = self.number() else { return Err(value_error("")) };
        Ok(Some(p(x, y)))
    }

    fn rcoord(&mut self, path: &Path) -> Result<Option<P>, Fail> {
        let Some(q) = self.coord()? else { return Ok(None) };
        Ok(Some(path.current().map_or(q, |c| p(q.x + c.x, q.y + c.y))))
    }

    /// A pair, relative or not; `z` where one was expected after one.
    fn pair(&mut self, path: &Path, relative: bool) -> Result<Option<P>, Fail> {
        if relative { self.rcoord(path) } else { self.coord() }
    }

    fn or_close(&self, c: Option<P>) -> Result<Coord, Fail> {
        match c {
            Some(q) => Ok(Coord::At(q)),
            None if self.inline_close => Ok(Coord::Z),
            None => Err(value_error("")),
        }
    }

    fn run(&mut self, path: &mut Path) -> Result<(), Fail> {
        while let Some(cmd) = self.command() {
            let relative = cmd.is_ascii_lowercase();
            match cmd.to_ascii_uppercase() {
                'Z' => {
                    if self.more() {
                        return Err(value_error(""));
                    }
                    let close = seg(Kind::Close, path.current(), path.z_point());
                    path.append(close);
                    self.inline_close = false;
                }
                'M' => {
                    if !self.more() {
                        return Err(value_error(""));
                    }
                    let to = self.pair(path, relative)?;
                    let m = seg(Kind::Move, path.current(), to);
                    path.append(m);
                    while self.more() {
                        let to = self.pair(path, relative)?;
                        path.line(to.map_or(Coord::Z, Coord::At));
                    }
                }
                'L' | 'T' => loop {
                    let to = self.pair(path, relative)?;
                    let to = self.or_close(to)?;
                    if cmd.eq_ignore_ascii_case(&'L') {
                        path.line(to);
                    } else {
                        let control = path.smooth_point()?;
                        let q = seg(Kind::Quad(control), path.current(), path.at(to));
                        path.append(q);
                    }
                    if !self.more() {
                        break;
                    }
                },
                'H' | 'V' => {
                    let horizontal = cmd.eq_ignore_ascii_case(&'H');
                    let mut first = cmd != 'V';
                    while first || self.more() {
                        first = false;
                        let value = self.number();
                        let Some(start) = path.current() else {
                            let axis = if horizontal && !relative { 'y' } else { 'x' };
                            return Err(Fail::Other("AttributeError", format!("'NoneType' object has no attribute '{axis}'")));
                        };
                        let Some(v) = value else {
                            return Err(Fail::Other(
                                "TypeError",
                                "unsupported operand type(s) for +: 'float' and 'NoneType'".to_owned(),
                            ));
                        };
                        let end = match (horizontal, relative) {
                            (true, true) => p(start.x + v, start.y),
                            (true, false) => p(v, start.y),
                            (false, true) => p(start.x, start.y + v),
                            (false, false) => p(start.x, v),
                        };
                        path.append(seg(Kind::Line, Some(start), Some(end)));
                        if cmd != 'V' && !self.more() {
                            break;
                        }
                    }
                }
                'C' | 'S' | 'Q' => {
                    let count = if cmd.eq_ignore_ascii_case(&'C') { 3 } else { 2 };
                    loop {
                        let mut read = Vec::new();
                        for _ in 0..count {
                            read.push(self.pair(path, relative)?);
                        }
                        let coords = read.into_iter().map(|c| self.or_close(c)).collect::<Result<Vec<Coord>, Fail>>()?;
                        curve(path, cmd.to_ascii_uppercase(), &coords)?;
                        if !self.more() {
                            break;
                        }
                    }
                }
                _ => {
                    // arcs
                    while self.more() {
                        let (rx, ry, rotation) = (self.number(), self.number(), self.number());
                        let (large, sweep) = (self.flag(), self.flag());
                        let to = self.pair(path, relative)?;
                        if relative && sweep.is_none() {
                            return Err(value_error(""));
                        }
                        let to = self.or_close(to)?;
                        let (Some(rx), Some(ry), Some(rotation)) = (rx, ry, rotation) else {
                            return Err(Fail::Other(
                                "TypeError",
                                "'<' not supported between instances of 'NoneType' and 'int'".to_owned(),
                            ));
                        };
                        let (Some(start), Some(end)) = (path.current(), path.at(to)) else {
                            return Err(Fail::Other(
                                "TypeError",
                                "float() argument must be a string or a real number, not 'NoneType'".to_owned(),
                            ));
                        };
                        let arc = Arc::of_svg(
                            start,
                            rx.abs(),
                            ry.abs(),
                            rotation,
                            large.unwrap_or(false),
                            sweep.unwrap_or(false),
                            end,
                        )?;
                        path.append(seg(Kind::Arc(arc), Some(start), Some(end)));
                    }
                }
            }
        }
        Ok(())
    }
}

/// `cubic`, `smooth_cubic` and `quad` of `Path`, with `z` for a point.
fn curve(path: &mut Path, cmd: char, coords: &[Coord]) -> Result<(), Fail> {
    let start = path.current();
    match cmd {
        'C' => {
            let c1 = path.at(coords[0]);
            if matches!(coords[0], Coord::Z) {
                path.append(seg(Kind::Cubic(c1, c1), start, c1));
                return Ok(());
            }
            let c2 = path.at(coords[1]);
            if matches!(coords[1], Coord::Z) {
                path.append(seg(Kind::Cubic(c1, c2), start, c2));
                return Ok(());
            }
            let end = path.at(coords[2]);
            path.append(seg(Kind::Cubic(c1, c2), start, end));
        }
        'S' => {
            let c1 = path.smooth_point()?;
            let c2 = path.at(coords[0]);
            if matches!(coords[0], Coord::Z) {
                path.append(seg(Kind::Cubic(c1, c2), start, c2));
                return Ok(());
            }
            let end = path.at(coords[1]);
            path.append(seg(Kind::Cubic(c1, c2), start, end));
        }
        _ => {
            let control = path.at(coords[0]);
            if matches!(coords[0], Coord::Z) {
                path.append(seg(Kind::Quad(control), start, control));
                return Ok(());
            }
            let end = path.at(coords[1]);
            path.append(seg(Kind::Quad(control), start, end));
        }
    }
    Ok(())
}

/// A rectangle's pieces; rounded corners are quarters of ellipses.
pub(super) fn rect(x: f64, y: f64, width: f64, height: f64, rx: f64, ry: f64) -> Vec<Seg> {
    let (mut rx, mut ry) = (rx, ry);
    if (rx < 0.0 && 0.0 < width) || (ry < 0.0 && 0.0 < height) {
        (rx, ry) = (0.0, 0.0);
    }
    let pt = |a: f64, b: f64| Some(p(a, b));
    if rx == 0.0 && ry == 0.0 {
        return vec![
            seg(Kind::Move, None, pt(x, y)),
            seg(Kind::Line, pt(x, y), pt(x + width, y)),
            seg(Kind::Line, pt(x + width, y), pt(x + width, y + height)),
            seg(Kind::Line, pt(x + width, y + height), pt(x, y + height)),
            seg(Kind::Close, pt(x, y + height), pt(x, y)),
        ];
    }
    let corner = |a: P, b: P| seg(Kind::Arc(Arc::corner(a, b, rx, ry)), Some(a), Some(b));
    vec![
        seg(Kind::Move, None, pt(x + rx, y)),
        seg(Kind::Line, pt(x + rx, y), pt(x + width - rx, y)),
        corner(p(x + width - rx, y), p(x + width, y + ry)),
        seg(Kind::Line, pt(x + width, y + ry), pt(x + width, y + height - ry)),
        corner(p(x + width, y + height - ry), p(x + width - rx, y + height)),
        seg(Kind::Line, pt(x + width - rx, y + height), pt(x + rx, y + height)),
        corner(p(x + rx, y + height), p(x, y + height - ry)),
        seg(Kind::Line, pt(x, y + height - ry), pt(x, y + ry)),
        corner(p(x, y + ry), p(x + rx, y)),
        seg(Kind::Close, pt(x + rx, y), pt(x + rx, y)),
    ]
}

/// An ellipse's pieces: four quarters from the right, as `_RoundShape.segments(False)` makes them.
pub(super) fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64) -> Vec<Seg> {
    if rx == 0.0 || ry == 0.0 {
        return Vec::new();
    }
    let at = |t: f64| {
        let (cos_t, sin_t) = cos_sin(t);
        p(cx + rx * cos_t * 1.0 - ry * sin_t * 0.0, cy + rx * cos_t * 0.0 + ry * sin_t * 1.0)
    };
    let step = TAU / 4.0;
    let mut path = Path::default();
    path.append(seg(Kind::Move, None, Some(at(0.0))));
    let (mut t_start, mut t_end) = (0.0, step);
    for _ in 0..4 {
        let arc = Arc::quarter(p(cx, cy), rx, ry, step);
        path.append(seg(Kind::Arc(arc), Some(at(t_start)), Some(at(t_end))));
        t_start = t_end;
        t_end += step;
    }
    let close = seg(Kind::Close, path.current(), path.z_point());
    path.append(close);
    path.segs
}

/// A line of two points.
pub(super) fn line(a: P, b: P) -> Vec<Seg> {
    vec![seg(Kind::Move, None, Some(a)), seg(Kind::Line, Some(a), Some(b))]
}

/// A polyline, or a polygon when `closed`.
pub(super) fn poly(points: &[P], closed: bool) -> Vec<Seg> {
    let Some(&first) = points.first() else { return Vec::new() };
    let mut out = vec![seg(Kind::Move, None, Some(first))];
    for w in points.windows(2) {
        out.push(seg(Kind::Line, Some(w[0]), Some(w[1])));
    }
    if closed {
        out.push(seg(Kind::Close, Some(points[points.len() - 1]), Some(first)));
    }
    out
}

/// `as_subpaths`: from a move to the piece before the next, or to a close.
pub(super) fn subpaths(segs: &[Seg]) -> Vec<&[Seg]> {
    let (mut start, mut out) = (0, Vec::new());
    for (current, s) in segs.iter().enumerate() {
        if s.kind == Kind::Move && current != start {
            out.push(&segs[start..current]);
            start = current;
        }
        if s.kind == Kind::Close {
            out.push(&segs[start..=current]);
            start = current + 1;
        }
    }
    if start != segs.len() {
        out.push(&segs[start..]);
    }
    out
}
