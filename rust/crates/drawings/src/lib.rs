//! Engineering drawings (DXF, vector PDF, SVG) as pen strokes, true to scale: `drawing.py` of VecScribe for Python.
//!
//! Lines keep their types: dashes are separate strokes, a thick line is drawn by two passes next to each other.
//! Lettering is written with a stroke font, because the outlines of a normal font would come out hollow.

mod documents;
mod dxf;
mod pdf;
mod pdf_text;
mod ruling;
mod svg;

use std::sync::Arc;

pub use documents::{Keep, file_as_text, load_document, text_format};
pub use pdf_text::{LEAST_PICTURE, MAX_PICTURES, page_count, parse_pdf, select_pages, trace_page};
use serde_json::{Map, Value};
use vecscribe_fonts::StrokeFont;
use vecscribe_geometry::python::{hypot, largest, max, min, python_float, python_int, smallest};
use vecscribe_geometry::{Point, distance};
pub use vecscribe_pictures::DrawError;
use vecscribe_pictures::lettering::{PEN_STEP, Sheet, dashed};

/// Mm; and clearly thicker than the thin lines of the same drawing.
const THICK: f64 = 0.45;
/// Mm, the smallest gap between dashes that still shows on paper.
const GAP: f64 = 1.0;

/// The code of an error Python gives none.
const NO_CODE: &str = "DocumentError";

/// An error of drawings, with its code and English text.
pub(crate) fn refusal(code: &str, message: impl Into<String>) -> DrawError {
    DrawError::new(code, Map::new(), message)
}

/// How the letters of a drawing are written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lettering {
    /// With the technical font.
    #[default]
    Technical,
    /// With the font of the notes.
    Chosen,
}

/// The settings of a drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawingOptions {
    /// 0.5 is 1:2; nought: as large as the sheet allows.
    pub scale: f64,
    /// Degrees, clockwise.
    pub rotate: u32,
    /// Two passes for thick lines.
    pub thick: bool,
    /// Which font writes the letters.
    pub lettering: Lettering,
}

impl Default for DrawingOptions {
    fn default() -> Self {
        Self { scale: 0.0, rotate: 0, thick: true, lettering: Lettering::Technical }
    }
}

/// Whether Python takes a value as true.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// `str(value)` of Python, as far as the settings need it.
fn python_str(v: &Value) -> String {
    match v {
        Value::Null => "None".to_owned(),
        Value::Bool(true) => "True".to_owned(),
        Value::Bool(false) => "False".to_owned(),
        Value::String(s) => s.clone(),
        Value::Number(n) if n.is_f64() => {
            let f = n.as_f64().unwrap_or(0.0);
            if f.fract() == 0.0 && f.abs() < 1e16 { format!("{f:.1}") } else { format!("{f}") }
        }
        other => other.to_string(),
    }
}

impl DrawingOptions {
    /// `DrawingOptions.build`: from settings by name, as the page sends them.
    ///
    /// # Errors
    ///
    /// A value that is not a number, or one the drawing does not know.
    pub fn build(values: &Map<String, Value>) -> Result<Self, DrawError> {
        let not_a_number = || refusal(NO_CODE, "a drawing setting is not a number");
        let given = |key: &str| values.get(key).filter(|v| truthy(v));
        let scale = match given("scale") {
            None => 0.0,
            Some(Value::Bool(_)) => 1.0,
            Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
            Some(Value::String(s)) => python_float(s).ok_or_else(not_a_number)?,
            Some(_) => return Err(not_a_number()),
        };
        let rotate = match given("rotate") {
            None => 0,
            Some(Value::Bool(_)) => 1,
            Some(Value::Number(n)) => match (n.as_i64(), n.as_f64()) {
                (Some(i), _) => i,
                (None, Some(f)) if f.is_finite() => f.trunc() as i64,
                _ => return Err(not_a_number()),
            },
            Some(Value::String(s)) => python_int(s).ok_or_else(not_a_number)?,
            Some(_) => return Err(not_a_number()),
        };
        let thick = values.get("thick").is_none_or(|v| !["false", "0", "no"].contains(&python_str(v).to_lowercase().as_str()));
        let lettering = given("lettering").map_or_else(|| "technical".to_owned(), python_str);
        let lettering = match lettering.as_str() {
            "technical" => Some(Lettering::Technical),
            "chosen" => Some(Lettering::Chosen),
            _ => None,
        };
        let scale_known = scale == 0.0 || (0.001..=1000.0).contains(&scale);
        match (lettering, scale_known, [0, 90, 180, 270].contains(&rotate)) {
            (Some(lettering), true, true) => Ok(Self { scale, rotate: rotate as u32, thick, lettering }),
            _ => Err(refusal(NO_CODE, "unknown drawing setting")),
        }
    }
}

