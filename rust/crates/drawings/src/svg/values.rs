//! Numbers, lengths, colours, angles and matrices as `svgelements` 1.9.6 reads them.

use vecscribe_geometry::python::cos_sin;
use vecscribe_text::is_space;

/// How close two points of `svgelements` are to be the same.
pub(super) const ERROR: f64 = 1e-12;
pub(super) const TAU: f64 = std::f64::consts::TAU;

/// An exception of the Python version, which the drawing is refused for; or a case not ported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fail {
    /// `ValueError`: a shape that raises it is left out; elsewhere the file is refused.
    Value(String),
    /// Another exception of Python, by its name: the file is refused.
    Other(&'static str, String),
    /// What this version does not draw yet.
    NotPorted(String),
}

pub(super) fn value_error(text: impl Into<String>) -> Fail {
    Fail::Value(text.into())
}

/// `str.isspace` of Python, as `\s` of its regular expressions.
pub(super) fn space(c: char) -> bool {
    is_space(c)
}

/// Where `[-+]?[0-9]*\.?[0-9]+(?:[eE][-+]?[0-9]+)?` matched at `i` ends.
pub(super) fn float_end(s: &[char], i: usize) -> Option<usize> {
    let digit = |k: usize| s.get(k).is_some_and(char::is_ascii_digit);
    let mut j = i;
    if s.get(j).is_some_and(|c| *c == '+' || *c == '-') {
        j += 1;
    }
    let mut k = j;
    while digit(k) {
        k += 1;
    }
    let mut end = if s.get(k) == Some(&'.') && digit(k + 1) {
        let mut e = k + 1;
        while digit(e) {
            e += 1;
        }
        e
    } else if k > j {
        k
    } else {
        return None;
    };
    if s.get(end).is_some_and(|c| *c == 'e' || *c == 'E') {
        let mut e = end + 1;
        if s.get(e).is_some_and(|c| *c == '+' || *c == '-') {
            e += 1;
        }
        if digit(e) {
            while digit(e) {
                e += 1;
            }
            end = e;
        }
    }
    Some(end)
}

/// `float(text)` of a text `float_end` matched.
pub(super) fn float_of(text: &str) -> f64 {
    text.parse().unwrap_or(f64::NAN)
}

/// Every match of `pattern_float` in a text, as `re.findall`.
pub(super) fn floats(text: &str) -> Vec<String> {
    let s: Vec<char> = text.chars().collect();
    let (mut i, mut out) = (0, Vec::new());
    while i < s.len() {
        match float_end(&s, i) {
            Some(end) => {
                out.push(s[i..end].iter().collect());
                i = end;
            }
            None => i += 1,
        }
    }
    out
}

/// `Length`: an amount and its units, as the first match of `(float)([A-Za-z%]*)` gives them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Length {
    pub(super) amount: f64,
    pub(super) units: String,
}

/// A length solved, or one that needs what was not given.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Solved {
    Number(f64),
    Open(Length),
}

impl Length {
    /// `Length(text)`; none for `Length(None)`.
    pub(super) fn parse(text: &str) -> Self {
        let s: Vec<char> = text.chars().collect();
        for i in 0..s.len() {
            if let Some(end) = float_end(&s, i) {
                let mut u = end;
                while s.get(u).is_some_and(|c| c.is_ascii_alphabetic() || *c == '%') {
                    u += 1;
                }
                return Self { amount: float_of(&s[i..end].iter().collect::<String>()), units: s[end..u].iter().collect() };
            }
        }
        Self { amount: 0.0, units: String::new() }
    }

    /// `float(length)`.
    pub(super) fn float(&self) -> f64 {
        match self.units.as_str() {
            "pt" => self.amount * 4.0 / 3.0,
            "pc" => self.amount * 16.0,
            _ => self.amount,
        }
    }

