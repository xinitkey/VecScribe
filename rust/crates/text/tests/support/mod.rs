//! The golden files, and blocks read back from their JSON.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use vecscribe_text::formula::{
    Arrow, Big, Fence, Formula, Frac, FracSize, Gap, Grid, Limits, Lost, Mark, MarkKind, Node, Place, Root, Row, Script, Stack,
    Sym, SymKind,
};
use vecscribe_text::model::{Align, Block, Cell, Figure, Kind, Picture, Shift, Span, Table, Task};

pub fn expected() -> PathBuf {
    let golden =
        env::var_os("VECSCRIBE_GOLDEN").unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden").into());
    Path::new(&golden).join("expected")
}

/// A case: its name, its JSON and the blocks that were read, if they are kept.
pub struct Case {
    pub name: String,
    pub json: Value,
    pub blocks: Option<Vec<Value>>,
}

pub fn cases() -> Vec<Case> {
    let folder = expected();
    let entries = |folder: &Path| -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = fs::read_dir(folder)
            .unwrap_or_else(|e| panic!("no golden files in {}: {e}", folder.display()))
            .map(|entry| entry.expect("an entry of the folder").path())
            .collect();
        found.sort();
        found
    };
    let mut cases = Vec::new();
    for group in entries(&folder).into_iter().filter(|path| path.is_dir()) {
        for path in entries(&group).into_iter().filter(|path| path.extension().is_some_and(|ending| ending == "json")) {
            let json = serde_json::from_str(&fs::read_to_string(&path).expect("a case")).expect("JSON of a case");
            let blocks = fs::read_to_string(path.with_extension("blocks.jsonl")).ok();
            let blocks =
                blocks.map(|text| text.lines().map(|line| serde_json::from_str(line).expect("JSON of a block")).collect());
            let name = path.strip_prefix(&folder).expect("a path in the folder").with_extension("").display().to_string();
            let name = name.replace('\\', "/"); // as it is called everywhere, also on Windows
            cases.push(Case { name, json, blocks });
        }
    }
    cases
}

// -- blocks from JSON ---------------------------------------------------------------------- //

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

fn count(value: &Value, usual: usize) -> usize {
    value.as_u64().map_or(usual, |count| usize::try_from(count).expect("a small number"))
}

fn is_set(value: &Value) -> bool {
    value.as_bool().unwrap_or(false)
}

fn align(value: &Value) -> Align {
    match value.as_str() {
        None | Some("left") => Align::Left,
        Some("center") => Align::Center,
        Some("right") => Align::Right,
        Some(other) => panic!("no alignment: {other}"),
    }
}

pub fn block(value: &Value) -> Block {
    let level = count(&value["level"], 0);
    let kind = match value["kind"].as_str().expect("a kind") {
        "paragraph" => Kind::Paragraph { indent: is_set(&value["indent"]), scale: value["scale"].as_f64().unwrap_or(1.0) },
        "heading" => Kind::Heading { level },
        "list_item" => {
            let task = value["checked"].as_bool().map(|done| if done { Task::Done } else { Task::Open });
            Kind::ListItem { level, marker: text(&value["marker"]), task }
        }
        "quote" => Kind::Quote { level },
        "code" => Kind::Code,
        "rule" => Kind::Rule,
        "table" => Kind::Table(table(value)),
        "picture" => Kind::Picture(figure(value)),
        "blank" => Kind::Blank,
        "page_break" => Kind::PageBreak,
        other => panic!("no kind: {other}"),
    };
    Block { kind, spans: spans(&value["spans"]), align: align(&value["align"]) }
}

fn table(value: &Value) -> Table {
    let cell = |value: &Value| {
        let (across, down) = (count(&value["across"], 1), count(&value["down"], 1));
        (!value.is_null()).then(|| Cell { spans: spans(&value["spans"]), align: align(&value["align"]), across, down })
    };
    Table {
        rows: list(&value["rows"]).iter().map(|row| list(row).iter().map(cell).collect()).collect(),
        header: count(&value["header"], 0),
        widths: list(&value["widths"]).iter().map(Value::as_f64).collect(),
        place: None,
    }
}

fn figure(value: &Value) -> Figure {
    let picture = &value["picture"];
    match value["marker"].as_str() {
        _ if !picture.is_null() => Figure::Picture(Picture {
            name: text(&picture["name"]),
            data: text(&value["fenced"]).into_bytes(),
            width: picture["width"].as_f64(),
            options: list(&picture["options"]).iter().map(|option| (text(&option[0]), text(&option[1]))).collect(),
        }),
        Some("equation") => Figure::LostEquation,
        _ => Figure::LostPicture,
    }
}

