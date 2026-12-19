//! `SVG.parse` of `svgelements` 1.9.6 with `reify=False` and 96 pixels an inch, and `elements()` of what it makes:
//! shapes and texts in the order they are drawn, each with what it inherited.

use std::collections::HashMap;

use vecscribe_geometry::python::min;

use super::path::{P, Path, Seg, ellipse, line, p, poly, rect};
use super::values::{Colour, Fail, Length, Matrix, Solved, colour, float_end, length_str, number_of, space, with_opacity};
use super::xml::El;

const PPI: f64 = 96.0;
const XLINK: &str = "{http://www.w3.org/1999/xlink}href";

/// What an element inherited and has.
pub(super) type Values = HashMap<String, String>;

/// A shape or a text, as the drawing needs it.
#[derive(Debug, Clone)]
pub(super) enum Item {
    Shape(Box<Shape>),
    Text(Text),
}

#[derive(Debug, Clone)]
pub(super) struct Shape {
    pub(super) values: Values,
    pub(super) transform: Matrix,
    pub(super) stroke: Colour,
    pub(super) fill: Colour,
    /// `float(stroke_width)`.
    pub(super) stroke_width: f64,
    pub(super) segs: Vec<Seg>,
    /// Whether the path data of an ancestor is read into it too (`d` inherited by a shape that is not a path).
    pub(super) inherited_d: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct Text {
    pub(super) values: Values,
    pub(super) transform: Matrix,
    pub(super) text: Option<String>,
    pub(super) font_size: f64,
    pub(super) anchor: String,
    pub(super) x: f64,
    pub(super) y: f64,
}

/// A node of the tree `svgelements` builds: a container (svg, g, use) or something drawn.
enum Node {
    Container(usize),
    Leaf(Item),
    Other,
}

struct Container {
    children: Vec<Node>,
    /// svg, g, use: walked by `select`; defs, clipPath, pattern are not.
    is_group: bool,
}

/// One event of `_use_structure_parse`.
enum Event<'a> {
    Start(String, &'a El),
    End(String, &'a El),
}

/// `_use_structure_parse`: the elements, each `use` followed by what it refers to.
fn events<'a>(root: &'a El, ids: &HashMap<&'a str, &'a El>, out: &mut Vec<Event<'a>>, depth: usize) -> Result<(), Fail> {
    if depth > 900 {
        return Err(Fail::Other("RecursionError", "maximum recursion depth exceeded".to_owned()));
    }
    if out.len() > 2_000_000 {
        return Err(Fail::Other("drawing_lines", "the drawing has too many lines".to_owned()));
    }
    let tag =
        root.tag.strip_prefix("{http://www.w3.org/2000/svg").map_or_else(|| root.tag.clone(), |t| t.chars().skip(1).collect());
    out.push(Event::Start(tag.clone(), root));
    for child in &root.children {
        events(child, ids, out, depth + 1)?;
    }
    if tag == "use" {
        let url = root.get("href").or_else(|| root.get(XLINK));
        if let Some(url) = url {
            let id: String = url.chars().skip(1).collect();
            if let Some(target) = ids.get(id.as_str()) {
                events(target, ids, out, depth + 1)?;
            }
        }
    }
    out.push(Event::End(tag, root));
    Ok(())
}

fn index<'a>(el: &'a El, ids: &mut HashMap<&'a str, &'a El>) {
    if let Some(id) = el.get("id") {
        ids.insert(id, el);
    }
    for child in &el.children {
        index(child, ids);
    }
}

