//! Blocks and formulas in the shape the golden files keep them: what has its usual value is left out.

use std::fmt::Write;

use serde_json::{Map, Value, json};

use crate::formula::{Arrow, Big, Fence, Formula, Frac, FracSize, Grid, Limits, Mark, MarkKind, Node, Place, Row, Sym, SymKind};
use crate::model::{Align, Block, Cell, Figure, Kind, Picture, Shift, Span, Table, Task};
use crate::picture::is_fenced;

/// A block as one line of a `blocks.jsonl`.
pub fn block(block: &Block) -> Value {
    let mut out = object("Block");
    out.set("kind", kind_name(&block.kind));
    out.set("spans", block.spans.iter().map(span).collect::<Vec<_>>());
    out.set_unless("align", block.align.as_str(), "left");
    let mut table = &Table::default();
    match &block.kind {
        Kind::Paragraph { indent, scale } => {
            out.set_unless("indent", *indent, false);
            out.set_unless("scale", *scale, 1.0);
        }
        Kind::Heading { level } | Kind::Quote { level } => out.set_unless("level", *level, 0),
        Kind::ListItem { level, marker, task } => {
            out.set_unless("level", *level, 0);
            out.set_unless("marker", marker.as_str(), "");
            if let Some(task) = task {
                out.set("checked", *task == Task::Done);
            }
        }
        Kind::Table(found) => table = found,
        Kind::Picture(Figure::Picture(found)) => {
            out.set("picture", picture(found));
            if is_fenced(&found.name) && !found.data.is_empty() {
                out.set("fenced", String::from_utf8_lossy(&found.data));
            }
        }
        Kind::Picture(Figure::LostPicture) => out.set("marker", "picture"),
        Kind::Picture(Figure::LostEquation) => out.set("marker", "equation"),
        Kind::Code | Kind::Rule | Kind::Blank | Kind::PageBreak => {}
    }
    let row = |row: &Vec<Option<Cell>>| row.iter().map(|cell| cell.as_ref().map(cell_value)).collect::<Vec<_>>();
    out.set("rows", table.rows.iter().map(row).collect::<Vec<_>>());
    out.set("widths", table.widths.iter().map(|width| width.map(rounded)).collect::<Vec<_>>());
    out.set_unless("header", table.header, 0);
    Value::Object(out)
}

/// A run of text.
pub fn span(span: &Span) -> Value {
    let mut out = object("Span");
    out.set("text", span.text.as_str());
    out.set_unless("underline", span.underline, false);
    out.set_unless("wavy", span.wavy, false);
    out.set_unless("strike", span.strike, false);
    match span.shift {
        Shift::None => {}
        Shift::Up => out.set("shift", 1),
        Shift::Down => out.set("shift", -1),
    }
    if let Some(math) = &span.math {
        out.set("math", formula(math));
    }
    Value::Object(out)
}

/// A formula.
pub fn formula(formula: &Formula) -> Value {
    let mut out = object("Formula");
    out.set("source", formula.source.as_str());
    out.set("tree", row(&formula.tree));
    out.set_unless("display", formula.place == Place::Display, false);
    Value::Object(out)
}

/// A row of a formula.
pub fn row(row: &Row) -> Value {
    let mut out = object("Row");
    if !row.items.is_empty() {
        // a loop and not an iterator: fewer calls between a part and the next one
        let mut items = Vec::with_capacity(row.items.len());
        for item in &row.items {
            items.push(node(item));
        }
        out.set("items", items);
    }
    Value::Object(out)
}

/// A part of a formula.
pub fn node(part: &Node) -> Value {
    // only small functions are called again and again: a tree may be deep
    match part {
        Node::Row(found) => row(found),
        Node::Sym(sym) => sym_value(sym),
        Node::Frac(frac) => frac_value(frac),
        Node::Root(root) => parts("Root", [("body", Some(&*root.body)), ("degree", root.degree.as_deref())]),
        Node::Script(script) => {
            parts("Script", [("base", Some(&*script.base)), ("sub", script.sub.as_deref()), ("sup", script.sup.as_deref())])
        }
        Node::Big(big) => big_value(big),
        Node::Stack(stack) => {
            parts("Stack", [("base", Some(&*stack.base)), ("below", stack.below.as_deref()), ("above", stack.above.as_deref())])
        }
        Node::Arrow(arrow) => arrow_value(arrow),
        Node::Fence(fence) => fence_value(fence),
        Node::Grid(found) => grid(found),
        Node::Mark(mark) => mark_value(mark),
        Node::Gap(gap) => leaf("Gap", "width", rounded(gap.width)),
        Node::Lost(lost) => leaf("Lost", "name", Value::from(lost.name.as_str())),
    }
}