    /// `Length.value(ppi, relative_length)`.
    pub(super) fn value(&self, ppi: Option<f64>, relative: Option<f64>) -> Solved {
        let a = self.amount;
        let number = match (self.units.as_str(), ppi) {
            ("%", _) => return relative.map_or_else(|| Solved::Open(self.clone()), |r| Solved::Number(a / 100.0 * r)),
            ("mm", Some(ppi)) => a * ppi * 0.0393701,
            ("cm", Some(ppi)) => a * ppi * 0.393701,
            ("in", Some(ppi)) => a * ppi,
            ("mm" | "cm" | "in" | "em" | "ex" | "vw" | "vh" | "vmin" | "vmax", _) => return Solved::Open(self.clone()),
            _ => self.float(),
        };
        Solved::Number(number)
    }
}

/// `Length(text).value()` of an attribute that must come out as a number.
pub(super) fn number_of(text: &str, ppi: Option<f64>, relative: Option<f64>) -> Result<f64, Fail> {
    match Length::parse(text).value(ppi, relative) {
        Solved::Number(n) => Ok(n),
        Solved::Open(l) => Err(Fail::NotPorted(format!("SVG lengths in {} here are not drawn by this version yet", l.units))),
    }
}

/// `Length.str`: twelve decimals at most, without trailing noughts.
pub(super) fn length_str(v: f64) -> String {
    let text = format!("{v:.12}");
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text }
}

/// A colour of `svgelements`: RGBA in 32 bits, or none.
pub(super) type Colour = Option<i128>;

fn crimp(v: f64) -> i128 {
    if v > 255.0 {
        255
    } else if v < 0.0 {
        0
    } else {
        v.trunc() as i128
    }
}

fn rgb_to_int(r: f64, g: f64, b: f64, opacity: f64) -> i128 {
    let opacity = opacity.clamp(0.0, 1.0); // a NaN stays one, as in Python
    let a = crimp((opacity * 255.0).round_ties_even());
    (crimp(r) << 24) | (crimp(g) << 16) | (crimp(b) << 8) | a
}

/// The groups of `name\(\s*(float)<suffix>\s*,\s*(float)<suffix>\s*,\s*(float)<suffix>\s*(?:,\s*(float)\s*)?\)` matched
/// at the start of a text; `percent` for the suffix `%` of the first three.
fn functional(text: &str, names: &[&str], percent: [bool; 3]) -> Option<[Option<String>; 4]> {
    let s: Vec<char> = text.chars().collect();
    let name = names.iter().find(|n| text.starts_with(&format!("{n}(")))?;
    let mut i = name.chars().count() + 1;
    let skip = |i: &mut usize| {
        while s.get(*i).is_some_and(|c| space(*c)) {
            *i += 1;
        }
    };
    let mut groups: [Option<String>; 4] = [None, None, None, None];
    for (k, group) in groups.iter_mut().enumerate().take(3) {
        skip(&mut i);
        let end = float_end(&s, i)?;
        *group = Some(s[i..end].iter().collect());
        i = end;
        if percent[k] {
            if s.get(i) != Some(&'%') {
                return None;
            }
            i += 1;
        }
        skip(&mut i);
        if k < 2 {
            if s.get(i) != Some(&',') {
                return None;
            }
            i += 1;
        }
    }
    let before = i;
    if s.get(i) == Some(&',') {
        i += 1;
        skip(&mut i);
        if let Some(end) = float_end(&s, i) {
            let mut j = end;
            skip(&mut j);
            if s.get(j) == Some(&')') {
                groups[3] = Some(s[i..end].iter().collect());
                return Some(groups);
            }
        }
    }
    (s.get(before) == Some(&')')).then_some(groups)
}

/// `int(text)` of Python for the figures a colour holds.
fn int_of(text: &str) -> Result<i128, Fail> {
    let t = text.trim_start_matches('+');
    if t.trim_start_matches('-').chars().all(|c| c.is_ascii_digit()) && !t.trim_start_matches('-').is_empty() {
        return t.parse().map_err(|_| value_error(format!("invalid literal for int() with base 10: '{text}'")));
    }
    Err(value_error(format!("invalid literal for int() with base 10: '{text}'")))
}

