//! SVG drawings: `plain_svg` and `_read_svg` of VecScribe for Python, with `svgelements` 1.9.6 ported as far as they
//! use it.

mod parse;
mod path;
mod values;
mod xml;

use vecscribe_geometry::Point;
use vecscribe_geometry::python::{python_float, sum};
use vecscribe_pictures::DrawError;
use vecscribe_pictures::lettering::Sheet;
use vecscribe_text::is_space;

use self::parse::{Item, Shape, Text};
use self::path::{Kind, P, Path, subpaths};
use self::values::{Fail, Matrix};
use crate::{NO_CODE, curve, refusal};

/// Mm in a pixel of CSS.
const K: f64 = 25.4 / 96.0;

/// `_numbers`: the numbers of a list like a `stroke-dasharray`; none when one of them is not a number.
pub(crate) fn numbers(text: Option<&str>) -> Vec<f64> {
    let mut out = Vec::new();
    for word in text.unwrap_or_default().replace(',', " ").split(is_space).filter(|w| !w.is_empty()) {
        match python_float(word.trim_end_matches(['p', 'x', 'm', 't'])) {
            Some(v) => out.push(v),
            None => return Vec::new(),
        }
    }
    out
}

fn unreadable(name: &str, text: &str) -> DrawError {
    let why = if text.is_empty() { name.to_owned() } else { format!("{name}: {text}") };
    let mut values = serde_json::Map::new();
    values.insert("why".to_owned(), text.into());
    DrawError::new("drawing_unreadable", values, format!("cannot read the SVG: {why}"))
}

fn refused(e: Fail) -> DrawError {
    match e {
        Fail::Value(text) => unreadable("ValueError", &text),
        Fail::Other("drawing_lines", text) => refusal("drawing_lines", text),
        Fail::Other(name, text) => unreadable(name, &text),
        Fail::NotPorted(text) => refusal("not_ported", text),
    }
}

/// `_read_svg`: the lines and letters of an SVG file.
pub(crate) fn read(data: &[u8], sheet: &mut Sheet) -> Result<(), DrawError> {
    if data[..data.len().min(20_000)].windows(8).any(|w| w == b"<!ENTITY") {
        return Err(refusal(NO_CODE, "SVG files that define entities are not accepted"));
    }
    let root = xml::tree(data).and_then(xml::plain).map_err(refused)?;
    let items = parse::items(&root).map_err(refused)?;
    for item in &items {
        match item {
            Item::Text(t) => {
                if t.text.as_deref().is_some_and(|s| !s.is_empty()) && !hidden(&t.values) {
                    svg_text(t, sheet)?;
                }
            }
            Item::Shape(s) => {
                if !hidden(&s.values) {
                    draw_shape(s, sheet).map_err(refused)?;
                }
            }
        }
    }
    Ok(())
}

fn hidden(values: &parse::Values) -> bool {
    values.get("display").is_some_and(|d| d == "none")
        || values.get("visibility").is_some_and(|v| v == "hidden" || v == "collapse")
}

/// Whether a colour is drawn: there, not see-through and not white.
fn shown(c: values::Colour) -> bool {
    c.is_some_and(|v| (v & 0xff) != 0 && !((v & 0xff) == 0xff && ((v >> 8) & 0xff_ffff) == 0xff_ffff))
}

fn draw_shape(e: &Shape, sheet: &mut Sheet) -> Result<(), Fail> {
    let stroke = shown(e.stroke);
    let fill = shown(e.fill);
    let mut path = Path { segs: e.segs.clone() };
    if let Some(d) = &e.inherited_d {
        path.parse(d).map_err(|f| match f {
            Fail::Value(t) => Fail::Other("ValueError", t),
            other => other,
        })?;
    }
    let shown_by: Matrix = e.transform;
    let size = shown_by.determinant().abs().sqrt() * K;
    let of = |q: P| {
        let (x, y) = shown_by.apply(q.x, q.y);
        Point::new(x * K, y * K)
    };
    let mut loops: Vec<Vec<Point>> = Vec::new();
    for sub in subpaths(&path.segs) {
        let mut points: Vec<Point> = Vec::new();
        for seg in sub {
            let Some(end) = seg.end else { continue };
            if seg.kind == Kind::Move {
                points = vec![of(end)];
            } else if matches!(seg.kind, Kind::Line | Kind::Close) {
                points.push(of(end));
            } else {
                let length = seg.length(1e-2)? * size;
                let failed = std::cell::RefCell::new(None);
                let chords = curve(
                    |t| match seg.point(t) {
                        Ok(q) => of(q),
                        Err(f) => {
                            failed.borrow_mut().get_or_insert(f);
                            Point::new(f64::NAN, f64::NAN)
                        }
                    },
                    length,
                );
                if let Some(f) = failed.into_inner() {
                    return Err(f);
                }
                let chords = chords.ok_or_else(|| Fail::Other("ValueError", "cannot convert float NaN to integer".to_owned()))?;
                points.extend_from_slice(&chords[1..]);
            }
        }
        if !points.is_empty() {
            loops.push(points);
        }
    }
    let failed = |e: DrawError| Fail::Other("drawing_lines", e.message);
    if stroke {
        let weight = e.stroke_width * size;
        let mut pattern: Vec<f64> =
            numbers(e.values.get("stroke-dasharray").map(String::as_str)).iter().map(|v| v * size).collect();
        if pattern.len() % 2 == 1 {
            pattern.extend_from_within(..);
        }
        let start = sum(numbers(e.values.get("stroke-dashoffset").map(String::as_str)).into_iter().take(1)) * size;
        for points in loops {
            sheet.add_from(points, weight, pattern.clone(), start).map_err(failed)?;
        }
    } else if fill {
        sheet.fill(loops, 0.0).map_err(failed)?;
    }
    Ok(())
}

/// `_svg_text`: a text at its place, as wide as the stroke font writes it.
fn svg_text(e: &Text, sheet: &mut Sheet) -> Result<(), DrawError> {
    let size = (if e.font_size == 0.0 { 16.0 } else { e.font_size }) * 0.7; // capitals of a normal font
    let text: Vec<&str> = e.text.as_deref().unwrap_or_default().split(is_space).filter(|w| !w.is_empty()).collect();
    let text = text.join(" ");
    let width = sheet.text_width(&text) * size;
    let shift = match e.anchor.as_str() {
        "middle" => -width / 2.0,
        "end" => -width,
        _ => 0.0,
    };
    let m = e.transform;
    let (x0, y0) = (e.x, e.y);
    sheet.text(
        &text,
        |x, y| {
            let (px, py) = m.apply(x0 + shift + x * size, y0 - y * size);
            Point::new(px * K, py * K)
        },
        0.0,
    )
}