/// The rules of `<style>` elements: `REGEX_CSS_STYLE.findall` after the comments are gone.
fn add_rules(text: &str, styles: &mut HashMap<String, String>) {
    let mut plain = String::new();
    let mut rest = text;
    while !rest.is_empty() {
        let block = rest.find("/*");
        let line = rest.find("//");
        match (block, line) {
            (Some(b), l) if l.is_none_or(|l| b <= l) => {
                plain.push_str(&rest[..b]);
                match rest[b + 2..].find("*/") {
                    Some(e) => rest = &rest[b + 2 + e + 2..],
                    None => {
                        // an open comment is not one: the rest is kept from "/*" on, but "//" may still cut lines
                        plain.push_str("/*");
                        rest = &rest[b + 2..];
                    }
                }
            }
            (_, Some(l)) => {
                plain.push_str(&rest[..l]);
                rest = rest[l..].find('\n').map_or("", |e| &rest[l + e..]);
            }
            _ => {
                plain.push_str(rest);
                rest = "";
            }
        }
    }
    let s: Vec<char> = plain.trim_matches(space).chars().collect();
    let mut at = 0;
    while at < s.len() {
        if s[at] == '{' {
            at += 1;
            continue;
        }
        let Some(open) = (at..s.len()).find(|&k| s[k] == '{') else { break };
        let Some(close) = (open + 1..s.len()).find(|&k| s[k] == '}') else { break };
        if close == open + 1 {
            at = open + 1;
            continue;
        }
        let key: String = s[at..open].iter().collect();
        let value: String = s[open + 1..close].iter().collect();
        let value = value.trim_matches(space).to_owned();
        for selector in key.trim_matches(space).split(',') {
            let sel = selector.trim_matches(space).to_owned();
            match styles.get_mut(&sel) {
                None => {
                    styles.insert(sel, value.clone());
                }
                Some(old) => {
                    if !old.ends_with(';') {
                        old.push(';');
                    }
                    old.push_str(&value);
                }
            }
        }
        at = close + 1;
    }
}

/// `Length(values.get(key, default)).value()` solved as `render` solves it.
fn solved(values: &Values, key: &str, default: Option<&str>, relative: f64) -> Result<Option<f64>, Fail> {
    match values.get(key).map(String::as_str).or(default) {
        None => Ok(None),
        Some(text) => number_of(text, Some(PPI), Some(relative)).map(Some),
    }
}

/// `Color(values[key])` with its opacity, as `GraphicObject.property_by_values` makes it.
fn paint(values: &Values, key: &str) -> Result<Colour, Fail> {
    let Some(text) = values.get(key) else { return Ok(None) };
    let Some(c) = colour(text)? else { return Ok(None) };
    let opacity = values.get(&format!("{key}-opacity")).or_else(|| values.get(&format!("{key}_opacity")));
    match opacity.and_then(|o| vecscribe_geometry::python::python_float(o)) {
        Some(o) if o.is_nan() => Ok(Some(c)),
        Some(o) if o.is_infinite() => Err(Fail::Other("OverflowError", "cannot convert float infinity to integer".to_owned())),
        Some(o) => Ok(Some(with_opacity(c, o))),
        None => Ok(Some(c)),
    }
}

/// `float(stroke_width)` after `render`: solved with the diagonal of the picture, or the bare amount.
fn stroke_width(values: &Values, diagonal: f64) -> f64 {
    let text = values.get("stroke-width").or_else(|| values.get("stroke_width")).map_or("1.0", String::as_str);
    match Length::parse(text).value(None, None) {
        Solved::Number(n) => n,
        Solved::Open(l) => match l.value(Some(PPI), Some(diagonal)) {
            Solved::Number(n) => n,
            Solved::Open(l) => l.float(),
        },
    }
}

/// `REGEX_COORD_PAIR.findall`: pairs of numbers apart by a comma, spaces, or before a minus.
fn coordinate_pairs(text: &str) -> Vec<P> {
    let s: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    'scan: while i < s.len() {
        for first in float_ends(&s, i) {
            for sep in separators(&s, first) {
                if let Some(end) = float_end(&s, sep) {
                    let x: String = s[i..first].iter().collect();
                    let y: String = s[sep..end].iter().collect();
                    out.push(p(x.parse().unwrap_or(f64::NAN), y.parse().unwrap_or(f64::NAN)));
                    i = end;
                    continue 'scan;
                }
            }
        }
        i += 1;
    }
    out
}

