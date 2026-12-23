//! Photos and drawings that stand in a text: how they are written there.

use crate::chars::{after_word, beginning, float, is_space, key_and_value, six_figures, skip_upto, trim, trim_start, words};
use crate::model::{Align, Picture};
use crate::qr::read_qr_with_align;

const PHOTOS: [&str; 8] = [".jpg", ".jpeg", ".png", ".webp", ".bmp", ".gif", ".tif", ".tiff"];
const DRAWINGS: [&str; 2] = [".dxf", ".svg"];
/// What can be said about a photo or a drawing, in the order it is kept.
const SETTINGS: [&str; 8] = ["dark", "detail", "mode", "rotate", "thick", "x", "y", "sheet"];
/// Letters of a line of a fenced block that are looked at for a setting.
const SETTING_LENGTH: usize = 80;
const WIDEST: f64 = 1000.0;

/// Whether the name of a file is that of a photo.
pub fn is_photo(name: &str) -> bool {
    has_ending(name, &PHOTOS)
}

/// Whether the name of a file is that of a drawing.
pub fn is_drawing(name: &str) -> bool {
    has_ending(name, &DRAWINGS)
}

fn has_ending(name: &str, endings: &[&str]) -> bool {
    let name = name.to_lowercase();
    endings.iter().any(|ending| name.ends_with(ending))
}

/// `![caption](file.jpg){width=60 mode=waves align=right}` -> caption, picture, alignment.
pub(crate) fn picture_line(line: &str) -> Option<(&str, Picture, Align)> {
    let (caption, rest) = trim(line).strip_prefix("![")?.split_once(']')?;
    let rest = rest.strip_prefix('(')?;
    let (name, after) = rest.split_at(rest.find(|c| matches!(c, '(' | ')') || is_space(c))?);
    let after = after.strip_prefix(')').filter(|_| !name.is_empty())?;
    let options = match after {
        "" => "",
        _ => after.strip_prefix('{')?.strip_suffix('}').filter(|inside| !inside.contains(['{', '}']))?,
    };
    if name.contains("://") || !(is_photo(name) || is_drawing(name)) {
        return None;
    }
    let options: Vec<(&str, &str)> = words(options).map(|word| key_and_value(word).unwrap_or((word, ""))).collect();
    let value = |key: &str| options.iter().rev().find(|option| option.0 == key).map(|option| option.1);
    let says = |key: &str, value: &str| match key {
        "x" | "y" => length(value).is_some(),
        "sheet" => value.parse::<usize>().is_ok(),
        _ => !value.is_empty(),
    };
    let known = |key: &str| value(key).filter(|value| says(key, value)).map(|value| (key.to_owned(), value.to_owned()));
    let picture = Picture {
        name: name.to_owned(),
        data: Vec::new(),
        width: value("width").and_then(millimetres),
        options: SETTINGS.into_iter().filter_map(known).collect(),
    };
    Some((caption, picture, value("align").and_then(Align::named).unwrap_or(Align::Center)))
}

/// Writes the line of a picture.
pub(crate) fn write_picture(picture: &Picture, caption: &str, align: Align) -> String {
    let width = picture.width.filter(|&width| width != 0.0).map(|width| format!("width={}", six_figures(width)));
    let align = (align != Align::Center).then(|| format!("align={}", align.as_str()));
    let options = picture.options.iter().map(|(key, value)| format!("{key}={value}"));
    let options: Vec<String> = width.into_iter().chain(options).chain(align).collect();
    let written = format!("![{caption}]({})", picture.name);
    if options.is_empty() { written } else { format!("{written}{{{}}}", options.join(" ")) }
}

/// Where a picture or a table stands that is not in the text but at a place of its own on a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FreePlace {
    /// Counted from 1.
    pub sheet: usize,
    /// Of its left edge, mm from the left edge of the sheet.
    pub x: f64,
    /// Of its top edge, mm from the top of the sheet.
    pub y: f64,
}

/// `x=20 y=40 sheet=2`: the place a picture has of its own. It takes both lengths; the first sheet need not be said.
pub fn free_place(picture: &Picture) -> Option<FreePlace> {
    said_place(|key| picture.options.iter().rev().find(|(k, _)| k == key).map(|(_, value)| value.as_str()))
}

/// The place that `x`, `y` and `sheet` say.
pub(crate) fn said_place<'a>(value: impl Fn(&str) -> Option<&'a str>) -> Option<FreePlace> {
    let length = |key: &str| value(key).and_then(length).map(|mm| mm.clamp(0.0, WIDEST));
    let sheet = value("sheet").and_then(|sheet| sheet.parse().ok()).unwrap_or(1);
    Some(FreePlace { sheet: sheet.max(1), x: length("x")?, y: length("y")? })
}

