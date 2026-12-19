//! Word files (.docx) as blocks: paragraphs, headings, lists, tables, formulas, pictures and text boxes.

use std::collections::HashMap;

use roxmltree::Node as El;

use crate::chars::{decimal_value, is_decimal, is_space, trim};
use crate::error::DocumentError;
use crate::model::{Align, Block, Cell, Figure, Kind, Picture, Shift, Span, Table};
use crate::omml::{self, M, W, children, is_properties, readable, symbol};
use crate::tables::make_table;
use crate::xml::{self, XmlError};
use crate::zip::Archive;

const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const A: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const WPS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
const WPG: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup";
const WPC: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas";
const SVG: &str = "http://schemas.microsoft.com/office/drawing/2016/SVG/main";
const VML: &str = "urn:schemas-microsoft-com:vml";
const OFFICE: &str = "urn:schemas-microsoft-com:office:office";
const MAX_XML: u64 = 64 * 1024 * 1024;
const MAX_PICTURE: u64 = 32 * 1024 * 1024;
const MAX_PICTURES: u64 = 128 * 1024 * 1024;
const READABLE: [&str; 8] = [".png", ".jpg", ".jpeg", ".gif", ".bmp", ".tif", ".tiff", ".webp"];
/// mm: smaller pictures are points and dashes, a larger width is nonsense.
const LEAST: f64 = 3.0;
const MOST: f64 = 5000.0;
const CAPTIONS: [&str; 2] = ["caption", "название объекта"];
/// Elements one in the other.  Python 3.13 gives up at its limit of calls, between 990 and 1000 elements deep, by
/// what is nested (`tools/` has no check of it: `sdt` around a paragraph is read 997 deep, inside one 992).
const MAX_NESTING: usize = 995;

fn unreadable(e: impl std::fmt::Display) -> DocumentError {
    DocumentError::File { message: format!("not a readable .docx file: {e}"), code: "DocumentError", values: Vec::new() }
}

fn plain_error(message: String) -> DocumentError {
    DocumentError::File { message, code: "DocumentError", values: Vec::new() }
}

/// Why a part is not read: an answer of its own, or what Python catches and words.
enum Fault {
    Document(DocumentError),
    Broken(String),
    Missing(String),
}

/// The text of a part of the package.
fn xml_text(archive: &Archive<'_>, name: &str) -> Result<String, Fault> {
    let size = archive.size(name).map_err(|e| if e.missing { Fault::Missing(e.message) } else { Fault::Broken(e.message) })?;
    if size > MAX_XML {
        return Err(Fault::Document(plain_error(format!("{name} is too large"))));
    }
    let raw = archive.read(name).map_err(|e| Fault::Broken(e.message))?;
    xml::read(&raw).map_err(|e| match e {
        XmlError::Entities => Fault::Document(plain_error(format!("{name} contains entity declarations"))),
        XmlError::Broken(e) => Fault::Broken(e),
    })
}

fn parsed(text: &str) -> Result<roxmltree::Document<'_>, Fault> {
    xml::parse(text).map_err(|e| match e {
        XmlError::Broken(e) => Fault::Broken(e),
        XmlError::Entities => Fault::Broken("entities".to_owned()),
    })
}

fn into_error(fault: Fault) -> DocumentError {
    match fault {
        Fault::Document(e) => e,
        Fault::Broken(e) | Fault::Missing(e) => unreadable(e),
    }
}

/// The blocks of a Word file.
///
/// # Errors
///
/// A file that is no Word file, or one of parts too large or too deep.
pub fn parse_docx(data: &[u8]) -> Result<Vec<Block>, DocumentError> {
    xml::with_room(|| read_docx(data))
}

fn read_docx(data: &[u8]) -> Result<Vec<Block>, DocumentError> {
    let archive = Archive::new(data).map_err(|e| unreadable(e.message))?;
    let text = xml_text(&archive, "word/document.xml").map_err(into_error)?;
    if xml::nesting(&text) > MAX_NESTING {
        return Err(unreadable("too deeply nested"));
    }
    let root = parsed(&text).map_err(into_error)?;
    let styles = style_names(&archive).map_err(into_error)?;
    let ordered = ordered_lists(&archive).map_err(into_error)?;
    let pictures = Pictures::new(&archive)?;
    let root = root.root_element();
    let body = xml::find_one(root, W, "body").unwrap_or(root);
    Ok(Reader { styles, ordered, pictures, counters: HashMap::new() }.read(body))
}