/// Every end `[-+]?[0-9]*\.?[0-9]+(?:[eE][-+]?[0-9]+)?` can have at `i`, in the order the regular expression tries
/// them.
fn float_ends(s: &[char], i: usize) -> Vec<usize> {
    let digit = |k: usize| s.get(k).is_some_and(char::is_ascii_digit);
    let mut j = i;
    if s.get(j).is_some_and(|c| *c == '+' || *c == '-') {
        j += 1;
    }
    let mut run = 0;
    while digit(j + run) {
        run += 1;
    }
    let mut out = Vec::new();
    let exponents = |end: usize, out: &mut Vec<usize>| {
        if s.get(end).is_some_and(|c| *c == 'e' || *c == 'E') {
            let mut e = end + 1;
            if s.get(e).is_some_and(|c| *c == '+' || *c == '-') {
                e += 1;
            }
            let mut n = 0;
            while digit(e + n) {
                n += 1;
            }
            for k in (1..=n).rev() {
                out.push(e + k);
            }
        }
        out.push(end);
    };
    for lead in (0..=run).rev() {
        let at = j + lead;
        if s.get(at) == Some(&'.') {
            let mut n = 0;
            while digit(at + 1 + n) {
                n += 1;
            }
            for k in (1..=n).rev() {
                exponents(at + 1 + k, &mut out);
            }
        }
        let mut n = 0;
        while digit(at + n) {
            n += 1;
        }
        for k in (1..=n).rev() {
            exponents(at + k, &mut out);
        }
    }
    out
}

/// Where `(?:\s*,\s*|\s+|(?=-))` can end after `j`.
fn separators(s: &[char], j: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut k = j;
    while s.get(k).is_some_and(|c| space(*c)) {
        k += 1;
    }
    if s.get(k) == Some(&',') {
        let mut e = k + 1;
        while s.get(e).is_some_and(|c| space(*c)) {
            e += 1;
        }
        out.push(e);
    }
    if k > j {
        out.push(k);
    }
    if s.get(j) == Some(&'-') {
        out.push(j);
    }
    out
}