/// A drawing made strokes.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawn {
    /// Mm from the drawing's top left corner.
    pub strokes: Vec<Vec<Point>>,
    /// Mm on paper.
    pub width: f64,
    /// Mm on paper.
    pub height: f64,
    /// 0.5 is 1:2.
    pub scale: f64,
    /// Characters no font has, in order.
    pub missing: Vec<String>,
}

/// DXF and SVG always are drawings, a PDF is when it is asked to be taken as one.
#[must_use]
pub fn is_drawing(filename: &str, asked: bool) -> bool {
    let name = filename.to_lowercase();
    name.ends_with(".dxf") || name.ends_with(".svg") || (asked && name.ends_with(".pdf"))
}

/// `os.path.splitext(name)[1]` of POSIX: from the last dot of the last part, unless that part only begins with dots.
fn extension(name: &str) -> &str {
    let base = &name[name.rfind('/').map_or(0, |i| i + 1)..];
    match base.rfind('.') {
        Some(dot) if base[..dot].chars().any(|c| c != '.') => &base[dot..],
        _ => "",
    }
}

/// `draw_drawing`: what the pen has to draw, `page` of a PDF from 1.
///
/// # Errors
///
/// A file that cannot be read, a drawing without lines, or one that does not fit into `width` × `height` mm at the
/// scale asked for.
pub fn draw_drawing(
    data: &[u8],
    filename: &str,
    options: &DrawingOptions,
    fonts: impl IntoIterator<Item = Arc<StrokeFont>>,
    (width, height): (f64, f64),
    page: usize,
) -> Result<Drawn, DrawError> {
    let mut sheet = Sheet::new(fonts).map_err(|e| refusal("font", e.to_string()))?;
    match extension(filename).to_lowercase().as_str() {
        ".pdf" => pdf::read(data, &mut sheet, page)?,
        ".svg" => svg::read(data, &mut sheet)?,
        ".dxf" => dxf::read(data, &mut sheet)?,
        _ => return Err(refusal(NO_CODE, format!("not a drawing: {filename}"))),
    }
    if sheet.lines.is_empty() {
        return Err(refusal("drawing_empty", "the drawing has no lines: a scan is a picture, open it as a photo"));
    }
    let missing = sheet.missing();
    let lines: Vec<_> =
        sheet.lines.into_iter().map(|ln| (turned(&ln.points, options.rotate), ln.weight, ln.dashes, ln.start)).collect();
    let all = || lines.iter().flat_map(|(points, ..)| points.iter());
    let (x0, y0) = (smallest(all().map(|p| p.x)).unwrap_or(0.0), smallest(all().map(|p| p.y)).unwrap_or(0.0));
    let (w, h) = (largest(all().map(|p| p.x)).unwrap_or(0.0) - x0, largest(all().map(|p| p.y)).unwrap_or(0.0) - y0);
    let room = if options.thick { PEN_STEP } else { 0.0 }; // the second pass must fit, too
    let fit = min(
        if w == 0.0 { f64::INFINITY } else { (width - room) / w },
        if h == 0.0 { f64::INFINITY } else { (height - room) / h },
    );
    if !fit.is_finite() {
        return Err(refusal(NO_CODE, "the drawing is a single point"));
    }
    let k = if options.scale == 0.0 { fit } else { options.scale };
    if k > fit * 1.0005 {
        let mut values = Map::new();
        values.insert("size".into(), format!("{:.0}×{:.0}", w * k, h * k).into());
        values.insert("room".into(), format!("{width:.0}×{height:.0}").into());
        values.insert("most".into(), ratio(fit).into());
        return Err(DrawError::new(
            "drawing_large",
            values,
            format!(
                "the drawing is {:.0} x {:.0} mm at this scale and the plotter reaches {width:.0} x {height:.0} mm: \
                 choose a smaller scale (at most {})",
                w * k,
                h * k,
                general(fit, 3)
            ),
        ));
    }
    let half = room / 2.0;
    let thick = thick_from(lines.iter().map(|(_, weight, ..)| *weight));
    let mut strokes = Vec::new();
    for (points, weight, dashes, start) in &lines {
        let points: Vec<Point> = points.iter().map(|p| Point::new((p.x - x0) * k + half, (p.y - y0) * k + half)).collect();
        let pattern: Vec<f64> = dashes.iter().map(|d| d.abs() * k).collect();
        let narrowest = smallest(pattern.iter().skip(1).step_by(2).copied()).unwrap_or(0.0);
        let grow = max(1.0, GAP / max(narrowest, 1e-3));
        let grown: Vec<f64> = pattern.iter().map(|d| d * grow).collect();
        for part in dashed(&points, &grown, start * k * grow) {
            if options.thick && *weight >= thick && part.len() > 1 {
                strokes.push(beside(&part, PEN_STEP / 2.0));
                strokes.push(beside(&part, -PEN_STEP / 2.0));
            } else {
                strokes.push(part);
            }
        }
    }
    Ok(Drawn { strokes, width: w * k + room, height: h * k + room, scale: k, missing })
}