fn leaf(is: &str, name: &str, value: Value) -> Value {
    let mut out = object(is);
    out.set(name, value);
    Value::Object(out)
}

fn sym_value(sym: &Sym) -> Value {
    let mut out = object("Sym");
    out.set("text", sym.text.as_str());
    out.set_unless("kind", sym_kind(sym.kind), "ord");
    Value::Object(out)
}

fn mark_value(mark: &Mark) -> Value {
    let mut out = object("Mark");
    out.set("kind", mark_kind(mark.kind));
    out.set("body", node(&mark.body));
    Value::Object(out)
}

/// An object of parts that may be missing.
fn parts<const N: usize>(is: &str, parts: [(&str, Option<&Node>); N]) -> Value {
    let mut out = object(is);
    for (name, part) in parts {
        out.set_node(name, part);
    }
    Value::Object(out)
}

fn frac_value(frac: &Frac) -> Value {
    let mut out = object("Frac");
    out.set("top", node(&frac.top));
    out.set("bottom", node(&frac.bottom));
    out.set_unless("bar", frac.bar, true);
    match frac.size {
        FracSize::Auto => {}
        FracSize::Display => out.set("display", true),
        FracSize::Text => out.set("display", false),
    }
    Value::Object(out)
}

fn big_value(big: &Big) -> Value {
    let mut out = object("Big");
    out.set("sign", big.sign.as_str());
    out.set_node("sub", big.sub.as_deref());
    out.set_node("sup", big.sup.as_deref());
    match big.limits {
        Limits::Auto => {}
        Limits::Above => out.set("limits", true),
        Limits::Behind => out.set("limits", false),
    }
    Value::Object(out)
}

fn arrow_value(arrow: &Arrow) -> Value {
    let mut out = object("Arrow");
    out.set("sign", arrow.sign.as_str());
    out.set_node("below", arrow.below.as_deref());
    out.set_node("above", arrow.above.as_deref());
    Value::Object(out)
}

fn fence_value(fence: &Fence) -> Value {
    let mut out = object("Fence");
    out.set("left", fence.left.as_str());
    out.set("right", fence.right.as_str());
    out.set("body", node(&fence.body));
    Value::Object(out)
}

fn grid(grid: &Grid) -> Value {
    let columns = grid.columns();
    let whole_row = |cells: &Vec<Node>| {
        let mut out: Vec<Value> = cells.iter().map(node).collect();
        out.resize_with(columns, || row(&Row::default()));
        out
    };
    let mut out = object("Grid");
    out.set("rows", grid.rows.iter().map(whole_row).collect::<Vec<_>>());
    let align: String = grid.align.iter().map(|align| &align.as_str()[..1]).collect();
    out.set_unless("align", align.as_str(), "c");
    Value::Object(out)
}

fn cell_value(cell: &Cell) -> Value {
    let mut out = object("Cell");
    out.set("spans", cell.spans.iter().map(span).collect::<Vec<_>>());
    out.set_unless("align", cell.align.as_str(), Align::Left.as_str());
    out.set_unless("across", cell.across, 1);
    out.set_unless("down", cell.down, 1);
    Value::Object(out)
}

fn picture(picture: &Picture) -> Value {
    let mut out = object("Picture");
    out.set("name", picture.name.as_str());
    if !picture.data.is_empty() {
        out.set("data", json!({"sha256": sha256(&picture.data), "size": picture.data.len()}));
    }
    if let Some(width) = picture.width {
        out.set("width", rounded(width));
    }
    if !picture.options.is_empty() {
        out.set("options", picture.options.iter().map(|(key, value)| json!([key, value])).collect::<Vec<_>>());
    }
    Value::Object(out)
}

/// Fills an object, leaving out what is usual.
trait Filled {
    fn set(&mut self, name: &str, value: impl Into<Value>);
    fn set_unless<V: Into<Value> + PartialEq>(&mut self, name: &str, value: V, usual: V);
    fn set_node(&mut self, name: &str, part: Option<&Node>);
}