/// `Color.parse`.
pub(super) fn colour(text: &str) -> Result<Colour, Fail> {
    if text == "none" {
        return Ok(None);
    }
    let hex = text.strip_prefix('#').unwrap_or(text);
    if (3..=8).contains(&hex.chars().count()) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        let h = text.trim_start_matches('#');
        let d: Vec<char> = h.chars().collect();
        let full = match d.len() {
            8 => h.to_owned(),
            6 => format!("{h}FF"),
            4 => [d[0], d[0], d[1], d[1], d[2], d[2], d[3], d[3]].iter().collect(),
            3 => format!("{0}{0}{1}{1}{2}{2}FF", d[0], d[1], d[2]),
            _ => return Ok(Some(rgb_to_int(0.0, 0.0, 0.0, 1.0))),
        };
        return Ok(Some(i128::from_str_radix(&full, 16).unwrap_or(0)));
    }
    let opacity = |g: &Option<String>| g.as_deref().map_or(1.0, float_of);
    if let Some(g) = functional(text, &["rgb", "rgba"], [false; 3]) {
        let [r, gg, b] = [&g[0], &g[1], &g[2]].map(|v| int_of(v.as_deref().unwrap_or_default()));
        return Ok(Some(rgb_to_int(r? as f64, gg? as f64, b? as f64, opacity(&g[3]))));
    }
    if let Some(g) = functional(text, &["rgb", "rgba"], [true; 3]) {
        let part = |v: &Option<String>| (float_of(v.as_deref().unwrap_or_default()) * (255.0 / 100.0)).round_ties_even();
        return Ok(Some(rgb_to_int(part(&g[0]), part(&g[1]), part(&g[2]), opacity(&g[3]))));
    }
    if let Some(g) = functional(text, &["hsl", "hsla"], [false, true, true]) {
        let h = degrees(float_of(g[0].as_deref().unwrap_or_default())) / TAU;
        let unit = |v: &Option<String>| (float_of(v.as_deref().unwrap_or_default()) / 100.0).clamp(0.0, 1.0);
        let (s, l) = (unit(&g[1]), unit(&g[2]));
        return Ok(Some(hsl_to_int(h, s, l, opacity(&g[3]))));
    }
    let v: String = text.chars().filter(|c| *c != ' ').collect::<String>().to_lowercase();
    if let Ok(i) = NAMED.binary_search_by(|(name, _)| name.cmp(&v.as_str())) {
        return Ok(Some(i128::from(NAMED[i].1)));
    }
    Ok(Some(int_of(&v).unwrap_or_else(|_| rgb_to_int(0.0, 0.0, 0.0, 1.0))))
}

fn hsl_to_int(h: f64, s: f64, l: f64, opacity: f64) -> i128 {
    let hue = |v1: f64, v2: f64, mut vh: f64| {
        if vh < 0.0 {
            vh += 1.0;
        }
        if vh > 1.0 {
            vh -= 1.0;
        }
        if 6.0 * vh < 1.0 {
            return v1 + (v2 - v1) * 6.0 * vh;
        }
        if 2.0 * vh < 1.0 {
            return v2;
        }
        if 3.0 * vh < 2.0 {
            return v1 + (v2 - v1) * ((2.0 / 3.0) - vh) * 6.0;
        }
        v1
    };
    let (r, g, b) = if s == 0.0 {
        (255.0 * l, 255.0 * l, 255.0 * l)
    } else {
        let v2 = if l < 0.5 { l * (1.0 + s) } else { (l + s) - (s * l) };
        let v1 = 2.0 * l - v2;
        (255.0 * hue(v1, v2, h + (1.0 / 3.0)), 255.0 * hue(v1, v2, h), 255.0 * hue(v1, v2, h - (1.0 / 3.0)))
    };
    rgb_to_int(r, g, b, opacity)
}

/// The colour with `float(text)` as its opacity, as the `opacity` setter of `Color` makes it.
pub(super) fn with_opacity(c: i128, opacity: f64) -> i128 {
    (c & !0xff) | crimp((opacity * 255.0).round_ties_even())
}