/// `format(value, f".{figures}g")` of Python.
fn general(value: f64, figures: usize) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "nan".to_owned()
        } else if value > 0.0 {
            "inf".to_owned()
        } else {
            "-inf".to_owned()
        };
    }
    let figures = figures.max(1);
    let scientific = format!("{value:.*e}", figures - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i64 = exponent.parse().unwrap_or(0);
    let trim = |t: &str| if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_owned() } else { t.to_owned() };
    if (-4..figures as i64).contains(&exponent) {
        let places = usize::try_from(figures as i64 - 1 - exponent).unwrap_or(0);
        return trim(&format!("{value:.places$}"));
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{sign}{:02}", trim(mantissa), exponent.abs())
}

/// The scale as a ratio, rounded to the smaller side.
fn ratio(scale: f64) -> String {
    if scale >= 1.0 {
        format!("{}:1", general((scale * 100.0).floor() / 100.0, 6))
    } else {
        format!("1:{}", general((100.0 / scale).ceil() / 100.0, 6))
    }
}

fn turned(points: &[Point], degrees: u32) -> Vec<Point> {
    points
        .iter()
        .map(|p| match degrees {
            90 => Point::new(-p.y, p.x),
            180 => Point::new(-p.x, -p.y),
            270 => Point::new(p.y, -p.x),
            _ => *p,
        })
        .collect()
}

/// From which weight a line is thick: clearly thicker than the thin ones; none are without weights.
fn thick_from(weights: impl Iterator<Item = f64>) -> f64 {
    match smallest(weights.filter(|w| *w > 0.02)) {
        Some(thinnest) => max(THICK, 1.6 * thinnest),
        None => f64::INFINITY,
    }
}

