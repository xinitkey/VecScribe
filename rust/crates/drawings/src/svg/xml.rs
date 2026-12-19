//! An SVG file as the tree `xml.etree.ElementTree` makes of it, and `plain_svg`: pictures in pictures and symbols
//! made groups, markers, masks and what is never seen left out.

use std::collections::HashMap;

use super::values::{Fail, space};
use crate::svg::numbers;

pub(super) const SVG: &str = "{http://www.w3.org/2000/svg}";
const HREF: &str = "{http://www.w3.org/1999/xlink}href";
/// Elements of symbols at most, drawn wherever they are used.
const MAX_USED: usize = 200_000;

/// An element: its tag (`{namespace}name`), attributes in their order, the text before its first child.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct El {
    pub(super) tag: String,
    pub(super) attrs: Vec<(String, String)>,
    pub(super) text: Option<String>,
    pub(super) children: Vec<El>,
}

impl El {
    pub(super) fn get(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// The name without the namespace of SVG.
    fn name(&self) -> &str {
        self.tag.strip_prefix(SVG).unwrap_or(&self.tag)
    }

    fn count(&self) -> usize {
        1 + self.children.iter().map(El::count).sum::<usize>()
    }
}

fn parse_error(text: &str) -> Fail {
    Fail::Other("ParseError", text.to_owned())
}

/// The text of a file: UTF-8 (with or without its mark), UTF-16 with its mark, or Latin-1 when it says so.
fn decoded(data: &[u8]) -> Result<String, Fail> {
    if let Some(rest) = data.strip_prefix(b"\xef\xbb\xbf") {
        return String::from_utf8(rest.to_vec()).map_err(|_| parse_error("not well-formed (invalid token): line 1, column 0"));
    }
    let utf16 = |bytes: &[u8], big: bool| {
        let units: Vec<u16> =
            bytes.as_chunks::<2>().0.iter().map(|&b| if big { u16::from_be_bytes(b) } else { u16::from_le_bytes(b) }).collect();
        String::from_utf16(&units).map_err(|_| parse_error("not well-formed (invalid token): line 1, column 0"))
    };
    if let Some(rest) = data.strip_prefix(b"\xff\xfe") {
        return utf16(rest, false);
    }
    if let Some(rest) = data.strip_prefix(b"\xfe\xff") {
        return utf16(rest, true);
    }
    let head = String::from_utf8_lossy(&data[..data.len().min(200)]).to_lowercase();
    let declared = head.find("encoding=").map(|i| {
        head[i + 9..]
            .trim_start_matches(['"', '\''])
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect::<String>()
    });
    match declared.as_deref() {
        None | Some("utf-8" | "utf8" | "us-ascii" | "ascii") => String::from_utf8(data.to_vec()).map_err(|e| {
            let error = e.utf8_error();
            let good = String::from_utf8_lossy(&data[..error.valid_up_to()]);
            let line = good.matches('\n').count() + 1;
            let column = good[good.rfind('\n').map_or(0, |i| i + 1)..].chars().count();
            // a letter cut off at the end of the file, or bytes that are no letter
            let what = if error.error_len().is_none() { "partial character" } else { "not well-formed (invalid token)" };
            parse_error(&format!("{what}: line {line}, column {column}"))
        }),
        Some("iso-8859-1" | "latin-1" | "latin1") => Ok(data.iter().map(|&b| char::from(b)).collect()),
        Some(other) => Err(Fail::NotPorted(format!("SVG files in {other} are not read by this version yet"))),
    }
}

/// Where expat would say a broken file breaks, as it words it; lines from 1, columns in characters from 0.
fn broken(text: &str, e: &roxmltree::Error) -> Fail {
    use roxmltree::Error as E;
    let at = |byte: usize| {
        let line = text[..byte].matches('\n').count() + 1;
        let column = text[text[..byte].rfind('\n').map_or(0, |i| i + 1)..byte].chars().count();
        (line, column)
    };
    let said = |what: &str, byte: usize| {
        let (line, column) = at(byte);
        parse_error(&format!("{what}: line {line}, column {column}"))
    };
    // the byte where roxmltree points (rows from 1, columns in characters from 1)
    let pos = e.pos();
    let line_start = text.split_inclusive('\n').take((pos.row as usize).saturating_sub(1)).map(str::len).sum::<usize>();
    let byte =
        text[line_start..].char_indices().nth((pos.col as usize).saturating_sub(1)).map_or(text.len(), |(i, _)| line_start + i);
    let lead = text.len() - text.trim_start_matches(space).len();
    let ended = matches!(e, E::NoRootNode | E::UnclosedRootNode | E::UnexpectedEndOfStream) || byte >= text.len();
    if !text[lead..].starts_with('<') && !text[lead..].is_empty() {
        return said("syntax error", lead);
    }
    if ended || text[lead..].is_empty() {
        // markup cut off, or an element left open after whole tags
        if let Some(last) = text.rfind('<').filter(|&l| !text[l..].contains('>')) {
            return said("unclosed token", last);
        }
        let after = text.rfind('>').map_or(0, |i| i + 1);
        if let Some(amp) = text[after..].rfind('&').map(|i| after + i).filter(|&i| !text[i..].contains(';')) {
            return said("unclosed token", amp);
        }
        return said("no element found", text.len());
    }
    match e {
        E::UnexpectedCloseTag(..) => said("mismatched tag", (byte + 2).min(text.len())),
        E::UnknownToken(..) => said("junk after document element", byte),
        E::UnknownEntityReference(..) => said("undefined entity", byte),
        E::DuplicatedAttribute(..) => said("duplicate attribute", byte),
        E::UnknownNamespace(..) => said("unbound prefix", text[..byte].rfind('<').unwrap_or(byte)),
        _ => said("not well-formed (invalid token)", byte),
    }
}

fn element(node: roxmltree::Node<'_, '_>) -> El {
    let qualified = |ns: Option<&str>, name: &str| ns.map_or_else(|| name.to_owned(), |ns| format!("{{{ns}}}{name}"));
    let tag = qualified(node.tag_name().namespace(), node.tag_name().name());
    let attrs = node.attributes().map(|a| (qualified(a.namespace(), a.name()), a.value().to_owned())).collect();
    let mut text: Option<String> = None;
    let mut children = Vec::new();
    for child in node.children() {
        if child.is_element() {
            children.push(element(child));
        } else if child.is_text() && children.is_empty() {
            text.get_or_insert_with(String::new).push_str(child.text().unwrap_or_default());
        }
    }
    El { tag, attrs, text, children }
}

/// `ET.fromstring`: the root element.
pub(super) fn tree(data: &[u8]) -> Result<El, Fail> {
    let text = decoded(data)?;
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..roxmltree::ParsingOptions::default() };
    let doc = roxmltree::Document::parse_with_options(&text, options).map_err(|e| broken(&text, &e))?;
    Ok(element(doc.root_element()))
}