/// `Angle.degrees`: radians of so many degrees.
pub(super) fn degrees(d: f64) -> f64 {
    TAU * d / 360.0
}

/// `Angle.parse` of a parameter (lowered): radians.
fn angle(text: &str) -> Result<f64, Fail> {
    let number = |t: &str| {
        vecscribe_geometry::python::python_float(t)
            .ok_or_else(|| value_error(format!("could not convert string to float: '{t}'")))
    };
    Ok(if let Some(t) = text.strip_suffix("deg") {
        degrees(number(t)?)
    } else if let Some(t) = text.strip_suffix("grad") {
        TAU * number(t)? / 400.0
    } else if let Some(t) = text.strip_suffix("rad") {
        number(t)?
    } else if let Some(t) = text.strip_suffix("turn") {
        TAU * number(t)?
    } else if let Some(t) = text.strip_suffix('%') {
        TAU * (number(t)? / 100.0)
    } else {
        degrees(number(text)?)
    })
}

/// `Matrix` of `svgelements`: points are rows, `p * M`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Matrix {
    pub(super) a: f64,
    pub(super) b: f64,
    pub(super) c: f64,
    pub(super) d: f64,
    pub(super) e: f64,
    pub(super) f: f64,
}

impl Matrix {
    pub(super) const IDENTITY: Self = Self { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    fn of(a: f64, b: f64, c: f64, d: f64, e: f64, f: f64) -> Self {
        Self { a, b, c, d, e, f }
    }

    /// `Matrix.matrix_multiply(m, s)`: `m` first, then `s`.
    pub(super) fn multiply(m: &Self, s: &Self) -> Self {
        Self {
            a: s.a * m.a + s.c * m.b + s.e * 0.0,
            c: s.a * m.c + s.c * m.d + s.e * 0.0,
            e: s.a * m.e + s.c * m.f + s.e * 1.0,
            b: s.b * m.a + s.d * m.b + s.f * 0.0,
            d: s.b * m.c + s.d * m.d + s.f * 0.0,
            f: s.b * m.e + s.d * m.f + s.f * 1.0,
        }
    }

    fn pre_cat(&mut self, m: &Self) {
        *self = Self::multiply(m, self);
    }

    pub(super) fn post_cat(&mut self, m: &Self) {
        *self = Self::multiply(self, m);
    }

    fn pre_translate(&mut self, tx: f64, ty: f64) {
        self.pre_cat(&Self::of(1.0, 0.0, 0.0, 1.0, tx, ty));
    }

    pub(super) fn rotation(angle: f64) -> Self {
        let (ct, st) = cos_sin(angle);
        Self::of(ct, st, -st, ct, 0.0, 0.0)
    }

    fn pre_around(&mut self, m: &Self, x: f64, y: f64) {
        if x == 0.0 && y == 0.0 {
            self.pre_cat(m);
        } else {
            self.pre_translate(x, y);
            self.pre_cat(m);
            self.pre_translate(-x, -y);
        }
    }

    pub(super) fn determinant(&self) -> f64 {
        self.a * self.d - self.c * self.b
    }

    /// `point_in_matrix_space`.
    pub(super) fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.a + y * self.c + 1.0 * self.e, x * self.b + y * self.d + 1.0 * self.f)
    }

    /// `Matrix(text)`, as `Matrix.parse` reads it.
    pub(super) fn parse(text: &str) -> Result<Self, Fail> {
        let mut m = Self::IDENTITY;
        for (name, params) in transforms(&text.to_lowercase()) {
            let float = |p: &String| {
                vecscribe_geometry::python::python_float(p)
                    .ok_or_else(|| value_error(format!("could not convert string to float: '{p}'")))
            };
            let length = |p: &String| number_of(p, None, None);
            let missing = || Fail::Other("IndexError", "list index out of range".to_owned());
            match name {
                "matrix" => {
                    let v = params.iter().map(float).collect::<Result<Vec<f64>, _>>()?;
                    match v.len() {
                        0 => {}
                        1 => return Err(Fail::Other("TypeError", "'float' object is not subscriptable".to_owned())),
                        2..=5 => return Err(Fail::Other("IndexError", "tuple index out of range".to_owned())),
                        _ => m.pre_cat(&Self::of(v[0], v[1], v[2], v[3], v[4], v[5])),
                    }
                }
                "translate" => match params.len() {
                    0 => {}
                    1 => m.pre_translate(length(&params[0])?, 0.0),
                    _ => {
                        let x = length(&params[0])?;
                        m.pre_translate(x, length(&params[1])?);
                    }
                },
                "translatex" => m.pre_translate(length(params.first().ok_or_else(missing)?)?, 0.0),
                "translatey" => m.pre_translate(0.0, length(params.first().ok_or_else(missing)?)?),
                "scale" => {
                    let v = params.iter().map(float).collect::<Result<Vec<f64>, _>>()?;
                    let (sx, sy, x, y) = match v[..] {
                        [] => (1.0, 1.0, 0.0, 0.0),
                        [sx] => (sx, sx, 0.0, 0.0),
                        [sx, sy] => (sx, sy, 0.0, 0.0),
                        [sx, sy, x] => (sx, sy, x, 0.0),
                        [sx, sy, x, y] => (sx, sy, x, y),
                        _ => {
                            return Err(Fail::Other(
                                "TypeError",
                                format!(
                                    "Matrix.pre_scale() takes from 1 to 5 positional arguments but {} were given",
                                    v.len() + 1
                                ),
                            ));
                        }
                    };
                    m.pre_around(&Self::of(sx, 0.0, 0.0, sy, 0.0, 0.0), x, y);
                }
                "scalex" => m.pre_cat(&Self::of(float(params.first().ok_or_else(missing)?)?, 0.0, 0.0, 1.0, 0.0, 0.0)),
                "scaley" => m.pre_cat(&Self::of(1.0, 0.0, 0.0, float(params.first().ok_or_else(missing)?)?, 0.0, 0.0)),
                "rotate" => {
                    let turn = Self::rotation(angle(params.first().ok_or_else(missing)?)?);
                    let x = params.get(1).map(length).transpose()?.unwrap_or(0.0);
                    let y = params.get(2).map(length).transpose()?.unwrap_or(0.0);
                    m.pre_around(&turn, x, y);
                }
                _ => {
                    // skew, skewx, skewy
                    let (a, b, rest) = match name {
                        "skew" if params.len() < 2 => continue,
                        "skew" => (angle(&params[0])?, angle(&params[1])?, &params[2..]),
                        "skewx" => (angle(params.first().ok_or_else(missing)?)?, 0.0, &params[1..]),
                        _ => (0.0, angle(params.first().ok_or_else(missing)?)?, &params[1..]),
                    };
                    let x = rest.first().map(length).transpose()?.unwrap_or(0.0);
                    let y = rest.get(1).map(length).transpose()?.unwrap_or(0.0);
                    m.pre_around(&Self::of(1.0, b.tan(), a.tan(), 1.0, 0.0, 0.0), x, y);
                }
            }
        }
        Ok(m)
    }
}