// -- fenced blocks: their picture is made from what is written in them -------------------- //

const QR: &str = "code.qr";
const GRAPH: &str = "plot.graph";

/// Whether this is not the name of a file: nothing is looked up by it.
pub fn is_fenced(name: &str) -> bool {
    is_qr(name) || name.ends_with(".graph")
}

fn is_qr(name: &str) -> bool {
    name.ends_with(".qr")
}

/// The picture of a block with a word after its marks; `comma` is whether the decimal sign of the text is one.
pub(crate) fn fenced_picture(word: &str, lines: &[&str], comma: bool) -> Option<Picture> {
    let word = words(word).next().unwrap_or("").to_lowercase();
    let name = match &*word {
        "qr" | "qr-код" => QR,
        "graph" | "график" => GRAPH,
        _ => return None,
    };
    let mut widths = lines.iter().filter_map(|line| setting(line)).filter(|(key, _)| key == "width");
    let mut options = Vec::new();
    if comma && name == GRAPH {
        options.push(("comma".to_owned(), "true".to_owned()));
    }
    if !matches!(&*word, "qr" | "graph") {
        options.push(("fence".to_owned(), word));
    }
    let width = widths.next_back().and_then(|(_, value)| millimetres(value));
    Some(Picture { name: name.to_owned(), data: lines.join("\n").into_bytes(), width, options })
}

/// The key, in small letters, and the value of a line of a fenced block.
pub(crate) fn setting(line: &str) -> Option<(String, &str)> {
    let (key, value) = key_and_value(beginning(line, SETTING_LENGTH))?;
    Some((trim(key).to_lowercase(), trim(value)))
}

/// Where a block that is a picture stands; a faulty one is told when it is drawn.
pub(crate) fn fenced_align(picture: &Picture) -> Align {
    let align = if is_qr(&picture.name) {
        read_qr_with_align(&picture.data).ok().map(|(_, align)| align)
    } else {
        graph_align(&String::from_utf8_lossy(&picture.data))
    };
    align.unwrap_or(Align::Center)
}

/// The last `align = left` of a graph that stands alone; its parts may stand on several lines.
fn graph_align(text: &str) -> Option<Align> {
    let mut last = None;
    let mut rest = text;
    loop {
        rest = trim_start(rest);
        if let Some((word, after)) = align_setting(rest) {
            last = Some(word);
            rest = after;
        }
        match rest.split_once('\n') {
            Some((_, below)) => rest = below,
            None => return last.and_then(|word| Align::named(&word.to_lowercase())),
        }
    }
}

/// The word of `align = word`, and what stands after it, if that is the end of a line.
fn align_setting(text: &str) -> Option<(&str, &str)> {
    let value = trim_start(trim_start(after_word(text, "align")?).strip_prefix('=')?);
    let after = ["left", "center", "right"].into_iter().find_map(|word| after_word(value, word))?;
    let (_, rest) = skip_upto(after, usize::MAX, |c| c != '\n' && is_space(c));
    (rest.is_empty() || rest.starts_with('\n')).then(|| (&value[..value.len() - after.len()], rest))
}

/// The block a picture came from.
pub(crate) fn write_fenced(picture: &Picture) -> Vec<String> {
    let text = String::from_utf8_lossy(&picture.data);
    let kept = picture.options.iter().rev().find(|(key, _)| key == "fence").map(|(_, word)| word.as_str());
    let word = kept.filter(|word| !word.is_empty()).unwrap_or(if is_qr(&picture.name) { "qr" } else { "graph" });
    let is_free = |marks: &&str| !text.split('\n').any(|line| trim(line).starts_with(marks));
    let many = "`".repeat(text.chars().count() + 4);
    let marks = ["```", "~~~"].into_iter().find(is_free).unwrap_or(&many);
    let mut out = vec![format!("{marks}{word}")];
    if !text.is_empty() {
        out.push(text.into_owned());
    }
    out.push(marks.to_owned());
    out
}

fn millimetres(text: &str) -> Option<f64> {
    length(text).filter(|&value| value > 0.0).map(|value| value.min(WIDEST))
}

/// `60`, `6,5` or `60mm`.
fn length(text: &str) -> Option<f64> {
    float(&text.strip_suffix("mm").unwrap_or(text).replace(',', ".")).filter(|value| value.is_finite())
}