/// The first match of `(?:^|;)\s*opacity\s*:\s*([^;]+)` in a style.
fn styled_opacity(style: &str) -> Option<String> {
    let s: Vec<char> = style.chars().collect();
    for start in 0..=s.len() {
        if start > 0 && s[start - 1] != ';' {
            continue;
        }
        let mut i = start;
        while s.get(i).is_some_and(|c| space(*c)) {
            i += 1;
        }
        if !"opacity".chars().enumerate().all(|(k, c)| s.get(i + k) == Some(&c)) {
            continue;
        }
        i += 7;
        while s.get(i).is_some_and(|c| space(*c)) {
            i += 1;
        }
        if s.get(i) != Some(&':') {
            continue;
        }
        i += 1;
        while s.get(i).is_some_and(|c| space(*c)) {
            i += 1;
        }
        let end = (i..s.len()).find(|&k| s[k] == ';').unwrap_or(s.len());
        if end > i {
            return Some(s[i..end].iter().collect());
        }
    }
    None
}

/// Whether an element is never seen: an opacity of nought.
fn unseen(el: &El) -> bool {
    let value =
        styled_opacity(el.get("style").unwrap_or_default()).unwrap_or_else(|| el.get("opacity").unwrap_or("1").to_owned());
    let value = value.trim_matches(space);
    // 0*(\.0*)?%?
    let rest = value.trim_start_matches('0');
    let rest = rest.strip_prefix('.').map_or(rest, |r| r.trim_start_matches('0'));
    let rest = rest.strip_suffix('%').unwrap_or(rest);
    rest.is_empty() && !value.is_empty()
}