/// The line moved sideways by `d`, corners mitred.
fn beside(points: &[Point], d: f64) -> Vec<Point> {
    let closed = points.len() > 2 && distance(points[0], points[points.len() - 1]) < 1e-6;
    let pts: Vec<Point> =
        points.iter().enumerate().filter(|&(i, p)| i == 0 || distance(*p, points[i - 1]) > 1e-9).map(|(_, p)| *p).collect();
    if pts.len() < 2 {
        return points.to_vec();
    }
    let normals: Vec<(f64, f64)> = pts
        .windows(2)
        .map(|w| {
            let n = hypot(w[1].x - w[0].x, w[1].y - w[0].y);
            (-(w[1].y - w[0].y) / n, (w[1].x - w[0].x) / n)
        })
        .collect();
    let last = normals.len() - 1;
    pts.iter()
        .enumerate()
        .map(|(i, p)| {
            let a = if i > 0 {
                normals[i - 1]
            } else if closed {
                normals[last]
            } else {
                normals[0]
            };
            let b = if i < normals.len() {
                normals[i]
            } else if closed {
                normals[0]
            } else {
                normals[last]
            };
            let (mx, my) = (a.0 + b.0, a.1 + b.1);
            let size = mx * mx + my * my;
            let f = if size > 1e-6 { min(2.0 / size, 2.0) } else { 0.0 };
            Point::new(p.x + mx * f * d, p.y + my * f * d)
        })
        .collect()
}

/// A smooth curve as chords, finer where it is long; none when its length is not a number.
pub(crate) fn curve(at: impl Fn(f64) -> Point, length: f64) -> Option<Vec<Point>> {
    let chords = (length.sqrt() * 3.0).ceil();
    if !chords.is_finite() {
        return None;
    }
    let n = (chords as i64).clamp(4, 400);
    Some((0..=n).map(|i| at(i as f64 / n as f64)).collect())
}

/// A cubic Bézier curve as chords.
pub(crate) fn cubic(p0: Point, p1: Point, p2: Point, p3: Point) -> Option<Vec<Point>> {
    let at = |t: f64| {
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        Point::new(a * p0.x + b * p1.x + c * p2.x + d * p3.x, a * p0.y + b * p1.y + c * p2.y + d * p3.y)
    };
    curve(at, distance(p0, p1) + distance(p1, p2) + distance(p2, p3))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_are_those_of_python() {
        assert_eq!(extension("a.SVG"), ".SVG");
        assert_eq!(extension(".svg"), "");
        assert_eq!(extension("dir/..svg"), "");
        assert_eq!(extension("a..svg"), ".svg");
        assert_eq!(extension("a.b/c"), "");
    }

    #[test]
    fn ratios_are_rounded_to_the_smaller_side() {
        assert_eq!(ratio(2.5), "2.5:1");
        assert_eq!(ratio(0.3), "1:3.34");
        assert_eq!(general(0.123456, 3), "0.123");
        assert_eq!(general(1234.0, 3), "1.23e+03");
    }

    #[test]
    fn settings_are_read_as_python_reads_them() {
        let map = |text: &str| serde_json::from_str::<Map<String, Value>>(text).expect("a map");
        let o = DrawingOptions::build(&map(r#"{"scale": "0.5", "rotate": "90", "thick": 0, "lettering": "chosen"}"#));
        assert_eq!(o, Ok(DrawingOptions { scale: 0.5, rotate: 90, thick: false, lettering: Lettering::Chosen }));
        assert!(DrawingOptions::build(&map(r#"{"thick": 0.0}"#)).is_ok_and(|o| o.thick));
        assert!(DrawingOptions::build(&map(r#"{"thick": null}"#)).is_ok_and(|o| o.thick));
        assert!(
            DrawingOptions::build(&map(r#"{"scale": "x"}"#)).is_err_and(|e| e.message == "a drawing setting is not a number")
        );
        assert!(DrawingOptions::build(&map(r#"{"rotate": 45}"#)).is_err_and(|e| e.message == "unknown drawing setting"));
    }
}