fn style_names(archive: &Archive<'_>) -> Result<HashMap<String, String>, Fault> {
    let text = match xml_text(archive, "word/styles.xml") {
        Err(Fault::Missing(_)) => return Ok(HashMap::new()),
        other => other?,
    };
    let root = parsed(&text)?;
    let mut out = HashMap::new();
    for style in xml::iter(root.root_element(), W, "style") {
        if let Some(name) = xml::find_one(style, W, "name") {
            out.insert(
                style.attribute((W, "styleId")).unwrap_or("").to_owned(),
                name.attribute((W, "val")).unwrap_or("").to_lowercase(),
            );
        }
    }
    Ok(out)
}

/// numId: true for numbered lists, false for bullets.
fn ordered_lists(archive: &Archive<'_>) -> Result<HashMap<String, bool>, Fault> {
    let text = match xml_text(archive, "word/numbering.xml") {
        Err(Fault::Missing(_)) => return Ok(HashMap::new()),
        other => other?,
    };
    let root = parsed(&text)?;
    let mut abstract_lists: HashMap<Option<&str>, bool> = HashMap::new();
    for list in xml::iter(root.root_element(), W, "abstractNum") {
        let format = xml::find_all(list, W, "lvl").find_map(|level| xml::find_one(level, W, "numFmt"));
        abstract_lists
            .insert(list.attribute((W, "abstractNumId")), format.is_some_and(|f| f.attribute((W, "val")) != Some("bullet")));
    }
    let mut out = HashMap::new();
    for num in xml::iter(root.root_element(), W, "num") {
        let ordered = xml::find_one(num, W, "abstractNumId")
            .is_some_and(|reference| abstract_lists.get(&reference.attribute((W, "val"))).copied().unwrap_or(false));
        out.insert(num.attribute((W, "numId")).unwrap_or("").to_owned(), ordered);
    }
    Ok(out)
}

// ---- pictures -------------------------------------------------------------------------------- //

/// The files of the package that paragraphs refer to; nothing outside of it.
struct Pictures<'z> {
    archive: &'z Archive<'z>,
    /// The largest file of one.
    most: u64,
    /// What all may still take.
    room: u64,
    read: HashMap<String, Vec<u8>>,
    targets: HashMap<String, String>,
}

impl<'z> Pictures<'z> {
    fn new(archive: &'z Archive<'z>) -> Result<Self, DocumentError> {
        let mut out = Self { archive, most: MAX_PICTURE, room: MAX_PICTURES, read: HashMap::new(), targets: HashMap::new() };
        let text = match xml_text(archive, "word/_rels/document.xml.rels") {
            Ok(text) => text,
            Err(Fault::Document(e)) => return Err(e),
            Err(_) => return Ok(out),
        };
        let Ok(rels) = parsed(&text) else { return Ok(out) };
        for rel in rels.root_element().descendants().filter(roxmltree::Node::is_element) {
            let part = part(rel.attribute("Target").unwrap_or(""));
            if !part.is_empty() && rel.attribute("TargetMode").unwrap_or("").to_lowercase() != "external" {
                out.targets.insert(rel.attribute("Id").unwrap_or("").to_owned(), part);
            }
        }
        Ok(out)
    }

    /// The first one that can be drawn.
    fn picture(&mut self, ids: &[String], width: Option<f64>) -> Option<Picture> {
        let names: Vec<String> = ids.iter().filter_map(|id| self.targets.get(id).cloned()).collect();
        for svg in [false, true] {
            for name in &names {
                let lower = name.to_lowercase();
                let fits = if svg { lower.ends_with(".svg") } else { READABLE.iter().any(|ending| lower.ends_with(ending)) };
                let data = if fits { self.data(name) } else { Vec::new() };
                if !data.is_empty() {
                    let base = name.rsplit('/').next().unwrap_or(name).to_owned();
                    return Some(Picture { name: base, data, width, options: Vec::new() });
                }
            }
        }
        None
    }

    fn data(&mut self, name: &str) -> Vec<u8> {
        if !self.read.contains_key(name) {
            let data = match self.archive.size(name) {
                Ok(size) if size <= self.most.min(self.room) => self.archive.read(name).unwrap_or_default(),
                _ => Vec::new(),
            };
            self.room = self.room.saturating_sub(data.len() as u64);
            self.read.insert(name.to_owned(), data);
        }
        self.read[name].clone()
    }
}

/// `posixpath.normpath`.
fn normpath(path: &str) -> String {
    if path.is_empty() {
        return ".".to_owned();
    }
    let slashes = if path.starts_with("//") && !path.starts_with("///") { 2 } else { usize::from(path.starts_with('/')) };
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        if part.is_empty() || part == "." {
            continue;
        }
        if part != ".." || (slashes == 0 && parts.is_empty()) || parts.last() == Some(&"..") {
            parts.push(part);
        } else {
            parts.pop();
        }
    }
    let joined = format!("{}{}", "/".repeat(slashes), parts.join("/"));
    if joined.is_empty() { ".".to_owned() } else { joined }
}