/// `length` of `plain_svg`: a number with units of CSS in pixels, a part of `whole`, or `default`.
fn length(text: Option<&str>, whole: f64, default: f64) -> f64 {
    let s: Vec<char> = text.unwrap_or_default().chars().collect();
    let mut i = 0;
    let skip = |i: &mut usize| {
        while s.get(*i).is_some_and(|c| space(*c)) {
            *i += 1;
        }
    };
    skip(&mut i);
    let begin = i;
    if s.get(i).is_some_and(|c| *c == '+' || *c == '-') {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let from = *i;
        while s.get(*i).is_some_and(char::is_ascii_digit) {
            *i += 1;
        }
        *i - from
    };
    if digits(&mut i) > 0 {
        if s.get(i) == Some(&'.') {
            i += 1;
            digits(&mut i);
        }
    } else if s.get(i) == Some(&'.') {
        i += 1;
        if digits(&mut i) == 0 {
            return default;
        }
    } else {
        return default;
    }
    if s.get(i).is_some_and(|c| *c == 'e' || *c == 'E') {
        let mut j = i + 1;
        if s.get(j).is_some_and(|c| *c == '+' || *c == '-') {
            j += 1;
        }
        if digits(&mut j) > 0 {
            i = j;
        }
    }
    let number: String = s[begin..i].iter().collect();
    skip(&mut i);
    let unit_start = i;
    let unit: String = if s.get(i) == Some(&'%') {
        i += 1;
        "%".to_owned()
    } else {
        while s.get(i).is_some_and(char::is_ascii_alphabetic) {
            i += 1;
        }
        s[unit_start..i].iter().collect()
    };
    skip(&mut i);
    if i != s.len() {
        return default;
    }
    let value: f64 = number.parse().unwrap_or(f64::NAN);
    let factor = match unit.to_lowercase().as_str() {
        "%" => whole / 100.0,
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "mm" => 96.0 / 25.4,
        "cm" => 96.0 / 2.54,
        "in" => 96.0,
        "q" => 96.0 / 101.6,
        "em" => 16.0,
        "ex" => 8.0,
        _ => return default,
    };
    value * factor
}

/// The `viewBox` of an element, when it has four numbers and a size.
fn view(el: &El) -> Option<[f64; 4]> {
    let b = numbers(el.get("viewBox"));
    (b.len() == 4 && vecscribe_geometry::python::min(b[2], b[3]) > 0.0).then(|| [b[0], b[1], b[2], b[3]])
}

/// `repr` of a float, as far as a transformation read again needs it.
fn repr(v: f64) -> String {
    if v.is_nan() {
        return "nan".to_owned();
    }
    format!("{v:?}")
}

struct Plain {
    names: HashMap<String, Option<El>>,
    changed: usize,
}

impl Plain {
    /// The transformation into a picture of this size, and the size of what is in it.
    fn window(el: &El, size: (f64, f64), place: String) -> (String, (f64, f64)) {
        let Some(b) = view(el) else { return (place, size) };
        let (mut sx, mut sy) = (size.0 / b[2], size.1 / b[3]);
        let aspect = el.get("preserveAspectRatio").unwrap_or("xMidYMid").replace("defer", "");
        let mut how: Vec<&str> = aspect.split(space).filter(|w| !w.is_empty()).collect();
        if how.is_empty() {
            how = vec!["xMidYMid"];
        }
        let (mut dx, mut dy) = (0.0, 0.0);
        if how[0] != "none" {
            let k = if how.contains(&"slice") {
                if sy > sx { sy } else { sx }
            } else if sy < sx {
                sy
            } else {
                sx
            };
            (sx, sy) = (k, k);
            let part = |t: String| match t.as_str() {
                "Min" => 0.0,
                "Max" => 1.0,
                _ => 0.5,
            };
            let first: Vec<char> = how[0].chars().collect();
            let slice = |a: usize, b: usize| {
                first.get(a.min(first.len())..b.min(first.len())).map(|c| c.iter().collect::<String>()).unwrap_or_default()
            };
            dx = (size.0 - b[2] * sx) * part(slice(1, 4));
            dy = (size.1 - b[3] * sy) * part(slice(5, 8));
        }
        (
            format!(
                "{place} translate({} {}) scale({} {}) translate({} {})",
                repr(dx),
                repr(dy),
                repr(sx),
                repr(sy),
                repr(-b[0]),
                repr(-b[1])
            ),
            (b[2], b[3]),
        )
    }