const TRANSFORMS: [&str; 11] =
    ["matrix", "translate", "translatex", "translatey", "scale", "scalex", "scaley", "rotate", "skew", "skewx", "skewy"];
const UNITS: [&str; 20] = [
    "cm", "mm", "Q", "in", "pt", "pc", "px", "em", "cx", "ch", "rem", "vw", "vh", "vmin", "vmax", "deg", "grad", "rad", "turn",
    "%",
];

/// `REGEX_TRANSFORM_TEMPLATE.findall`, and the parameters of each as `REGEX_TRANSFORM_PARAMETER` finds them.
fn transforms(text: &str) -> Vec<(&'static str, Vec<String>)> {
    let s: Vec<char> = text.chars().collect();
    let starts = |i: usize, word: &str| word.chars().enumerate().all(|(k, c)| s.get(i + k) == Some(&c));
    let (mut i, mut out) = (0, Vec::new());
    'scan: while i < s.len() {
        for name in TRANSFORMS {
            if !starts(i, name) {
                continue;
            }
            let mut j = i + name.len();
            while s.get(j).is_some_and(|c| space(*c)) {
                j += 1;
            }
            if s.get(j) != Some(&'(') {
                continue;
            }
            let close = (j + 1..s.len()).find(|&k| s[k] == ')');
            let Some(close) = close.filter(|&k| k > j + 1) else { continue };
            out.push((name, parameters(&s[j + 1..close])));
            i = close + 1;
            continue 'scan;
        }
        i += 1;
    }
    out
}