/// The name of a part in the package; nothing if it would leave it.
fn part(target: &str) -> String {
    let scheme = {
        let mut chars = target.chars();
        chars.next().is_some_and(|c| c.is_ascii_alphabetic()) && {
            let rest: String = chars.take_while(|&c| crate::is_alnum(c) || "_+.-".contains(c)).collect();
            target[1 + rest.len()..].starts_with(':')
        }
    };
    if target.is_empty() || target.contains('\\') || target.contains('\0') || target.starts_with("//") || scheme {
        return String::new();
    }
    let joined = if target.starts_with('/') { target.to_owned() } else { format!("word/{target}") };
    let name = normpath(&joined);
    if name.starts_with("..") { String::new() } else { name.trim_start_matches('/').to_owned() }
}

// ---- a paragraph ------------------------------------------------------------------------------ //

/// A block, and whether it is the caption of a picture.
#[derive(Debug, Clone)]
struct Tagged {
    block: Block,
    caption: bool,
}

fn tagged(block: Block) -> Tagged {
    Tagged { block, caption: false }
}

/// What a paragraph says, in its order; a block in it is a formula on a line of its own.
enum Part {
    Span(Span),
    Block(Block),
}

struct Flow {
    align: Align,
    parts: Vec<Part>,
    /// Pictures and text boxes.
    after: Vec<Tagged>,
    page_break: bool,
}

impl Flow {
    fn inline(&self, between: &str) -> Vec<Span> {
        let mut out: Vec<Span> = Vec::new();
        for part in &self.parts {
            match part {
                Part::Span(span) => out.push(span.clone()),
                Part::Block(block) => {
                    let math = block.spans.first().and_then(|span| span.math.clone());
                    if out.last().is_some_and(|last| !last.text.ends_with(between)) {
                        out.push(Span::new(between));
                    }
                    let math = math.map(|mut math| {
                        math.place = crate::formula::Place::Line;
                        math
                    });
                    out.push(Span { math, ..Span::new(block.text()) });
                    out.push(Span::new(between));
                }
            }
        }
        if matches!(self.parts.last(), Some(Part::Block(_))) {
            out.pop();
        }
        out
    }
}

/// A paragraph, or a formula standing between the paragraphs as one.
#[derive(Clone, Copy)]
enum Para<'a, 'i> {
    Paragraph(El<'a, 'i>),
    Formula(El<'a, 'i>),
}

impl<'a, 'i> Para<'a, 'i> {
    fn of(el: El<'a, 'i>) -> Self {
        if xml::is(el, W, "p") { Self::Paragraph(el) } else { Self::Formula(el) }
    }

    fn props(self) -> Option<El<'a, 'i>> {
        match self {
            Self::Paragraph(p) => xml::find_one(p, W, "pPr"),
            Self::Formula(_) => None,
        }
    }

    fn children(self) -> Vec<El<'a, 'i>> {
        match self {
            Self::Paragraph(p) => children(p),
            Self::Formula(el) => vec![el],
        }
    }
}

fn is_paragraph(el: El<'_, '_>) -> bool {
    xml::is(el, W, "p") || xml::is(el, M, "oMath") || xml::is(el, M, "oMathPara")
}

/// The children, also those inside content controls.
fn unwrapped<'a, 'i>(parent: El<'a, 'i>, tag: &str) -> Vec<El<'a, 'i>> {
    let mut out = Vec::new();
    for el in children(parent) {
        let wrapper = el.tag_name().namespace() == Some(W)
            && matches!(el.tag_name().name(), "sdt" | "sdtContent" | "customXml" | "smartTag" | "ins" | "moveTo");
        if wrapper {
            out.extend(unwrapped(el, tag));
        } else if tag.is_empty() || xml::is(el, W, tag) {
            out.push(el);
        }
    }
    out
}

fn says(spans: &[Span]) -> bool {
    spans.iter().any(|span| !trim(&span.text).is_empty())
}

fn paragraph_block(spans: Vec<Span>, align: Align, indent: bool) -> Block {
    Block { kind: Kind::Paragraph { indent, scale: 1.0 }, spans, align }
}