impl Filled for Map<String, Value> {
    fn set(&mut self, name: &str, value: impl Into<Value>) {
        self.insert(name.to_owned(), value.into());
    }

    fn set_unless<V: Into<Value> + PartialEq>(&mut self, name: &str, value: V, usual: V) {
        if value != usual {
            self.set(name, value);
        }
    }

    fn set_node(&mut self, name: &str, part: Option<&Node>) {
        if let Some(part) = part {
            self.set(name, node(part));
        }
    }
}

fn object(is: &str) -> Map<String, Value> {
    Map::from_iter([("is".to_owned(), Value::from(is))])
}

/// Six decimals, as the golden files keep numbers.
fn rounded(value: f64) -> Value {
    if !value.is_finite() {
        let name = if value.is_nan() { "nan" } else { "inf" };
        return Value::from(if value < 0.0 { "-inf" } else { name });
    }
    Value::from(format!("{value:.6}").parse().map_or(value, |rounded: f64| rounded + 0.0))
}

fn kind_name(kind: &Kind) -> &'static str {
    match kind {
        Kind::Paragraph { .. } => "paragraph",
        Kind::Heading { .. } => "heading",
        Kind::ListItem { .. } => "list_item",
        Kind::Quote { .. } => "quote",
        Kind::Code => "code",
        Kind::Rule => "rule",
        Kind::Table(_) => "table",
        Kind::Picture(_) => "picture",
        Kind::Blank => "blank",
        Kind::PageBreak => "page_break",
    }
}

fn sym_kind(kind: SymKind) -> &'static str {
    match kind {
        SymKind::Ord => "ord",
        SymKind::Bin => "bin",
        SymKind::Rel => "rel",
        SymKind::Punct => "punct",
        SymKind::Open => "open",
        SymKind::Close => "close",
        SymKind::Func => "func",
        SymKind::Text => "text",
    }
}

fn mark_kind(kind: MarkKind) -> &'static str {
    match kind {
        MarkKind::Bar => "bar",
        MarkKind::Under => "under",
        MarkKind::Boxed => "box",
        other => other.command(),
    }
}

/// The SHA-256 of bytes, in hexadecimal (FIPS 180-4).
pub fn sha256(data: &[u8]) -> String {
    let mut message = data.to_vec();
    message.push(0x80);
    message.resize((message.len() + 8).next_multiple_of(64) - 8, 0);
    message.extend((8 * data.len() as u64).to_be_bytes());
    let mut state = SHA_BEGIN;
    for block in message.as_chunks::<64>().0 {
        let mut words = [0_u32; 64];
        for (word, bytes) in words.iter_mut().zip(block.as_chunks().0) {
            *word = u32::from_be_bytes(*bytes);
        }
        for n in 16..64 {
            let (a, b) = (words[n - 15], words[n - 2]);
            let first = a.rotate_right(7) ^ a.rotate_right(18) ^ a >> 3;
            let second = b.rotate_right(17) ^ b.rotate_right(19) ^ b >> 10;
            words[n] = words[n - 16].wrapping_add(first).wrapping_add(words[n - 7]).wrapping_add(second);
        }
        let mut s = state;
        for (word, round) in words.into_iter().zip(SHA_ROUNDS) {
            let mixed = s[4].rotate_right(6) ^ s[4].rotate_right(11) ^ s[4].rotate_right(25);
            let chosen = s[4] & s[5] ^ !s[4] & s[6];
            let first = s[7].wrapping_add(mixed).wrapping_add(chosen).wrapping_add(round).wrapping_add(word);
            let mixed = s[0].rotate_right(2) ^ s[0].rotate_right(13) ^ s[0].rotate_right(22);
            let most = s[0] & s[1] ^ s[0] & s[2] ^ s[1] & s[2];
            s.rotate_right(1);
            s[4] = s[4].wrapping_add(first);
            s[0] = first.wrapping_add(mixed).wrapping_add(most);
        }
        for (kept, new) in state.iter_mut().zip(s) {
            *kept = kept.wrapping_add(new);
        }
    }
    state.iter().fold(String::new(), |mut out, word| {
        // writing to a string cannot fail
        let _ = write!(out, "{word:08x}");
        out
    })
}

const SHA_BEGIN: [u32; 8] = [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19];

#[rustfmt::skip]
const SHA_ROUNDS: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