fn parameters(s: &[char]) -> Vec<String> {
    let (mut i, mut out) = (0, Vec::new());
    while i < s.len() {
        let Some(end) = float_end(s, i) else {
            i += 1;
            continue;
        };
        let mut j = end;
        while s.get(j).is_some_and(|c| space(*c)) {
            j += 1;
        }
        let unit = UNITS.iter().find(|u| u.chars().enumerate().all(|(k, c)| s.get(j + k) == Some(&c)));
        let mut text: String = s[i..end].iter().collect();
        i = end;
        if let Some(unit) = unit {
            text.push_str(unit);
            i = j + unit.len();
        }
        out.push(text);
    }
    out
}

/// Colours by name, as `Color.parse_color_lookup` knows them (the first of two of a name wins).
#[rustfmt::skip]
static NAMED: &[(&str, u32)] = &[
    ("aliceblue", 0xfaf8ffff), ("antiquewhite", 0xfaebd7ff), ("aqua", 0x00ffffff), ("aquamarine", 0x7fffd4ff),
    ("azure", 0xf0ffffff), ("beige", 0xf5f5dcff), ("bisque", 0xffe4c4ff), ("black", 0x000000ff),
    ("blanchedalmond", 0xffebcdff), ("blue", 0x0000ffff), ("blueviolet", 0x8a2be2ff), ("brown", 0xa52a2aff),
    ("burlywood", 0xdeb887ff), ("cadetblue", 0x5f9ea0ff), ("chartreuse", 0x7fff00ff), ("chocolate", 0xd2691eff),
    ("coral", 0xff7f50ff), ("cornflowerblue", 0x6495edff), ("cornsilk", 0xfff8dcff), ("crimson", 0xdc143cff),
    ("cyan", 0x00ffffff), ("darkblue", 0x00008bff), ("darkcyan", 0x008b8bff), ("darkgoldenrod", 0xb8860bff),
    ("darkgray", 0xa9a9a9ff), ("darkgreen", 0x006400ff), ("darkgrey", 0xa9a9a9ff), ("darkkhaki", 0xbdb76bff),
    ("darkmagenta", 0x8b008bff), ("darkolivegreen", 0x556b2fff), ("darkorange", 0xff8c00ff),
    ("darkorchid", 0x9932ccff), ("darkred", 0x8b0000ff), ("darksalmon", 0xe9967aff), ("darkseagreen", 0x8fbc8fff),
    ("darkslateblue", 0x483d8bff), ("darkslategray", 0x2f4f4fff), ("darkslategrey", 0x2f4f4fff),
    ("darkturquoise", 0x00ced1ff), ("darkviolet", 0x9400d3ff), ("deeppink", 0xff1493ff), ("deepskyblue", 0x00bfffff),
    ("dimgray", 0x696969ff), ("dimgrey", 0x696969ff), ("dodgerblue", 0x1e90ffff), ("firebrick", 0xb22222ff),
    ("floralwhite", 0xfffaf0ff), ("forestgreen", 0x228b22ff), ("fuchsia", 0xff00ffff), ("gainsboro", 0xdcdcdcff),
    ("ghostwhite", 0xf8f8ffff), ("gold", 0xffd700ff), ("goldenrod", 0xdaa520ff), ("gray", 0x808080ff),
    ("green", 0x008000ff), ("greenyellow", 0xadff2fff), ("grey", 0x808080ff), ("honeydew", 0xf0fff0ff),
    ("hotpink", 0xff69b4ff), ("indianred", 0xcd5c5cff), ("indigo", 0x4b0082ff), ("ivory", 0xfffff0ff),
    ("khaki", 0xf0e68cff), ("lavender", 0xe6e6faff), ("lavenderblush", 0xfff0f5ff), ("lawngreen", 0x7cfc00ff),
    ("lemonchiffon", 0xfffacdff), ("lightblue", 0xadd8e6ff), ("lightcoral", 0xf08080ff), ("lightcyan", 0xe0ffffff),
    ("lightgoldenrodyellow", 0xfafad2ff), ("lightgray", 0xd3d3d3ff), ("lightgreen", 0x90ee90ff),
    ("lightgrey", 0xd3d3d3ff), ("lightpink", 0xffb6c1ff), ("lightsalmon", 0xffa07aff), ("lightseagreen", 0x20b2aaff),
    ("lightskyblue", 0x87cefaff), ("lightslategray", 0x778899ff), ("lightslategrey", 0x778899ff),
    ("lightsteelblue", 0xb0c4deff), ("lightyellow", 0xffffe0ff), ("lime", 0x00ff00ff), ("limegreen", 0x32cd32ff),
    ("linen", 0xfaf0e6ff), ("magenta", 0xff00ffff), ("maroon", 0x800000ff), ("mediumaquamarine", 0x66cdaaff),
    ("mediumblue", 0x0000cdff), ("mediumorchid", 0xba55d3ff), ("mediumpurple", 0x9370dbff),
    ("mediumseagreen", 0x3cb371ff), ("mediumslateblue", 0x7b68eeff), ("mediumspringgreen", 0x00fa9aff),
    ("mediumturquoise", 0x48d1ccff), ("mediumvioletred", 0xc71585ff), ("midnightblue", 0x191970ff),
    ("mintcream", 0xf5fffaff), ("mistyrose", 0xffe4e1ff), ("moccasin", 0xffe4b5ff), ("navajowhite", 0xffdeadff),
    ("navy", 0x000080ff), ("oldlace", 0xfdf5e6ff), ("olive", 0x808000ff), ("olivedrab", 0x6b8e23ff),
    ("orange", 0xffa500ff), ("orangered", 0xff4500ff), ("orchid", 0xda70d6ff), ("palegoldenrod", 0xeee8aaff),
    ("palegreen", 0x98fb98ff), ("paleturquoise", 0xafeeeeff), ("palevioletred", 0xdb7093ff),
    ("papayawhip", 0xffefd5ff), ("peachpuff", 0xffdab9ff), ("peru", 0xcd853fff), ("pink", 0xffc0cbff),
    ("plum", 0xdda0ddff), ("powderblue", 0xb0e0e6ff), ("purple", 0x800080ff), ("red", 0xff0000ff),
    ("rosybrown", 0xbc8f8fff), ("royalblue", 0x4169e1ff), ("saddlebrown", 0x8b4513ff), ("salmon", 0xfa8072ff),
    ("sandybrown", 0xf4a460ff), ("seagreen", 0x2e8b57ff), ("seashell", 0xfff5eeff), ("sienna", 0xa0522dff),
    ("silver", 0xc0c0c0ff), ("skyblue", 0x87ceebff), ("slateblue", 0x6a5acdff), ("slategray", 0x708090ff),
    ("slategrey", 0x708090ff), ("snow", 0xfffafaff), ("springgreen", 0x00ff7fff), ("steelblue", 0x4682b4ff),
    ("tan", 0xd2b48cff), ("teal", 0x008080ff), ("thistle", 0xd8bfd8ff), ("tomato", 0xff6347ff),
    ("transparent", 0x00000000), ("turquoise", 0x40e0d0ff), ("violet", 0xee82eeff), ("wheat", 0xf5deb3ff),
    ("white", 0xffffffff), ("whitesmoke", 0xf5f5f5ff), ("yellow", 0xffff00ff), ("yellowgreen", 0x9acd32ff),
];