fn paragraphs(flow: Flow) -> Vec<Block> {
    let mut out = Vec::new();
    let mut part: Vec<Span> = Vec::new();
    for (n, item) in flow.parts.into_iter().map(Some).chain([None]).enumerate() {
        let item = match item {
            Some(Part::Span(span)) => {
                part.push(span);
                continue;
            }
            Some(Part::Block(block)) => Some(block),
            None => None,
        };
        if says(&part) {
            let indent = flow.align == Align::Left && n == part.len();
            out.push(paragraph_block(std::mem::take(&mut part), flow.align, indent));
        }
        out.extend(item);
        part.clear();
    }
    out
}

fn table_lines(table: &Table) -> Vec<Span> {
    let mut out = Vec::new();
    for (n, row) in table.rows.iter().enumerate() {
        if n > 0 {
            out.push(Span::new("\n"));
        }
        for (i, cell) in row.iter().flatten().enumerate() {
            if i > 0 {
                out.push(Span::new("  "));
            }
            out.extend(cell.spans.iter().cloned());
        }
    }
    out
}

fn math(el: El<'_, '_>, display: bool) -> Vec<Span> {
    let formula = omml::formula(el, display);
    let text = formula.text();
    if text.is_empty() { Vec::new() } else { vec![Span { math: Some(formula), ..Span::new(text) }] }
}

fn formulas<'a, 'i>(el: El<'a, 'i>, out: &mut Vec<El<'a, 'i>>) {
    for child in children(el) {
        if xml::is(child, M, "oMath") {
            out.push(child);
        } else {
            formulas(child, out);
        }
    }
}

/// `min(200, max(0, int(val)))` of a property, or what is usual.
fn number(props: Option<El<'_, '_>>, tag: &str, usual: i64) -> i64 {
    let Some(el) = props.and_then(|props| xml::find_one(props, W, tag)) else { return usual };
    int(el.attribute((W, "val")).unwrap_or("")).map_or(usual, |n| n.clamp(0, 200))
}

/// `int(text)`, as large as it may be.
fn int(text: &str) -> Option<i64> {
    let body = trim(text);
    let (negative, digits) = match body.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, body.strip_prefix('+').unwrap_or(body)),
    };
    if digits.is_empty() || digits.starts_with('_') || digits.ends_with('_') || digits.contains("__") {
        return None;
    }
    let mut value: i64 = 0;
    for c in digits.chars().filter(|&c| c != '_') {
        value = value.saturating_mul(10).saturating_add(i64::from(decimal_value(c)?));
    }
    Some(if negative { -value } else { value })
}

fn on(props: Option<El<'_, '_>>, tag: &str) -> bool {
    props
        .and_then(|props| xml::find_one(props, W, tag))
        .is_some_and(|el| !matches!(el.attribute((W, "val")).unwrap_or("1"), "0" | "false" | "none" | "off"))
}

fn run_style(props: Option<El<'_, '_>>, text: String) -> Span {
    let shift = match props.and_then(|props| xml::find_one(props, W, "vertAlign")).and_then(|v| v.attribute((W, "val"))) {
        Some("superscript") => Shift::Up,
        Some("subscript") => Shift::Down,
        _ => Shift::None,
    };
    Span {
        underline: on(props, "b") || on(props, "u"),
        wavy: on(props, "i"),
        strike: on(props, "strike"),
        shift,
        ..Span::new(text)
    }
}

fn picture_block(figure: Figure, align: Align) -> Block {
    Block { kind: Kind::Picture(figure), spans: Vec::new(), align }
}

// ---- drawings ------------------------------------------------------------------------------- //

/// The size of what is looked at, mm, and of a unit inside of its group.
#[derive(Debug, Clone, Copy, Default)]
struct Place {
    width: Option<f64>,
    height: Option<f64>,
    unit: Option<f64>,
}

impl Place {
    fn tiny(self) -> bool {
        matches!((self.width, self.height), (Some(w), Some(h)) if w.max(h) < LEAST)
    }
}

fn is_object(el: El<'_, '_>) -> bool {
    xml::is(el, OFFICE, "OLEObject") || xml::is(el, W, "objectEmbed")
}

/// Pictures, text boxes and what cannot be drawn, with their sizes.
fn leaves<'a, 'i>(parent: El<'a, 'i>, place: Place, out: &mut Vec<(El<'a, 'i>, Place)>) {
    for el in children(parent) {
        let namespace = el.tag_name().namespace().unwrap_or("");
        if xml::is(el, W, "txbxContent")
            || xml::is(el, VML, "imagedata")
            || is_object(el)
            || (!namespace.is_empty() && el.tag_name().name() == "contentPart")
        {
            out.push((el, place));
        } else if xml::is(el, PIC, "pic") {
            let frame = xml::find_one(el, PIC, "spPr").and_then(|props| xml::find_one(props, A, "xfrm"));
            out.push((el, inner(frame, place)));
        } else if xml::is(el, A, "graphicData")
            && !children(el).iter().any(|part| [PIC, WPS, WPG, WPC].contains(&part.tag_name().namespace().unwrap_or("")))
        {
            out.push((el, place)); // a chart, a diagram
        } else {
            leaves(el, place_of(el, place), out);
        }
    }
}