/// `SVG.parse(...).elements()`: the shapes and texts, in order.
pub(super) fn items(root: &El) -> Result<Vec<Item>, Fail> {
    let mut ids = HashMap::new();
    index(root, &mut ids);
    let mut evs = Vec::new();
    events(root, &ids, &mut evs, 0)?;

    let mut containers: Vec<Container> = Vec::new();
    let mut context: Option<usize> = None;
    let mut root_kind: Option<&'static str> = None;
    let mut root_container: Option<usize> = None;
    let mut styles: HashMap<String, String> = HashMap::new();
    let mut values: Values = [("color", "black"), ("fill", "black"), ("stroke", "none")]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect();
    let mut stack: Vec<(Option<usize>, Values)> = Vec::new();
    let (mut width, mut height): (Option<f64>, Option<f64>) = (None, None);
    let none = |v: &Values| v.get("display").is_some_and(|d| d.to_lowercase() == "none");

    let add = |containers: &mut Vec<Container>, context: Option<usize>, node: Node| {
        if let Some(c) = context {
            containers[c].children.push(node);
        }
    };
    for event in &evs {
        match event {
            Event::Start(tag, el) => {
                stack.push((context, values.clone()));
                if none(&values) {
                    continue;
                }
                let mut own = values.clone();
                for key in ["preserveAspectRatio", "viewBox", "id", "class", "clip-path"] {
                    own.remove(key);
                }
                let mut attributes: Vec<(String, String)> = el.attrs.clone();
                attributes.push(("tag".to_owned(), tag.clone()));
                let get = |a: &Vec<(String, String)>, k: &str| a.iter().rev().find(|(key, _)| key == k).map(|(_, v)| v.clone());
                let mut style = String::new();
                if let Some(s) = styles.get("*") {
                    style.push_str(s);
                }
                if let Some(s) = styles.get(tag.as_str()) {
                    style.push_str(s);
                }
                let joined = |style: &mut String, s: &str| {
                    if !style.is_empty() {
                        style.push(';');
                    }
                    style.push_str(s);
                };
                if let Some(id) = get(&attributes, "id")
                    && let Some(s) = styles.get(&format!("#{id}"))
                {
                    joined(&mut style, s);
                }
                if let Some(classes) = get(&attributes, "class") {
                    for class in classes.split(' ') {
                        if let Some(s) = styles.get(&format!(".{class}")) {
                            joined(&mut style, s);
                        }
                        if let Some(s) = styles.get(&format!("{tag}.{class}")) {
                            joined(&mut style, s);
                        }
                    }
                }
                if let Some(s) = get(&attributes, "style") {
                    joined(&mut style, &s);
                }
                let set = |a: &mut Vec<(String, String)>, k: String, v: String| match a.iter_mut().find(|(key, _)| *key == k) {
                    Some(entry) => entry.1 = v,
                    None => a.push((k, v)),
                };
                for equate in style.split(';') {
                    let parts: Vec<&str> = equate.split(':').collect();
                    if parts.len() == 2 {
                        set(&mut attributes, parts[0].trim_matches(space).to_owned(), parts[1].trim_matches(space).to_owned());
                    }
                }
                for key in ["fill", "stroke"] {
                    if get(&attributes, key).as_deref() == Some("currentColor") {
                        let c = get(&attributes, "color").or_else(|| values.get("color").cloned()).unwrap_or_default();
                        set(&mut attributes, key.to_owned(), c);
                    }
                }
                if let Some(t) = get(&attributes, "transform")
                    && let Some(parent) = values.get("transform")
                {
                    set(&mut attributes, "transform".to_owned(), format!("{parent} {t}"));
                }
                for (k, v) in &attributes {
                    own.insert(k.clone(), v.clone());
                }
                values = own;
                if none(&values) {
                    continue;
                }
                let (w, h) = (width.unwrap_or(f64::NAN), height.unwrap_or(f64::NAN));
                match tag.as_str() {
                    "svg" => {
                        let open = |key: &str, default: &str| Length::parse(values.get(key).map_or(default, String::as_str));
                        let viewbox = values.get("viewBox").map(|v| super::values::floats(v));
                        let aspect = values.get("preserveAspectRatio").cloned();
                        let transform = Matrix::parse(values.get("transform").map_or("", String::as_str))?;
                        let _ = transform;
                        let vb = match &viewbox {
                            Some(v) if v.len() >= 4 => Some([
                                v[0].parse().unwrap_or(f64::NAN),
                                v[1].parse().unwrap_or(f64::NAN),
                                v[2].parse().unwrap_or(f64::NAN),
                                v[3].parse().unwrap_or(f64::NAN),
                            ]),
                            Some(_) => return Err(Fail::NotPorted("an incomplete viewBox".to_owned())),
                            None => None,
                        };
                        let (rw, rh) =
                            (width.unwrap_or(vb.map_or(1000.0, |b| b[2])), height.unwrap_or(vb.map_or(1000.0, |b| b[3])));
                        let solve = |l: Length, rel: f64| match l.value(Some(PPI), Some(rel)) {
                            Solved::Number(n) => Ok(n),
                            Solved::Open(l) => {
                                Err(Fail::NotPorted(format!("SVG sizes in {} are not drawn by this version yet", l.units)))
                            }
                        };
                        let sw = solve(open("width", "100%"), rw)?;
                        let sh = solve(open("height", "100%"), rh)?;
                        let sx = solve(open("x", "0"), rw)?;
                        let sy = solve(open("y", "0"), rh)?;
                        (height, width) = (Some(sw), Some(sh));
                        let c = containers.len();
                        containers.push(Container { children: Vec::new(), is_group: true });
                        add(&mut containers, context, Node::Container(c));
                        if let Some(b) = vb {
                            if sh == 0.0 || sw == 0.0 || b[2] == 0.0 || b[3] == 0.0 {
                                return finish(&containers, root_kind.or(Some("SVG")), root_container.or(Some(c)));
                            }
                            let vt = viewport(sx, sy, sw, sh, b, aspect.as_deref())?;
                            match values.get_mut("transform") {
                                Some(t) => {
                                    t.push(' ');
                                    t.push_str(&vt);
                                }
                                None => {
                                    values.insert("transform".to_owned(), vt);
                                }
                            }
                            (width, height) = (Some(b[2]), Some(b[3]));
                        }
                        if context.is_none()
                            && let Some(last) = stack.last_mut()
                        {
                            last.1 = values.clone();
                        }
                        context = Some(c);
                        root_kind.get_or_insert("SVG");
                        root_container.get_or_insert(c);
                    }
                    "g" | "defs" | "clipPath" | "pattern" => {
                        if tag == "g" || tag == "defs" {
                            Matrix::parse(values.get("transform").map_or("", String::as_str))?;
                        }
                        let c = containers.len();
                        containers.push(Container { children: Vec::new(), is_group: tag == "g" });
                        if tag == "g" {
                            add(&mut containers, context, Node::Container(c));
                        }
                        context = Some(c);
                        root_kind.get_or_insert(match tag.as_str() {
                            "g" | "defs" => "Group",
                            "clipPath" => "ClipPath",
                            _ => "Pattern",
                        });
                    }
                    "use" => {
                        let x = number_of(values.get("x").map_or("0", String::as_str), None, None)?;
                        let y = number_of(values.get("y").map_or("0", String::as_str), None, None)?;
                        if x != 0.0 || y != 0.0 {
                            let moved = format!("translate({}, {})", python_str(x), python_str(y));
                            let t = match values.get("transform") {
                                Some(t) => format!("{t} {moved}"),
                                None => moved,
                            };
                            values.insert("transform".to_owned(), t);
                        }
                        Matrix::parse(values.get("transform").map_or("", String::as_str))?;
                        for key in ["x", "y", "width", "height"] {
                            values.remove(key);
                        }
                        let c = containers.len();
                        containers.push(Container { children: Vec::new(), is_group: true });
                        add(&mut containers, context, Node::Container(c));
                        context = Some(c);
                        root_kind.get_or_insert("Use");
                    }
                    "path" | "circle" | "ellipse" | "line" | "polyline" | "polygon" | "rect" => match shape(tag, &values, w, h) {
                        Ok(Some((s, error))) => {
                            add(&mut containers, context, Node::Leaf(Item::Shape(Box::new(s))));
                            if !error {
                                root_kind.get_or_insert("Shape");
                            }
                        }
                        Ok(None) | Err(Fail::Value(_)) => {}
                        Err(e) => return Err(e),
                    },
                    "image" => {
                        add(&mut containers, context, Node::Other);
                        root_kind.get_or_insert("Image");
                    }
                    "style" | "text" | "desc" | "title" | "tspan" => {}
                    _ => {
                        add(&mut containers, context, Node::Other);
                        root_kind.get_or_insert("SVGElement");
                    }
                }
            }
            Event::End(tag, el) => {
                if none(&values) {
                    (context, values) = stack.pop().unwrap_or_default();
                    continue;
                }
                match tag.as_str() {
                    "text" | "tspan" => {
                        let t = text(&values, el.text.clone(), width.unwrap_or(f64::NAN), height.unwrap_or(f64::NAN))?;
                        add(&mut containers, context, Node::Leaf(Item::Text(t)));
                        root_kind.get_or_insert("Text");
                    }
                    "desc" | "title" => {
                        add(&mut containers, context, Node::Other);
                        root_kind.get_or_insert(if tag == "desc" { "Desc" } else { "Title" });
                    }
                    "style" => add_rules(el.text.as_deref().unwrap_or_default(), &mut styles),
                    _ => {}
                }
                (context, values) = stack.pop().unwrap_or_default();
            }
        }
    }
    finish(&containers, root_kind, root_container)
}