    fn group(&mut self, el: &El, inner: &El, size: (f64, f64), depth: usize) -> Result<El, Fail> {
        let (x, y) = (length(el.get("x"), size.0, 0.0), length(el.get("y"), size.1, 0.0));
        let own = (
            length(el.get("width"), size.0, length(inner.get("width"), size.0, size.0)),
            length(el.get("height"), size.1, length(inner.get("height"), size.1, size.1)),
        );
        let (place, within) = Self::window(inner, own, format!("translate({} {})", repr(x), repr(y)));
        let left_out = ["x", "y", "width", "height", "viewBox", "preserveAspectRatio", "href", HREF];
        let mut attrs: Vec<(String, String)> =
            el.attrs.iter().filter(|(k, _)| !left_out.contains(&k.as_str())).cloned().collect();
        let transform = format!("{} {place}", el.get("transform").unwrap_or_default()).trim_matches(space).to_owned();
        match attrs.iter_mut().find(|(k, _)| k == "transform") {
            Some(entry) => entry.1 = transform,
            None => attrs.push(("transform".to_owned(), transform)),
        }
        let mut g = El { tag: format!("{SVG}g"), attrs, text: None, children: inner.children.clone() };
        self.walk(&mut g, within, depth + 1)?;
        Ok(g)
    }

    fn walk(&mut self, parent: &mut El, size: (f64, f64), depth: usize) -> Result<(), Fail> {
        let mut i = 0;
        while i < parent.children.len() {
            let el = &parent.children[i];
            let kind = el.name().to_owned();
            if ["symbol", "marker", "mask"].contains(&kind.as_str()) || unseen(el) {
                self.changed += 1;
                parent.children.remove(i);
                continue;
            }
            let href = el.get("href").filter(|h| !h.is_empty()).or_else(|| el.get(HREF)).unwrap_or_default();
            let target = if kind == "use" { self.names.get(href.trim_start_matches('#')).cloned().flatten() } else { None };
            let inner = if kind == "svg" { Some(el.clone()) } else { target };
            let Some(inner) = inner else {
                let mut child = std::mem::replace(
                    &mut parent.children[i],
                    El { tag: String::new(), attrs: Vec::new(), text: None, children: Vec::new() },
                );
                self.walk(&mut child, size, depth)?;
                parent.children[i] = child;
                i += 1;
                continue;
            };
            self.changed += inner.count();
            if self.changed > MAX_USED {
                return Err(Fail::Other("drawing_lines", "the drawing has too many lines".to_owned()));
            }
            let el = parent.children.remove(i);
            if depth < 8 {
                let g = self.group(&el, &inner, size, depth)?;
                parent.children.insert(i, g);
                i += 1;
            }
        }
        Ok(())
    }
}

/// `plain_svg`: the tree as `svgelements` should read it.
pub(super) fn plain(mut root: El) -> Result<El, Fail> {
    let mut names = HashMap::new();
    fn index(el: &El, names: &mut HashMap<String, Option<El>>) {
        if let Some(id) = el.get("id").filter(|id| !id.is_empty()) {
            names.insert(id.to_owned(), ["symbol", "svg"].contains(&el.name()).then(|| el.clone()));
        }
        for child in &el.children {
            index(child, names);
        }
    }
    index(&root, &mut names);
    let whole = match view(&root) {
        Some(b) => (b[2], b[3]),
        None => (length(root.get("width"), 100.0, 100.0), length(root.get("height"), 100.0, 100.0)),
    };
    let mut plain = Plain { names, changed: 0 };
    plain.walk(&mut root, whole, 0)?;
    Ok(root)
}