fn place_of(el: El<'_, '_>, place: Place) -> Place {
    if let Some(extent) = xml::find_one(el, WP, "extent") {
        let unit = Some(1.0 / 36000.0);
        return Place { width: length(extent.attribute("cx"), unit), height: length(extent.attribute("cy"), unit), unit: None };
    }
    if el.tag_name().namespace() == Some(VML) {
        let style = vml_sizes(el.attribute("style").unwrap_or(""));
        let size = |key: &str| {
            style.iter().rev().find(|(k, _)| k == key).and_then(|(_, value)| {
                let (number, unit) = value.split_at(value.len() - 2);
                let unit = match unit {
                    "pt" => 25.4 / 72.0,
                    "in" => 25.4,
                    "cm" => 10.0,
                    "mm" => 1.0,
                    "px" => 25.4 / 96.0,
                    _ => 25.4 / 6.0,
                };
                length(Some(number), Some(unit))
            })
        };
        let (width, height) = (size("width"), size("height"));
        let any = width.is_some_and(|w| w != 0.0) || height.is_some_and(|h| h != 0.0);
        return if any { Place { width, height, unit: None } } else { place };
    }
    if xml::is(el, WPC, "wpc") {
        return Place { unit: Some(1.0 / 36000.0), ..place };
    }
    if xml::is(el, WPG, "wgp") || xml::is(el, WPG, "grpSp") {
        let frame = xml::find_one(el, WPG, "grpSpPr").and_then(|props| xml::find_one(props, A, "xfrm"));
        let own = inner(frame, place);
        let inside =
            frame.and_then(|frame| xml::find_one(frame, A, "chExt")).and_then(|ext| length(ext.attribute("cx"), Some(1.0)));
        let unit = match (own.width, inside) {
            (Some(width), Some(inside)) if width != 0.0 && inside != 0.0 => Some(width / inside),
            _ => None,
        };
        return Place { unit, ..own };
    }
    place
}

/// `re.findall(r"(?:^|;)\s*(width|height)\s*:\s*([\d.]+(?:pt|in|cm|mm|px|pc))", style)`.
fn vml_sizes(style: &str) -> Vec<(String, String)> {
    let s: Vec<char> = style.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i <= s.len() {
        // a match begins at the start or at a semicolon
        let begin = if i == 0 {
            Some(0)
        } else if s.get(i - 1) == Some(&';') {
            Some(i)
        } else {
            None
        };
        if let Some(mut at) = begin {
            let skip = |at: &mut usize| {
                while s.get(*at).is_some_and(|&c| is_space(c)) {
                    *at += 1;
                }
            };
            skip(&mut at);
            let key = ["width", "height"].into_iter().find(|key| s[at..].iter().take(key.len()).copied().eq(key.chars()));
            if let Some(key) = key {
                at += key.len();
                skip(&mut at);
                if s.get(at) == Some(&':') {
                    at += 1;
                    skip(&mut at);
                    let figures = s[at..].iter().take_while(|&&c| is_decimal(c) || c == '.').count();
                    // [\d.]+ gives back figures until a unit follows
                    let found = (1..=figures).rev().find(|&n| {
                        let unit: String = s[at + n..].iter().take(2).collect();
                        ["pt", "in", "cm", "mm", "px", "pc"].contains(&unit.as_str())
                    });
                    if let Some(n) = found {
                        out.push((key.to_owned(), s[at..at + n + 2].iter().collect()));
                        i = at + n + 2;
                        continue;
                    }
                }
            }
        }
        // the next place a match may begin
        match s[i.min(s.len())..].iter().position(|&c| c == ';') {
            Some(p) => i = i + p + 1,
            None => break,
        }
    }
    out
}

/// The size of one in a group; one that stands alone is as large as its frame.
fn inner(frame: Option<El<'_, '_>>, place: Place) -> Place {
    let ext = frame.filter(|_| place.unit.is_some_and(|u| u != 0.0)).and_then(|frame| xml::find_one(frame, A, "ext"));
    match ext {
        None => place,
        Some(ext) => Place {
            width: length(ext.attribute("cx"), place.unit),
            height: length(ext.attribute("cy"), place.unit),
            unit: place.unit,
        },
    }
}