fn spans(value: &Value) -> Vec<Span> {
    let span = |value: &Value| Span {
        text: text(&value["text"]),
        underline: is_set(&value["underline"]),
        wavy: is_set(&value["wavy"]),
        strike: is_set(&value["strike"]),
        shift: match value["shift"].as_i64() {
            Some(1) => Shift::Up,
            Some(-1) => Shift::Down,
            _ => Shift::None,
        },
        math: (!value["math"].is_null()).then(|| formula(&value["math"])),
    };
    list(value).iter().map(span).collect()
}

fn formula(value: &Value) -> Formula {
    let place = if is_set(&value["display"]) { Place::Display } else { Place::Line };
    Formula { source: text(&value["source"]), tree: row(&value["tree"]), place }
}

fn row(value: &Value) -> Row {
    Row { items: list(&value["items"]).iter().map(node).collect() }
}

fn part(value: &Value) -> Box<Node> {
    Box::new(node(value))
}

fn option(value: &Value) -> Option<Box<Node>> {
    (!value.is_null()).then(|| part(value))
}

pub fn node(value: &Value) -> Node {
    match value["is"].as_str().expect("a part of a formula") {
        "Row" => Node::Row(row(value)),
        "Sym" => Node::Sym(Sym::new(text(&value["text"]), sym_kind(&value["kind"]))),
        "Frac" => {
            let size = match value["display"].as_bool() {
                None => FracSize::Auto,
                Some(true) => FracSize::Display,
                Some(false) => FracSize::Text,
            };
            let bar = value["bar"].as_bool().unwrap_or(true);
            Node::Frac(Frac { top: part(&value["top"]), bottom: part(&value["bottom"]), bar, size })
        }
        "Root" => Node::Root(Root { body: part(&value["body"]), degree: option(&value["degree"]) }),
        "Script" => {
            let (sub, sup) = (option(&value["sub"]), option(&value["sup"]));
            Node::Script(Script { base: part(&value["base"]), sub, sup })
        }
        "Big" => {
            let limits = match value["limits"].as_bool() {
                None => Limits::Auto,
                Some(true) => Limits::Above,
                Some(false) => Limits::Behind,
            };
            let (sub, sup) = (option(&value["sub"]), option(&value["sup"]));
            Node::Big(Big { sign: text(&value["sign"]), sub, sup, limits })
        }
        "Stack" => {
            let (below, above) = (option(&value["below"]), option(&value["above"]));
            Node::Stack(Stack { base: part(&value["base"]), below, above })
        }
        "Arrow" => {
            let (below, above) = (option(&value["below"]), option(&value["above"]));
            Node::Arrow(Arrow { sign: text(&value["sign"]), below, above })
        }
        "Fence" => {
            let (left, right) = (text(&value["left"]), text(&value["right"]));
            Node::Fence(Fence { left, right, body: part(&value["body"]) })
        }
        "Grid" => {
            let letter = |c| match c {
                'l' => Align::Left,
                'r' => Align::Right,
                _ => Align::Center,
            };
            let rows = list(&value["rows"]).iter().map(|row| list(row).iter().map(node).collect()).collect();
            Node::Grid(Grid { rows, align: value["align"].as_str().unwrap_or("c").chars().map(letter).collect() })
        }
        "Mark" => Node::Mark(Mark { kind: mark_kind(&value["kind"]), body: part(&value["body"]) }),
        "Gap" => Node::Gap(Gap { width: value["width"].as_f64().expect("a width") }),
        "Lost" => Node::Lost(Lost { name: text(&value["name"]) }),
        other => panic!("no part of a formula: {other}"),
    }
}

fn sym_kind(value: &Value) -> SymKind {
    match value.as_str().unwrap_or("ord") {
        "ord" => SymKind::Ord,
        "bin" => SymKind::Bin,
        "rel" => SymKind::Rel,
        "punct" => SymKind::Punct,
        "open" => SymKind::Open,
        "close" => SymKind::Close,
        "func" => SymKind::Func,
        "text" => SymKind::Text,
        other => panic!("no sign: {other}"),
    }
}

fn mark_kind(value: &Value) -> MarkKind {
    match value.as_str().expect("a kind") {
        "vec" => MarkKind::Vec,
        "bar" => MarkKind::Bar,
        "hat" => MarkKind::Hat,
        "tilde" => MarkKind::Tilde,
        "dot" => MarkKind::Dot,
        "ddot" => MarkKind::Ddot,
        "under" => MarkKind::Under,
        "overbrace" => MarkKind::Overbrace,
        "underbrace" => MarkKind::Underbrace,
        "box" => MarkKind::Boxed,
        "cancel" => MarkKind::Cancel,
        other => panic!("no mark: {other}"),
    }
}