/// `str(float)` of Python, as far as a transformation read again needs it.
fn python_str(v: f64) -> String {
    format!("{v:?}")
}

/// `root.elements()`: the root, then everything `select` reaches.
fn finish(containers: &[Container], kind: Option<&'static str>, root: Option<usize>) -> Result<Vec<Item>, Fail> {
    match (kind, root) {
        (Some("SVG"), Some(r)) => {
            let mut out = Vec::new();
            select(containers, r, &mut out);
            Ok(out)
        }
        (Some(kind), _) => Err(Fail::Other("AttributeError", format!("'{kind}' object has no attribute 'elements'"))),
        (None, _) => Err(Fail::Other("AttributeError", "'NoneType' object has no attribute 'elements'".to_owned())),
    }
}

fn select(containers: &[Container], at: usize, out: &mut Vec<Item>) {
    for node in &containers[at].children {
        match node {
            Node::Leaf(item) => out.push(item.clone()),
            Node::Container(c) if containers[*c].is_group => select(containers, *c, out),
            _ => {}
        }
    }
}

/// `Viewbox.viewbox_transform`, written as `svgelements` writes it (twelve decimals at most).
fn viewport(x: f64, y: f64, w: f64, h: f64, b: [f64; 4], aspect: Option<&str>) -> Result<String, Fail> {
    let (align, meet) = match aspect {
        Some(a) => {
            let parts: Vec<&str> = a.split(' ').collect();
            (parts[0].to_owned(), parts.get(1).map_or_else(|| "meet".to_owned(), |m| (*m).to_owned()))
        }
        None => ("xMidyMid".to_owned(), "meet".to_owned()),
    };
    let (mut scale_x, mut scale_y) = (w / b[2], h / b[3]);
    if align != "none" && meet == "meet" {
        let k = min(scale_x, scale_y);
        (scale_x, scale_y) = (k, k);
    } else if align != "none" && meet == "slice" {
        let k = if scale_y > scale_x { scale_y } else { scale_x };
        (scale_x, scale_y) = (k, k);
    }
    let mut tx = x - (b[0] * scale_x);
    let mut ty = y - (b[1] * scale_y);
    let align = align.to_lowercase();
    if align.contains("xmid") {
        tx += (w - b[2] * scale_x) / 2.0;
    }
    if align.contains("xmax") {
        tx += w - b[2] * scale_x;
    }
    if align.contains("ymid") {
        ty += (h - b[3] * scale_y) / 2.0;
    }
    if align.contains("ymax") {
        ty += h - b[3] * scale_y;
    }
    Ok(if tx == 0.0 && ty == 0.0 {
        if scale_x == 1.0 && scale_y == 1.0 {
            String::new()
        } else {
            format!("scale({}, {})", length_str(scale_x), length_str(scale_y))
        }
    } else if scale_x == 1.0 && scale_y == 1.0 {
        format!("translate({}, {})", length_str(tx), length_str(ty))
    } else {
        format!("translate({}, {}) scale({}, {})", length_str(tx), length_str(ty), length_str(scale_x), length_str(scale_y))
    })
}

