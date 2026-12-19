//! What is written in a ```graph block.
//!
//! ```text
//! y = sin(x)              f(x) = x^2/4 - 1            x = 2 (a vertical line)
//! x = cos(t), y = sin(t)                              (1; 2) (3; 4,5)     line (0; 0) (2; 1)
//! x: -2pi..2pi            y: -3..3                    t: 0..2pi
//! width = 100             height = 70                 grid = yes          equal = yes         align = left
//! ```

use std::f64::consts::PI;

use serde_json::{Map, Value};
use vecscribe_parts::expression::{DecimalSign, Expression, FormulaError, Place, constant, is_russian, written};
use vecscribe_text::{is_alnum, is_decimal, is_space};

use crate::DrawError;

const MAX_LINE: usize = 2000;
const MAX_CURVES: usize = 16;
const MAX_POINTS: usize = 400;
pub(crate) const MAX_NUMBER: f64 = 1e12;
const LABEL_LETTERS: usize = 18;
/// Mm, the narrowest a graph is drawn.
pub(crate) const LEAST: f64 = 20.0;
const SETTINGS: [&str; 5] = ["width", "height", "grid", "equal", "align"];
const YES: [&str; 5] = ["yes", "true", "on", "1", "да"];
const NO: [&str; 5] = ["no", "false", "off", "0", "нет"];

/// Pieces of a label, and whether they are raised.
pub(crate) type Pieces = Vec<(String, bool)>;

/// Values from `lo` to `hi`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Range {
    pub(crate) lo: f64,
    pub(crate) hi: f64,
    /// Given in parts of pi.
    pub(crate) pi: bool,
}