/// A length in a unit, if it is written as `\d{1,15}(\.\d*)?|\.\d+`.
fn length(value: Option<&str>, unit: Option<f64>) -> Option<f64> {
    let (value, unit) = (value?, unit.filter(|&u| u != 0.0)?);
    if value.is_empty() {
        return None;
    }
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    let digits = |text: &str| text.chars().all(is_decimal);
    let fits = if whole.is_empty() {
        fraction.is_some_and(|f| !f.is_empty() && digits(f))
    } else {
        whole.chars().count() <= 15 && digits(whole) && fraction.is_none_or(digits)
    };
    if !fits {
        return None;
    }
    let ascii: String = value.chars().map(|c| decimal_value(c).map_or(c, |d| char::from(b'0' + d as u8))).collect();
    Some(ascii.parse::<f64>().ok()? * unit)
}

/// What it shows, the best first.
fn references(leaf: El<'_, '_>) -> Vec<String> {
    if xml::is(leaf, VML, "imagedata") {
        return vec![leaf.attribute((R, "id")).unwrap_or("").to_owned()];
    }
    let Some(blip) = xml::find_one(leaf, PIC, "blipFill").and_then(|fill| xml::find_one(fill, A, "blip")) else {
        return Vec::new();
    };
    let mut out = vec![blip.attribute((R, "embed")).unwrap_or("").to_owned()];
    out.extend(xml::iter(blip, SVG, "svgBlip").map(|svg| svg.attribute((R, "embed")).unwrap_or("").to_owned()));
    out
}

// ---- the reader -------------------------------------------------------------------------------- //

struct Reader<'z> {
    styles: HashMap<String, String>,
    ordered: HashMap<String, bool>,
    pictures: Pictures<'z>,
    counters: HashMap<(String, i64), i64>,
}