/// A shape of `svgelements`, made a path; none when it is degenerate. The flag tells whether its path data broke off.
fn shape(tag: &str, values: &Values, w: f64, h: f64) -> Result<Option<(Shape, bool)>, Fail> {
    let transform = Matrix::parse(values.get("transform").map_or("", String::as_str))?;
    let stroke = paint(values, "stroke")?;
    let fill = paint(values, "fill")?;
    let width = stroke_width(values, (w * w + h * h).sqrt());
    let mut broke = false;
    let mut inherited_d = values.get("d").cloned();
    let segs = match tag {
        "path" => {
            inherited_d = None;
            let Some(d) = values.get("d") else {
                return Err(Fail::Other("TypeError", "object of type 'NoneType' has no len()".to_owned()));
            };
            let mut path = Path::default();
            if let Err(e) = path.parse(d) {
                match e {
                    Fail::Value(_) => broke = true,
                    other => return Err(other),
                }
            }
            path.segs
        }
        "rect" => {
            // `_validate_rect` runs before `render`: corners against the width and height as they are written
            let raw = |k: &str, default: &str| Length::parse(values.get(k).map_or(default, String::as_str)).value(None, None);
            let (raw_w, raw_h) = (raw("width", "1"), raw("height", "1"));
            let corner = |k: &str, against: &Solved| -> Result<f64, Fail> {
                match (Length::parse(&values[k]).value(None, None), against) {
                    (Solved::Number(r), _) => Ok(r),
                    (Solved::Open(l), Solved::Number(w)) if l.units == "%" => Ok(l.amount / 100.0 * w),
                    _ => Err(Fail::NotPorted(
                        "rounded SVG rectangles sized in such units are not drawn by this version yet".to_owned(),
                    )),
                }
            };
            let (mut rx, mut ry) = match (values.contains_key("rx"), values.contains_key("ry")) {
                (false, false) => (0.0, 0.0),
                (true, false) => {
                    let r = corner("rx", &raw_w)?;
                    (r, r)
                }
                (false, true) => {
                    let r = corner("ry", &raw_h)?;
                    (r, r)
                }
                (true, true) => (corner("rx", &raw_w)?, corner("ry", &raw_h)?),
            };
            if rx == 0.0 || ry == 0.0 {
                (rx, ry) = (0.0, 0.0);
            } else if let Solved::Number(w) = raw_w {
                // a width in units that need the page cannot be halved: Python gives up there, quietly
                rx = min(rx, w / 2.0);
                if let Solved::Number(h) = raw_h {
                    ry = min(ry, h / 2.0);
                }
            }
            let n = |k: &str, default: Option<&str>, rel: f64| solved(values, k, default, rel);
            let (x, y) = (n("x", Some("0"), w)?.unwrap_or(0.0), n("y", Some("0"), h)?.unwrap_or(0.0));
            let (rw, rh) = (n("width", Some("1"), w)?.unwrap_or(0.0), n("height", Some("1"), h)?.unwrap_or(0.0));
            if rw == 0.0 || rh == 0.0 {
                return Ok(None);
            }
            rect(x, y, rw, rh, rx, ry)
        }
        "circle" | "ellipse" => {
            let n = |k: &str, rel: f64| solved(values, k, None, rel);
            let (cx, cy) = (n("cx", w)?.unwrap_or(0.0), n("cy", h)?.unwrap_or(0.0));
            let (rx, ry) = if values.contains_key("r") {
                (n("r", w)?.unwrap_or(0.0), n("r", h)?.unwrap_or(0.0))
            } else {
                (n("rx", w)?.unwrap_or(1.0), n("ry", h)?.unwrap_or(1.0))
            };
            // degenerate when a radius comes out nought once transformed
            let gone = |x: f64, y: f64| {
                let (ox, oy) = transform.apply(0.0, 0.0);
                let (px, py) = transform.apply(x, y);
                vecscribe_geometry::python::hypot(ox - px, oy - py) == 0.0
            };
            if gone(rx, 0.0) || gone(0.0, ry) {
                return Ok(None);
            }
            ellipse(cx, cy, rx, ry)
        }
        "line" => {
            let n = |k: &str, rel: f64| solved(values, k, Some("0"), rel);
            line(
                p(n("x1", w)?.unwrap_or(0.0), n("y1", h)?.unwrap_or(0.0)),
                p(n("x2", w)?.unwrap_or(0.0), n("y2", h)?.unwrap_or(0.0)),
            )
        }
        _ => {
            let points = coordinate_pairs(values.get("points").map_or("", String::as_str));
            if points.is_empty() {
                return Ok(None);
            }
            poly(&points, tag == "polygon")
        }
    };
    Ok(Some((Shape { values: values.clone(), transform, stroke, fill, stroke_width: width, segs, inherited_d }, broke)))
}

/// A `Text` of `svgelements` at the end of its element.
fn text(values: &Values, content: Option<String>, w: f64, h: f64) -> Result<Text, Fail> {
    let transform = Matrix::parse(values.get("transform").map_or("", String::as_str))?;
    paint(values, "stroke")?;
    paint(values, "fill")?;
    if values.contains_key("font") {
        return Err(Fail::NotPorted("the SVG property font is not read by this version yet".to_owned()));
    }
    let size_text = values.get("font-size").or_else(|| values.get("font_size")).map_or("16.0", String::as_str);
    let font_size = match Length::parse(size_text).value(None, None) {
        Solved::Number(n) => n,
        Solved::Open(l) => l.float(),
    };
    let anchor = values.get("text-anchor").or_else(|| values.get("text_anchor")).cloned().unwrap_or_else(|| "start".to_owned());
    let at = |k: &str, rel: f64| -> Result<f64, Fail> {
        match values.get(k) {
            None => Ok(0.0),
            Some(t) => number_of(t, Some(PPI), Some(rel)),
        }
    };
    Ok(Text { values: values.clone(), transform, text: content, font_size, anchor, x: at("x", w)?, y: at("y", h)? })
}