impl Range {
    pub(crate) fn new(lo: f64, hi: f64) -> Self {
        Self { lo, hi, pi: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Function,
    Parametric,
    Vertical,
    Points,
    Line,
}

#[derive(Debug, Clone)]
pub(crate) struct Curve {
    pub(crate) kind: Kind,
    pub(crate) x: Option<Expression>,
    pub(crate) y: Option<Expression>,
    pub(crate) points: Vec<(f64, f64)>,
    pub(crate) label: Pieces,
}

impl Curve {
    fn new(kind: Kind) -> Self {
        Self { kind, x: None, y: None, points: Vec::new(), label: Vec::new() }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Graph {
    pub(crate) curves: Vec<Curve>,
    pub(crate) x: Option<Range>,
    pub(crate) y: Option<Range>,
    pub(crate) t: Range,
    pub(crate) width: Option<f64>,
    pub(crate) height: Option<f64>,
    pub(crate) grid: bool,
    pub(crate) equal: bool,
    /// The decimal sign.
    pub(crate) comma: bool,
}

impl Default for Graph {
    fn default() -> Self {
        Self {
            curves: Vec::new(),
            x: None,
            y: None,
            t: Range::new(0.0, 2.0 * PI),
            width: None,
            height: None,
            grid: false,
            equal: false,
            comma: false,
        }
    }
}

/// The refusal of a line.
fn refused(line: usize, reason: &str, what: &str) -> DrawError {
    let why = match reason {
        "unknown" => "neither a function nor a range nor points: write y = x^2, x: -5..5 or (1; 2)".to_owned(),
        "range" => "a range goes from a smaller number to a larger one: x: -5..5".to_owned(),
        "point" => "points are written as (1; 2) (3; 4.5)".to_owned(),
        "setting" => format!("unknown setting {what}"),
        "many" => "too many curves or points".to_owned(),
        _ => "the formula is too long".to_owned(),
    };
    refusal(line, reason, what, why)
}

fn refusal(line: usize, reason: &str, what: &str, why: String) -> DrawError {
    let mut values = Map::new();
    values.insert("line".into(), Value::from(line));
    values.insert("why".into(), Value::from(why.as_str()));
    values.insert("reason".into(), Value::from(reason));
    values.insert("what".into(), Value::from(what));
    DrawError::new("graph_formula", values, format!("graph, line {line}: {why}"))
}

fn formula(line: usize) -> impl Fn(FormulaError) -> DrawError {
    move |e| refusal(line, e.code(), e.what(), e.to_string())
}

/// `str.strip()`.
fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

fn skip_spaces(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

/// `\w` of Python: letters, figures and `_`.
fn is_word(c: char) -> bool {
    c == '_' || is_alnum(c)
}

/// Reads a graph; `comma`: the decimal sign of the note, unless the graph has numbers with a point.
pub(crate) fn read_graph(data: &[u8], comma: bool) -> Result<Graph, DrawError> {
    let mut g = Graph::default();
    let mut comma = comma;
    let text = String::from_utf8_lossy(data);
    for (number, raw) in (1..).zip(text.split('\n')) {
        if raw.chars().count() > MAX_LINE {
            return Err(refused(number, "long", ""));
        }
        let line = strip(raw);
        if line.is_empty() {
            continue;
        }
        if g.curves.len() >= MAX_CURVES {
            return Err(refused(number, "many", ""));
        }
        read_line(&mut g, line, number)?;
        comma = comma || is_russian(line) || has_between_figures(line.as_bytes(), b',');
    }
    if g.curves.is_empty() {
        return Err(DrawError::new("graph_empty", Map::new(), "the graph has neither a function nor points"));
    }
    g.comma = comma && !has_between_figures(data, b'.');
    let functions = g.curves.iter().filter(|c| matches!(c.kind, Kind::Function | Kind::Parametric)).count();
    let mut n = 0;
    for curve in g.curves.iter_mut().filter(|c| matches!(c.kind, Kind::Function | Kind::Parametric)) {
        n += 1;
        let letters: usize = curve.label.iter().map(|(text, _)| text.chars().count()).sum();
        if letters > LABEL_LETTERS || curve.label.is_empty() {
            let small: String =
                n.to_string().chars().map(|d| char::from_u32(u32::from(d) - u32::from('0') + 0x2080).unwrap_or(d)).collect();
            curve.label = if functions > 1 { vec![(format!("f{small}"), false)] } else { Vec::new() };
        }
    }
    Ok(g)
}

/// `[0-9]` `sign` `[0-9]` somewhere.
fn has_between_figures(bytes: &[u8], sign: u8) -> bool {
    bytes.windows(3).any(|w| w[0].is_ascii_digit() && w[1] == sign && w[2].is_ascii_digit())
}

fn read_line(g: &mut Graph, line: &str, number: usize) -> Result<(), DrawError> {
    let low = line.to_lowercase().replace('х', "x").replace('у', "y"); // from a Russian keyboard
    if let Some((word, points)) = points_line(&low) {
        let points = read_points(points, number)?;
        let kind = if matches!(word, Some("line" | "линия" | "ломаная")) { Kind::Line } else { Kind::Points };
        g.curves.push(Curve { points, ..Curve::new(kind) });
        if g.curves.iter().map(|c| c.points.len()).sum::<usize>() > MAX_POINTS {
            return Err(refused(number, "many", ""));
        }
    } else if let Some((name, first, last)) = range_line(&low) {
        let lo = constant(first).map_err(formula(number))?;
        let hi = constant(last).map_err(formula(number))?;
        let pi = ["pi", "π", "пи"].iter().any(|p| low.contains(p));
        let largest = if lo.abs() >= hi.abs() || hi.abs().is_nan() { lo.abs() } else { hi.abs() };
        let larger = if 1e-6 * largest > 1e-9 { 1e-6 * largest } else { 1e-9 };
        if !(largest <= MAX_NUMBER && hi - lo > larger) {
            return Err(refused(number, "range", ""));
        }
        let range = Some(Range { lo, hi, pi });
        match name {
            'x' => g.x = range,
            'y' => g.y = range,
            _ => g.t = Range { lo, hi, pi },
        }
    } else if let Some((name, argument, text)) = equation_line(&low) {
        if SETTINGS.contains(&name) && argument.is_none() {
            read_setting(g, name, strip(text), number)?;
        } else {
            read_equation(g, name, argument, text, number)?;
        }
    } else {
        return Err(refused(number, "unknown", ""));
    }
    Ok(())
}

/// `^(?:(line|points?|линия|ломаная|точки)\b\s*:?)?\s*(?=\()(.+)$`: the word, and the points.
fn points_line(low: &str) -> Option<(Option<&str>, &str)> {
    for word in ["line", "points", "point", "линия", "ломаная", "точки"] {
        let Some(after) = low.strip_prefix(word) else { continue };
        if after.chars().next().is_some_and(is_word) {
            continue;
        }
        let rest = skip_spaces(after);
        let rest = skip_spaces(rest.strip_prefix(':').unwrap_or(rest));
        if rest.starts_with('(') {
            return Some((Some(word), rest));
        }
    }
    let rest = skip_spaces(low);
    rest.starts_with('(').then_some((None, rest))
}

/// `^([xyt])\s*:\s*(.+?)\s*(?:\.\.\.?|…)\s*(.+)$`: the name, the first and the last value.
fn range_line(low: &str) -> Option<(char, &str, &str)> {
    let mut chars = low.chars();
    let name = chars.next().filter(|c| matches!(c, 'x' | 'y' | 't'))?;
    let rest = skip_spaces(skip_spaces(chars.as_str()).strip_prefix(':')?);
    for (at, c) in rest.char_indices().skip(1) {
        let _ = c;
        let first = &rest[..at];
        let after = skip_spaces(&rest[at..]);
        for sign in ["...", "..", "…"] {
            if let Some(last) = after.strip_prefix(sign) {
                let last = skip_spaces(last);
                if !last.is_empty() {
                    return Some((name, first, last));
                }
            }
        }
    }
    None
}

/// `^([^\W\d_][^\W_]{0,7})\s*(?:\(\s*([xt])\s*\))?\s*=\s*(.*)$`: the name, its argument and what it equals.
fn equation_line(low: &str) -> Option<(&str, Option<char>, &str)> {
    let first = low.chars().next().filter(|&c| is_word(c) && !is_decimal(c) && c != '_')?;
    let end = low.char_indices().find(|&(_, c)| !(is_word(c) && c != '_')).map_or(low.len(), |(at, _)| at);
    let name = &low[..end];
    let _ = first;
    if name.chars().count() > 8 {
        return None;
    }
    let mut rest = skip_spaces(&low[end..]);
    let mut argument = None;
    if let Some(inside) = rest.strip_prefix('(') {
        let inside = skip_spaces(inside);
        let mut chars = inside.chars();
        let variable = chars.next().filter(|c| matches!(c, 'x' | 't'))?;
        rest = skip_spaces(skip_spaces(chars.as_str()).strip_prefix(')')?);
        argument = Some(variable);
    }
    let text = skip_spaces(rest.strip_prefix('=')?);
    Some((name, argument, text))
}

fn read_points(text: &str, number: usize) -> Result<Vec<(f64, f64)>, DrawError> {
    let mut out = Vec::new();
    let (mut start, mut depth): (usize, i64) = (0, 0);
    for (i, ch) in text.char_indices() {
        depth += i64::from(ch == '(') - i64::from(ch == ')');
        if depth < 0 || depth == 0 && !matches!(ch, ')' | ' ' | ',' | ';') {
            return Err(refused(number, "point", ""));
        }
        if depth == 1 && ch == '(' {
            start = i + 1;
        }
        if depth == 0 && ch == ')' {
            let inside = &text[start..i];
            let parts: Vec<&str> = if inside.contains(';') {
                inside.split(';').collect()
            } else if inside.contains(", ") {
                inside.split(", ").collect()
            } else {
                inside.split(',').collect()
            };
            let [x, y] = parts[..] else { return Err(refused(number, "point", "")) };
            out.push((constant(x).map_err(formula(number))?, constant(y).map_err(formula(number))?));
        }
    }
    if depth != 0 || !out.iter().all(|&(x, y)| x.abs() <= MAX_NUMBER && y.abs() <= MAX_NUMBER) {
        return Err(refused(number, "point", ""));
    }
    Ok(out)
}

fn read_setting(g: &mut Graph, key: &str, value: &str, number: usize) -> Result<(), DrawError> {
    match key {
        "align" if ["left", "center", "right"].contains(&value) => {}
        "grid" | "equal" if YES.contains(&value) || NO.contains(&value) => {
            let yes = YES.contains(&value);
            if key == "grid" { g.grid = yes } else { g.equal = yes }
        }
        "width" | "height" if is_length(value) => {
            let figures: String = value.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | ',')).collect();
            let found: f64 = figures.replace(',', ".").parse().unwrap_or(f64::NAN);
            let length = if found > LEAST { found } else { LEAST };
            if key == "width" { g.width = Some(length) } else { g.height = Some(length) }
        }
        _ => {
            let shown: String = value.chars().take(20).collect();
            return Err(refused(number, "setting", &format!("{key} = {shown}")));
        }
    }
    Ok(())
}

/// `[0-9]{1,4}([.,][0-9]{1,4})?\s*(mm|мм)?`, all of it.
fn is_length(value: &str) -> bool {
    let figures = |text: &str| text.chars().take_while(char::is_ascii_digit).count();
    let whole = figures(value);
    if !(1..=4).contains(&whole) {
        return false;
    }
    let mut rest = &value[whole..];
    if let Some(after) = rest.strip_prefix(['.', ',']) {
        let parts = figures(after);
        if !(1..=4).contains(&parts) {
            return false;
        }
        rest = &after[parts..];
    }
    matches!(skip_spaces(rest), "" | "mm" | "мм")
}

fn read_equation(g: &mut Graph, name: &str, argument: Option<char>, text: &str, number: usize) -> Result<(), DrawError> {
    let decimal = if text.contains(',') { DecimalSign::Comma } else { DecimalSign::Point };
    if matches!(name, "x" | "y")
        && let Some((other, start, end)) = second_equation(text)
        && !name.starts_with(other)
    {
        let (first, second) = (&text[..start], &text[end..]);
        let first = Expression::new(first, Some('t')).map_err(formula(number))?;
        let second = Expression::new(second, Some('t')).map_err(formula(number))?;
        let (x, y) = if name == "x" { (first, second) } else { (second, first) };
        g.curves.push(Curve { x: Some(x), y: Some(y), ..Curve::new(Kind::Parametric) });
    } else if name == "x" && argument.is_none() {
        let x = Expression::new(text, None).map_err(formula(number))?; // refuses what is not a number
        let size = x.at(0.0).abs();
        if size.is_nan() || size > MAX_NUMBER {
            return Err(refused(number, "range", ""));
        }
        let label = labelled("x = ", written(text, None, decimal).map_err(formula(number))?);
        g.curves.push(Curve { x: Some(x), label, ..Curve::new(Kind::Vertical) });
    } else if argument == Some('x') || argument.is_none() && is_function_name(name) {
        let shown = match argument {
            Some(argument) => format!("{name}({argument})"),
            None => name.to_owned(),
        };
        let y = Expression::new(text, Some('x')).map_err(formula(number))?;
        let label = labelled(&format!("{shown} = "), written(text, Some('x'), decimal).map_err(formula(number))?);
        g.curves.push(Curve { y: Some(y), label, ..Curve::new(Kind::Function) });
    } else {
        return Err(refused(number, "unknown", ""));
    }
    Ok(())
}

/// `y[0-9]?|[^\W\d_][0-9]?`, all of it.
fn is_function_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first = chars.next().is_some_and(|c| is_word(c) && !is_decimal(c) && c != '_');
    let rest: Vec<char> = chars.collect();
    first && (rest.is_empty() || matches!(rest[..], [d] if d.is_ascii_digit()))
}

/// `[,;]\s*([xy])\s*(?:\(\s*t\s*\))?\s*=`, the first: the name, where it begins and ends.
fn second_equation(text: &str) -> Option<(char, usize, usize)> {
    text.char_indices().filter(|&(_, c)| matches!(c, ',' | ';')).find_map(|(start, _)| {
        let rest = skip_spaces(&text[start + 1..]);
        let mut chars = rest.chars();
        let name = chars.next().filter(|c| matches!(c, 'x' | 'y'))?;
        let mut rest = skip_spaces(chars.as_str());
        if let Some(inside) = rest.strip_prefix('(') {
            let after_t = skip_spaces(skip_spaces(inside).strip_prefix('t')?);
            rest = skip_spaces(after_t.strip_prefix(')')?);
        }
        let after = rest.strip_prefix('=')?;
        Some((name, start, text.len() - after.len()))
    })
}

/// A label that begins with a name, its pieces joined where they stand alike.
fn labelled(name: &str, pieces: Vec<vecscribe_parts::expression::Piece>) -> Pieces {
    let mut out: Pieces = Vec::new();
    for (text, raised) in
        std::iter::once((name.to_owned(), false)).chain(pieces.into_iter().map(|p| (p.text, p.place == Place::Raised)))
    {
        match out.last_mut() {
            Some(last) if last.1 == raised => last.0.push_str(&text),
            _ => out.push((text, raised)),
        }
    }
    out
}