impl Reader<'_> {
    fn read(&mut self, body: El<'_, '_>) -> Vec<Block> {
        let mut blocks = self.blocks(body);
        for i in 1..blocks.len() {
            if matches!(blocks[i - 1].block.kind, Kind::Picture(_)) && blocks[i].caption {
                let block = &mut blocks[i].block;
                block.align = Align::Center;
                if let Kind::Paragraph { indent, .. } = &mut block.kind {
                    *indent = false;
                }
            }
        }
        blocks.into_iter().map(|tagged| tagged.block).collect()
    }

    fn blocks(&mut self, body: El<'_, '_>) -> Vec<Tagged> {
        let mut out = Vec::new();
        for el in unwrapped(body, "") {
            if is_paragraph(el) {
                out.extend(self.paragraph(Para::of(el)));
            } else if xml::is(el, W, "tbl") {
                let mut pictures = Vec::new();
                out.push(tagged(self.table(el, &mut pictures)));
                out.extend(pictures);
            }
        }
        while out.last().is_some_and(|last| last.block.kind == Kind::Blank) {
            out.pop();
        }
        out
    }

    fn paragraph(&mut self, p: Para<'_, '_>) -> Vec<Tagged> {
        let mut flow = self.flow(p);
        let mut out = if flow.page_break { vec![tagged(Block::new(Kind::PageBreak, Vec::new()))] } else { Vec::new() };
        let spans = flow.inline(" ");
        if !says(&spans) {
            out.append(&mut flow.after);
            return if out.is_empty() { vec![tagged(Block::new(Kind::Blank, Vec::new()))] } else { out };
        }
        let props = p.props();
        let level = self.heading(props);
        let item = self.list_item(props, &spans);
        let after = std::mem::take(&mut flow.after);
        if level > 0 {
            let align = if level == 1 { Align::Center } else { flow.align };
            out.push(tagged(Block { kind: Kind::Heading { level }, spans, align }));
        } else if let Some(item) = item {
            out.push(tagged(item));
        } else {
            let caption = CAPTIONS.contains(&self.style(props).as_str());
            out.extend(paragraphs(flow).into_iter().map(|block| Tagged { block, caption }));
        }
        out.extend(after);
        out
    }

    fn style(&self, props: Option<El<'_, '_>>) -> String {
        let Some(style) = props.and_then(|props| xml::find_one(props, W, "pStyle")) else { return String::new() };
        let value = style.attribute((W, "val")).unwrap_or("");
        self.styles.get(value).cloned().unwrap_or_else(|| value.to_lowercase())
    }

    fn heading(&self, props: Option<El<'_, '_>>) -> usize {
        let name = self.style(props);
        if name == "title" {
            return 1;
        }
        // re.match(r"(?:heading|заголовок)\s*(\d)", name)
        let Some(rest) = name.strip_prefix("heading").or_else(|| name.strip_prefix("заголовок")) else { return 0 };
        let rest = rest.trim_start_matches(is_space);
        rest.chars().next().and_then(decimal_value).map_or(0, |d| d as usize)
    }

    fn list_item(&mut self, props: Option<El<'_, '_>>, spans: &[Span]) -> Option<Block> {
        let num = props.and_then(|props| xml::find_one(props, W, "numPr"))?;
        let id = xml::find_one(num, W, "numId").map_or("", |r| r.attribute((W, "val")).unwrap_or("")).to_owned();
        let level = number(Some(num), "ilvl", 0);
        let mut marker = String::new();
        if self.ordered.get(&id).copied().unwrap_or(false) {
            let count = self.counters.entry((id.clone(), level)).or_insert(0);
            *count += 1;
            let count = *count;
            self.counters.retain(|(other, deeper), _| !(*other == id && *deeper > level));
            marker = format!("{count}.");
        }
        let level = usize::try_from(level).unwrap_or(0);
        Some(Block::new(Kind::ListItem { level, marker, task: None }, spans.to_vec()))
    }

    fn flow(&mut self, p: Para<'_, '_>) -> Flow {
        let align = match p.props().and_then(|props| xml::find_one(props, W, "jc")).and_then(|jc| jc.attribute((W, "val"))) {
            Some("center") => Align::Center,
            Some("right" | "end") => Align::Right,
            _ => Align::Left,
        };
        let mut flow = Flow { align, parts: Vec::new(), after: Vec::new(), page_break: false };
        self.walk(p.children(), &mut flow);
        flow
    }

    fn walk(&mut self, elements: Vec<El<'_, '_>>, flow: &mut Flow) {
        for el in elements {
            if xml::is(el, W, "r") {
                self.run(el, flow);
            } else if xml::is(el, M, "oMath") {
                flow.parts.extend(math(el, false).into_iter().map(Part::Span));
            } else if xml::is(el, M, "oMathPara") {
                let jc = xml::find_one(el, M, "oMathParaPr").and_then(|props| xml::find_one(props, M, "jc"));
                let align = match jc.map_or("", |jc| jc.attribute((M, "val")).unwrap_or("")) {
                    "left" => Align::Left,
                    "right" => Align::Right,
                    _ => Align::Center,
                };
                let mut found = Vec::new();
                formulas(el, &mut found);
                for m in found {
                    for span in math(m, true) {
                        flow.parts.push(Part::Block(Block {
                            kind: Kind::Paragraph { indent: false, scale: 1.0 },
                            spans: vec![span],
                            align,
                        }));
                    }
                }
            } else if !is_properties(el) {
                self.walk(children(el), flow);
            }
        }
    }

    fn run(&mut self, run: El<'_, '_>, flow: &mut Flow) {
        let props = xml::find_one(run, W, "rPr");
        if on(props, "vanish") {
            return; // hidden text
        }
        let font =
            props.and_then(|props| xml::find_one(props, W, "rFonts")).map_or("", |f| f.attribute((W, "ascii")).unwrap_or(""));
        let mut text = String::new();
        for el in children(run) {
            if xml::is(el, W, "t") {
                text += &readable(&xml::text(el).unwrap_or_default(), font);
            } else if ["tab", "ptab", "br", "cr"].iter().any(|tag| xml::is(el, W, tag)) {
                flow.page_break |= xml::is(el, W, "br") && el.attribute((W, "type")) == Some("page");
                text.push(' ');
            } else if xml::is(el, W, "noBreakHyphen") {
                text.push('-');
            } else if xml::is(el, W, "sym") {
                text += &symbol(el.attribute((W, "font")).unwrap_or(""), el.attribute((W, "char")).unwrap_or(""));
            } else if ["drawing", "pict", "object"].iter().any(|tag| xml::is(el, W, tag)) {
                self.graphic(el, flow);
            } else if xml::children(el).next().is_some() && !is_properties(el) {
                if !text.is_empty() {
                    flow.parts.push(Part::Span(run_style(props, std::mem::take(&mut text))));
                }
                self.walk(children(el), flow);
            }
        }
        if !text.is_empty() {
            flow.parts.push(Part::Span(run_style(props, text)));
        }
    }

    /// A drawing, a picture of VML or an embedded object.
    fn graphic(&mut self, el: El<'_, '_>, flow: &mut Flow) {
        let mut found = Vec::new();
        leaves(el, Place::default(), &mut found);
        let objects: Vec<El<'_, '_>> = found.iter().map(|(leaf, _)| *leaf).filter(|leaf| is_object(*leaf)).collect();
        let equation = objects.iter().any(|leaf| {
            let program = leaf.attribute("ProgID").or_else(|| leaf.attribute((W, "progId"))).unwrap_or("");
            program.to_lowercase().starts_with("equation")
        });
        if equation {
            flow.after.push(tagged(picture_block(Figure::LostEquation, flow.align)));
            return;
        }
        if found.len() > objects.len() && !objects.is_empty() {
            found.retain(|(leaf, _)| !objects.contains(leaf)); // it is shown by a picture
        }
        for (leaf, place) in found {
            if xml::is(leaf, W, "txbxContent") {
                let blocks = self.blocks(leaf);
                let first = blocks.iter().position(|b| b.block.kind != Kind::Blank).unwrap_or(0);
                flow.after.extend(blocks.into_iter().skip(first));
            } else if !place.tiny() {
                let width = place.width.filter(|&w| w != 0.0 && w < MOST);
                let figure = match self.pictures.picture(&references(leaf), width) {
                    Some(picture) => Figure::Picture(picture),
                    None => Figure::LostPicture,
                };
                flow.after.push(tagged(picture_block(figure, flow.align)));
            }
        }
    }

    /// Pictures of its cells have no place in a table: they are put into the list.
    fn table(&mut self, tbl: El<'_, '_>, pictures: &mut Vec<Tagged>) -> Block {
        let mut rows: Vec<Vec<Option<Cell>>> = Vec::new();
        let mut header = 0;
        // cells that may go on in the next row, by column: where they are
        let mut above: HashMap<usize, (usize, usize)> = HashMap::new();
        for tr in unwrapped(tbl, "tr") {
            let props = xml::find_one(tr, W, "trPr");
            if props.and_then(|props| xml::find_one(props, W, "del")).is_some() {
                continue;
            }
            let before = usize::try_from(number(props, "gridBefore", 0)).unwrap_or(0);
            let mut row: Vec<Option<Cell>> = vec![Some(Cell::default()); before];
            let mut going = HashMap::new();
            for tc in unwrapped(tr, "tc") {
                let tc_props = xml::find_one(tc, W, "tcPr");
                let across = usize::try_from(number(tc_props, "gridSpan", 1).max(1)).unwrap_or(1);
                let merge = tc_props.and_then(|props| xml::find_one(props, W, "vMerge"));
                let column = row.len();
                let place = match (merge, above.get(&column)) {
                    (Some(merge), Some(&(r, c))) if merge.attribute((W, "val")) != Some("restart") => {
                        if let Some(Some(cell)) = rows.get_mut(r).and_then(|row| row.get_mut(c)) {
                            cell.down += 1;
                        }
                        row.extend(std::iter::repeat_n(None, across));
                        (r, c)
                    }
                    _ => {
                        let mut cell = self.cell(tc, pictures);
                        cell.across = across;
                        row.push(Some(cell));
                        row.extend(std::iter::repeat_n(None, across - 1));
                        (rows.len(), column)
                    }
                };
                if merge.is_some() {
                    going.insert(column, place);
                }
            }
            above = going;
            if props.and_then(|props| xml::find_one(props, W, "tblHeader")).is_some() && header == rows.len() {
                header += 1;
            }
            rows.push(row);
        }
        make_table(rows, header, &[], &[])
    }

    fn cell(&mut self, tc: El<'_, '_>, pictures: &mut Vec<Tagged>) -> Cell {
        let mut spans: Vec<Span> = Vec::new();
        let mut aligns = Vec::new();
        for el in unwrapped(tc, "") {
            let mut lines: Vec<Vec<Span>> = Vec::new();
            if is_paragraph(el) {
                let flow = self.flow(Para::of(el));
                let part = flow.inline("\n");
                if says(&part) {
                    aligns.push(flow.align);
                }
                if !part.is_empty() || flow.after.is_empty() {
                    lines.push(part);
                }
                for b in flow.after {
                    match &b.block.kind {
                        Kind::Picture(_) => pictures.push(b),
                        Kind::Table(table) => lines.push(table_lines(table)),
                        _ => lines.push(b.block.spans),
                    }
                }
            } else if xml::is(el, W, "tbl") {
                // a table in a table: its rows as lines
                if let Kind::Table(table) = self.table(el, pictures).kind {
                    lines.push(table_lines(&table));
                }
            }
            for line in lines {
                if !spans.is_empty() {
                    spans.push(Span::new("\n"));
                }
                spans.extend(line);
            }
        }
        while spans.last().is_some_and(|span| trim(&span.text).is_empty()) {
            spans.pop();
        }
        Cell { spans, align: aligns.first().copied().unwrap_or(Align::Left), ..Cell::default() }
    }
}

#[cfg(test)]
mod tests;
