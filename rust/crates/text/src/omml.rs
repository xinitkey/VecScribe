//! Formulas of Word (OMML) as a tree.
//!
//! Nothing here fails: what cannot be understood is read for its letters.

use roxmltree::Node as El;

use crate::chars::{is_space, trim};
use crate::formula::{
    Arrow, BIG_SIGNS, Big, Fence, Formula, Frac, FracSize, Gap, Grid, Limits, Lost, Mark, MarkKind, Node, Place, Root, Row,
    Script, Stack, Sym, SymKind, decimal_commas, is_function, is_limit_function, sign,
};
use crate::model::Align;
use crate::omml_tables::{COMBINING, COMPOSED, UPRIGHT};
use crate::xml;

/// Formulas.
pub(crate) const M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
/// Words.
pub(crate) const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const MC: &str = "http://schemas.openxmlformats.org/markup-compatibility/2006";
const MAX_DEPTH: usize = 50;
const MAX_CELLS: usize = 10_000;
/// Which letters are the name of a function: those that are known, or any.
const KNOWN: u8 = 1;
const ANY: u8 = 2;
/// Between the columns of a system, only until its rows are cut.
const COLUMN: &str = "\u{0}column";
const WIDE: f64 = 2.8;

const BRACKETS: &str = "()[]{}⟨⟩⌊⌋⌈⌉|‖/↑↓";
const HIDDEN: &str =
    "\u{ad}\u{200b}\u{200c}\u{200d}\u{200e}\u{200f}\u{2060}\u{2061}\u{2062}\u{2063}\u{2064}\u{fe00}\u{fe0e}\u{fe0f}\u{feff}";

fn hidden(c: char) -> bool {
    HIDDEN.contains(c)
}

fn space_width(c: char) -> f64 {
    match c {
        '\t' | '\u{2001}' | '\u{2003}' | '\u{3000}' => 1.4,
        '\u{2000}' | '\u{2002}' => 0.7,
        '\u{2005}' | '\u{205f}' => 0.35,
        '\u{2006}' | '\u{2008}' | '\u{2009}' | '\u{202f}' => 0.25,
        '\u{2007}' => 0.6,
        '\u{200a}' => 0.1,
        _ => 0.5,
    }
}

/// Signs that are written alike: `str.translate(_ALIKE)`.
fn alike(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        out.push_str(match c {
            '–' => "−",
            '\'' => "′",
            '″' => "′′",
            '‴' => "′′′",
            '⩽' => "≤",
            '⩾' => "≥",
            '≃' => "≅",
            '⟶' => "→",
            '⟵' => "←",
            '⟷' => "↔",
            '⟹' => "⇒",
            '⟸' => "⇐",
            '⟺' => "⇔",
            '⇌' => "⇄",
            '⋀' => "∧",
            '⋁' => "∨",
            '\u{2329}' | '\u{3008}' => "⟨",
            '\u{232a}' | '\u{3009}' => "⟩",
            'ς' => "σ",
            '∕' | '⁄' => "/",
            _ => {
                out.push(c);
                continue;
            }
        });
    }
    out
}

/// `text[:1]`.
fn first(text: &str) -> String {
    text.chars().next().map(String::from).unwrap_or_default()
}

/// Letters of other alphabets of mathematics are the same letters, written by hand: `_upright`.
fn upright(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match UPRIGHT.binary_search_by_key(&u32::from(c), |&(code, _)| code) {
            Ok(i) => out.push_str(UPRIGHT[i].1),
            Err(_) => out.push(c),
        }
    }
    out
}

fn is_combining(c: char) -> bool {
    let code = u32::from(c);
    let i = COMBINING.partition_point(|&(_, last)| last < code);
    COMBINING.get(i).is_some_and(|&(first, _)| first <= code)
}

/// The one character NFC makes of a text and a mark, if it makes one.
fn composed(text: &str, mark: char) -> Option<char> {
    let mut chars = text.chars();
    let (Some(base), None) = (chars.next(), chars.next()) else { return None };
    let key = (u32::from(base), u32::from(mark));
    let i = COMPOSED.binary_search_by_key(&key, |&(c, m, _)| (c, m)).ok()?;
    char::from_u32(COMPOSED[i].2)
}

/// The mark an accent of Word stands for.
fn accent(c: char) -> Option<MarkKind> {
    MarkKind::of_accent(c)
}

/// In their order, only one of the alternatives, nothing that was deleted.
pub(crate) fn children<'a, 'i>(el: El<'a, 'i>) -> Vec<El<'a, 'i>> {
    let mut out = Vec::new();
    for child in xml::children(el) {
        if xml::is(child, MC, "AlternateContent") {
            if let Some(one) = xml::find_one(child, MC, "Choice").or_else(|| xml::find_one(child, MC, "Fallback")) {
                out.extend(children(one));
            }
        } else if !xml::is(child, W, "del") && !xml::is(child, W, "moveFrom") {
            out.push(child);
        }
    }
    out
}

/// Whether an element only says how another looks.
pub(crate) fn is_properties(el: El<'_, '_>) -> bool {
    el.tag_name().name().ends_with("Pr")
}

/// What an `m:oMath` element says.
pub(crate) fn formula(el: El<'_, '_>, display: bool) -> Formula {
    let tree = Reader { depth: 0 }.row(Some(el), 0);
    Formula::of(Node::Row(tree), if display { Place::Display } else { Place::Line })
}

/// A property of a structure; none if there is none, "" if it is there but empty.
fn value<'a>(el: El<'a, '_>, tag: &str) -> Option<&'a str> {
    let ns = el.tag_name().namespace().unwrap_or("");
    let props = xml::find_one(el, ns, &format!("{}Pr", el.tag_name().name()))?;
    Some(xml::find_one(props, M, tag)?.attribute((M, "val")).unwrap_or(""))
}

fn on(el: El<'_, '_>, tag: &str) -> bool {
    !matches!(value(el, tag), None | Some("0" | "false" | "off"))
}

fn some(part: Row) -> Option<Node> {
    (!part.items.is_empty()).then_some(Node::Row(part))
}

fn boxed(node: Option<Node>) -> Option<Box<Node>> {
    node.map(Box::new)
}

/// The elements of a name among the children.
fn all<'a, 'i>(el: El<'a, 'i>, tag: &str) -> Vec<El<'a, 'i>> {
    children(el).into_iter().filter(|c| xml::is(*c, M, tag)).collect()
}

fn lost(name: &str) -> Node {
    Node::Lost(Lost { name: name.to_owned() })
}

fn is_column(node: &Node) -> bool {
    matches!(node, Node::Lost(lost) if lost.name == COLUMN)
}

fn sym(text: &str) -> Node {
    Node::Sym(Sym::new(text, SymKind::Ord))
}

fn of(c: &str) -> Node {
    Node::Sym(c.chars().next().map_or_else(Sym::default, sign))
}

// -- structures ---------------------------------------------------------------------------- //

struct Reader {
    depth: usize,
}

impl Reader {
    fn row(&mut self, el: Option<El<'_, '_>>, name: u8) -> Row {
        row_of(self.items(el, name, false))
    }

    fn part(&mut self, el: El<'_, '_>, tag: &str, name: u8) -> Row {
        self.row(xml::find_one(el, M, tag), name)
    }

    fn base(&mut self, el: El<'_, '_>, name: u8) -> Node {
        self.part(el, "e", name).single()
    }

    fn items(&mut self, el: Option<El<'_, '_>>, name: u8, array: bool) -> Vec<Node> {
        let Some(el) = el else { return Vec::new() };
        if self.depth >= MAX_DEPTH {
            return vec![lost("formula")]; // deeper than anybody writes
        }
        self.depth += 1;
        let mut out = Vec::new();
        for child in children(el) {
            out.extend(self.nodes(child, name, array));
        }
        self.depth -= 1;
        out
    }

    fn nodes(&mut self, el: El<'_, '_>, name: u8, array: bool) -> Vec<Node> {
        if is_properties(el) {
            return Vec::new();
        }
        if xml::is(el, M, "r") {
            return run(el, name, array);
        }
        let local = el.tag_name().name();
        let known = el.tag_name().namespace() == Some(M)
            && matches!(
                local,
                "f" | "sSup"
                    | "sSub"
                    | "sSubSup"
                    | "sPre"
                    | "rad"
                    | "nary"
                    | "func"
                    | "limLow"
                    | "limUpp"
                    | "d"
                    | "m"
                    | "eqArr"
                    | "acc"
                    | "bar"
                    | "box"
                    | "borderBox"
                    | "groupChr"
                    | "phant"
            );
        if !known {
            return self.items(Some(el), name, array);
        }
        let deleted = xml::find_one(el, M, &format!("{local}Pr"))
            .and_then(|props| xml::find_one(props, M, "ctrlPr"))
            .and_then(|ctrl| xml::find_one(ctrl, W, "del"));
        if deleted.is_some() {
            return Vec::new();
        }
        let node = match local {
            "f" => self.fraction(el),
            "sSup" | "sSub" | "sSubSup" => self.scripts(el, name),
            "sPre" => self.before(el, name),
            "rad" => self.root(el),
            "nary" => self.operator(el),
            "func" => self.function(el),
            "limLow" | "limUpp" => self.limit(el, name),
            "d" => self.fence(el),
            "m" => self.matrix(el),
            "eqArr" => self.array(el),
            "acc" => self.accent(el),
            "bar" => self.bar(el),
            "box" => Node::Row(self.part(el, "e", name)),
            "borderBox" => self.border(el),
            "groupChr" => self.group(el),
            _ => self.phantom(el, name),
        };
        match node {
            Node::Row(row) => row.items,
            other => vec![other],
        }
    }

    fn fraction(&mut self, el: El<'_, '_>) -> Node {
        let kind = value(el, "type").filter(|kind| !kind.is_empty()).unwrap_or("bar");
        let (top, bottom) = (self.part(el, "num", 0), self.part(el, "den", 0));
        if kind == "lin" || kind == "skw" {
            let mut items = grouped(top).items;
            items.push(sym("/"));
            items.extend(grouped(bottom).items);
            return Node::Row(Row { items });
        }
        Node::Frac(Frac {
            top: Box::new(Node::Row(top)),
            bottom: Box::new(Node::Row(bottom)),
            bar: kind != "noBar",
            size: FracSize::Auto,
        })
    }

    fn scripts(&mut self, el: El<'_, '_>, name: u8) -> Node {
        let base = self.base(el, name);
        let sub = some(self.part(el, "sub", 0));
        let sup = some(self.part(el, "sup", 0));
        scripted(base, sub, sup)
    }

    fn before(&mut self, el: El<'_, '_>, name: u8) -> Node {
        let sub = some(self.part(el, "sub", 0));
        let sup = some(self.part(el, "sup", 0));
        let mut items = vec![scripted(Node::Row(Row::default()), sub, sup)];
        items.extend(self.part(el, "e", name).items);
        Node::Row(Row { items })
    }

    fn root(&mut self, el: El<'_, '_>) -> Node {
        let body = self.part(el, "e", 0);
        let degree = if on(el, "degHide") { None } else { some(self.part(el, "deg", 0)) };
        Node::Root(Root { body: Box::new(Node::Row(body)), degree: boxed(degree) })
    }

    fn operator(&mut self, el: El<'_, '_>) -> Node {
        let ch = value(el, "chr").map_or_else(|| "∫".to_owned(), |c| first(&alike(c)));
        let sub = if on(el, "subHide") { None } else { some(self.part(el, "sub", 0)) };
        let sup = if on(el, "supHide") { None } else { some(self.part(el, "sup", 0)) };
        let place = match value(el, "limLoc").unwrap_or("") {
            "undOvr" => Some(true),
            "subSup" => Some(false),
            _ => None,
        };
        let big = if !ch.is_empty() && BIG_SIGNS.contains(ch.as_str()) {
            let limits = match place {
                Some(true) if sub.is_some() || sup.is_some() => Limits::Above,
                Some(false) if sub.is_some() || sup.is_some() => Limits::Behind,
                _ => Limits::Auto,
            };
            Node::Big(Big { sign: ch, sub: boxed(sub), sup: boxed(sup), limits })
        } else if place == Some(true) && !ch.is_empty() {
            stacked(of(&ch), sub, sup)
        } else {
            scripted(if ch.is_empty() { Node::Row(Row::default()) } else { of(&ch) }, sub, sup)
        };
        let mut items = vec![big];
        items.extend(self.part(el, "e", 0).items);
        Node::Row(Row { items })
    }

    fn function(&mut self, el: El<'_, '_>) -> Node {
        let mut items = self.part(el, "fName", ANY).items;
        items.extend(self.part(el, "e", 0).items);
        Node::Row(Row { items })
    }

    fn limit(&mut self, el: El<'_, '_>, name: u8) -> Node {
        let base = self.base(el, name.max(KNOWN));
        let small = some(self.part(el, "lim", 0));
        if xml::is(el, M, "limLow") { stacked(base, small, None) } else { stacked(base, None, small) }
    }

    fn fence(&mut self, el: El<'_, '_>) -> Node {
        let given = |tag: &str, usual: &str| value(el, tag).map_or_else(|| usual.to_owned(), |c| first(&alike(c)));
        let (left, right, between) = (given("begChr", "("), given("endChr", ")"), given("sepChr", "|"));
        let mut inside = Vec::new();
        for (n, e) in all(el, "e").into_iter().enumerate() {
            if n > 0 && !between.is_empty() {
                let mark = sign(if between == "|" { '∣' } else { between.chars().next().unwrap_or('|') });
                let kind = if mark.kind == SymKind::Ord { SymKind::Rel } else { mark.kind };
                inside.push(Node::Sym(Sym::new(mark.text, kind)));
            }
            inside.extend(self.row(Some(e), 0).items);
        }
        let plain = |ch: String| match ch.as_str() {
            "∥" => "‖".to_owned(),
            "∣" | "│" => "|".to_owned(),
            _ => ch,
        };
        let (left, right) = (plain(left), plain(right));
        let bracket = |ch: &str| !ch.is_empty() && BRACKETS.contains(ch);
        let outside = |ch: &str| if !ch.is_empty() && !bracket(ch) { vec![of(ch)] } else { Vec::new() };
        let (before, after) = (outside(&left), outside(&right));
        let (left, right) =
            (if bracket(&left) { left } else { String::new() }, if bracket(&right) { right } else { String::new() });
        let mut body = Node::Row(inside.into_iter().collect());
        if !left.is_empty() || !right.is_empty() {
            let Node::Row(row) = body else { unreachable!("a row") };
            let only = (row.items.len() == 1).then(|| row.items[0].clone());
            let alone = matches!(&only, Some(Node::Grid(_)) | Some(Node::Frac(Frac { bar: false, .. })));
            let inner = match only {
                Some(only) if alone => only,
                _ => Node::Row(row),
            };
            body = Node::Fence(Fence { left, right, body: Box::new(inner) });
        }
        let mut items = before;
        items.push(body);
        items.extend(after);
        Node::Row(Row { items })
    }

    fn matrix(&mut self, el: El<'_, '_>) -> Node {
        let mut align = String::new();
        for props in xml::find_all(el, M, "mPr") {
            for columns in xml::find_all(props, M, "mcs") {
                for column in xml::find_all(columns, M, "mc") {
                    let count = value(column, "count").unwrap_or("");
                    let how = match value(column, "mcJc").unwrap_or("") {
                        "left" => "l",
                        "right" => "r",
                        _ => "c",
                    };
                    let times = if (1..=2).contains(&count.len()) && count.bytes().all(|b| b.is_ascii_digit()) {
                        count.parse().unwrap_or(1)
                    } else {
                        1
                    };
                    align.push_str(&how.repeat(times));
                }
            }
        }
        let rows: Vec<Vec<Row>> =
            all(el, "mr").into_iter().map(|line| all(line, "e").into_iter().map(|e| self.row(Some(e), 0)).collect()).collect();
        let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
        let align: String = align.chars().take(widest).collect();
        let align = if align.chars().any(|c| c != 'c') { align } else { "c".to_owned() };
        grid(rows, &align)
    }

    fn array(&mut self, el: El<'_, '_>) -> Node {
        let mut rows: Vec<Vec<Row>> = Vec::new();
        for line in all(el, "e") {
            let mut cells: Vec<Vec<Node>> = vec![Vec::new()];
            for item in self.items(Some(line), 0, true) {
                if is_column(&item) {
                    cells.push(Vec::new());
                } else if let Some(cell) = cells.last_mut() {
                    cell.push(item);
                }
            }
            rows.push(cells.into_iter().map(row_of).collect());
        }
        if rows.len() == 1 {
            let only = rows.pop().unwrap_or_default();
            return Node::Row(only.into_iter().map(Node::Row).collect());
        }
        let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
        if widest == 2 && rows.iter().all(|r| r[0].items.is_empty()) {
            // the mark stands before everything
            rows = rows.into_iter().map(|r| r.into_iter().skip(1).collect()).collect();
        }
        let align = if rows.iter().any(|r| r.len() > 1) { "rl" } else { "l" };
        grid(rows, align)
    }

    fn accent(&mut self, el: El<'_, '_>) -> Node {
        let ch = value(el, "chr").unwrap_or("\u{302}").to_owned();
        accented(self.part(el, "e", 0), &ch, true)
    }

    fn bar(&mut self, el: El<'_, '_>) -> Node {
        let kind = if value(el, "pos") == Some("top") { MarkKind::Bar } else { MarkKind::Under };
        Node::Mark(Mark { kind, body: Box::new(Node::Row(self.part(el, "e", 0))) })
    }

    fn border(&mut self, el: El<'_, '_>) -> Node {
        let mut inside = Node::Row(self.part(el, "e", 0));
        if ["BLTR", "TLBR", "H", "V"].iter().any(|how| on(el, &format!("strike{how}"))) {
            inside = Node::Mark(Mark { kind: MarkKind::Cancel, body: Box::new(inside) });
        }
        let sides: Vec<&str> =
            ["Top", "Bot", "Left", "Right"].into_iter().filter(|side| !on(el, &format!("hide{side}"))).collect();
        if sides.len() > 1 {
            return Node::Mark(Mark { kind: MarkKind::Boxed, body: Box::new(inside) });
        }
        match sides.first() {
            Some(&"Top") => Node::Mark(Mark { kind: MarkKind::Bar, body: Box::new(inside) }),
            Some(&"Bot") => Node::Mark(Mark { kind: MarkKind::Under, body: Box::new(inside) }),
            _ => inside,
        }
    }

    fn group(&mut self, el: El<'_, '_>) -> Node {
        let inside = self.part(el, "e", 0);
        let ch = value(el, "chr").map_or_else(|| "⏟".to_owned(), |c| first(&alike(c)));
        let top = value(el, "pos") == Some("top");
        if ch.is_empty() {
            return Node::Row(inside);
        }
        if ch == "⏞" || ch == "⏟" {
            let kind = if top || ch == "⏞" { MarkKind::Overbrace } else { MarkKind::Underbrace };
            return Node::Mark(Mark { kind, body: Box::new(Node::Row(inside)) });
        }
        let usual = if top { "top" } else { "bot" };
        let on_line = value(el, "vertJc").filter(|v| !v.is_empty()).unwrap_or(usual);
        if on_line == usual {
            return if top {
                stacked(of(&ch), Some(Node::Row(inside)), None)
            } else {
                stacked(of(&ch), None, Some(Node::Row(inside)))
            };
        }
        accented(inside, &ch, top)
    }

    fn phantom(&mut self, el: El<'_, '_>, name: u8) -> Node {
        if value(el, "show").is_none() || on(el, "show") {
            Node::Row(self.part(el, "e", name))
        } else {
            Node::Row(Row::default())
        }
    }
}

/// A row whose signs bring their own room, so that a typed space next to them is none.
fn row_of(items: Vec<Node>) -> Row {
    let items = decimal_commas(items);
    let mut out: Vec<Node> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if let Node::Gap(gap) = item
            && gap.width < 1.0
        {
            let skip = match (out.last(), items.get(i + 1)) {
                (Some(last), Some(following)) => {
                    matches!(last, Node::Gap(_) | Node::Big(_))
                        || matches!(following, Node::Gap(_))
                        || matches!(last, Node::Sym(s) if matches!(s.kind, SymKind::Rel | SymKind::Bin | SymKind::Punct | SymKind::Open | SymKind::Func))
                        || matches!(following, Node::Sym(s) if matches!(s.kind, SymKind::Rel | SymKind::Bin | SymKind::Punct | SymKind::Close))
                }
                _ => true,
            };
            if skip {
                continue;
            }
        }
        if let (Node::Sym(word), Some(Node::Sym(last))) = (item, out.last_mut())
            && word.kind == SymKind::Text
            && last.kind == SymKind::Text
        {
            last.text.push_str(&word.text);
            continue;
        }
        out.push(item.clone());
    }
    out.into_iter().collect()
}

/// In brackets if it would fall apart next to a slash.
fn grouped(part: Row) -> Row {
    let loose = part.items.iter().any(|item| {
        matches!(item, Node::Big(_))
            || matches!(item, Node::Sym(s) if matches!(s.kind, SymKind::Bin | SymKind::Rel | SymKind::Punct))
    });
    if loose {
        Row { items: vec![Node::Fence(Fence { left: "(".to_owned(), right: ")".to_owned(), body: Box::new(Node::Row(part)) })] }
    } else {
        part
    }
}

fn scripted(base: Node, sub: Option<Node>, sup: Option<Node>) -> Node {
    if let Node::Big(big) = &base
        && !(big.sub.is_some() && sub.is_some() || big.sup.is_some() && sup.is_some())
    {
        let limits = if sub.is_some() || sup.is_some() { Limits::Behind } else { big.limits };
        let Node::Big(big) = base else { unreachable!("a large sign") };
        return Node::Big(Big { sign: big.sign, sub: big.sub.or(boxed(sub)), sup: big.sup.or(boxed(sup)), limits });
    }
    if sub.is_none() && sup.is_none() {
        return base;
    }
    if let Node::Sym(s) = &base
        && s.kind == SymKind::Func
        && is_limit_function(&s.text)
    {
        return Node::Stack(Stack { base: Box::new(base), below: boxed(sub), above: boxed(sup) });
    }
    let degree = |text: &str, kind: SymKind| Some(Node::Row(Row { items: vec![Node::Sym(Sym::new(text, kind))] }));
    if sub.is_none() && (sup == degree("∘", SymKind::Bin) || sup == degree("°", SymKind::Ord)) {
        return Node::Row(Row { items: vec![base, sym("°")] });
    }
    Node::Script(Script { base: Box::new(base), sub: boxed(sub), sup: boxed(sup) })
}

fn stacked(base: Node, below: Option<Node>, above: Option<Node>) -> Node {
    if below.is_none() && above.is_none() {
        return base;
    }
    match base {
        Node::Sym(s) if ["→", "←", "⇒", "⇄"].contains(&s.text.as_str()) => {
            Node::Arrow(Arrow { sign: s.text, below: boxed(below), above: boxed(above) })
        }
        Node::Big(big) if !(big.sub.is_some() && below.is_some() || big.sup.is_some() && above.is_some()) => {
            Node::Big(Big { sign: big.sign, sub: big.sub.or(boxed(below)), sup: big.sup.or(boxed(above)), limits: Limits::Above })
        }
        Node::Stack(stack) if !(stack.below.is_some() && below.is_some() || stack.above.is_some() && above.is_some()) => {
            Node::Stack(Stack { base: stack.base, below: stack.below.or(boxed(below)), above: stack.above.or(boxed(above)) })
        }
        Node::Arrow(arrow) if !(arrow.below.is_some() && below.is_some() || arrow.above.is_some() && above.is_some()) => {
            Node::Arrow(Arrow { sign: arrow.sign, below: arrow.below.or(boxed(below)), above: arrow.above.or(boxed(above)) })
        }
        base => Node::Stack(Stack { base: Box::new(base), below: boxed(below), above: boxed(above) }),
    }
}

fn accented(body: Row, ch: &str, top: bool) -> Node {
    let Some(c) = ch.chars().next() else { return Node::Row(body) };
    let mut kind = match c {
        '\u{33f}' => Some(MarkKind::Bar),
        '\u{333}' | '\u{332}' => Some(MarkKind::Under),
        _ => accent(c),
    };
    if c == '⏞' || c == '⏟' {
        let kind = if c == '⏞' { MarkKind::Overbrace } else { MarkKind::Underbrace };
        return Node::Mark(Mark { kind, body: Box::new(Node::Row(body)) });
    }
    if kind == Some(MarkKind::Bar) && !top {
        kind = Some(MarkKind::Under);
    }
    if let Some(kind) = kind.filter(|&kind| top || kind == MarkKind::Under) {
        return Node::Mark(Mark { kind, body: Box::new(Node::Row(body)) });
    }
    let above = match c {
        '\u{300}' => "`".to_owned(),
        '\u{301}' => "´".to_owned(),
        '\u{306}' => "˘".to_owned(),
        '\u{30a}' => "°".to_owned(),
        '\u{30c}' => "ˇ".to_owned(),
        '\u{20d0}' | '\u{20d6}' => "←".to_owned(),
        '\u{20e1}' => "↔".to_owned(),
        '\u{20db}' => "...".to_owned(),
        '\u{20dc}' => "....".to_owned(),
        c => c.to_string(),
    };
    let small = Some(Box::new(Node::Row(Row { items: vec![sym(&above)] })));
    let body = Box::new(Node::Row(body));
    if top {
        Node::Stack(Stack { base: body, below: None, above: small })
    } else {
        Node::Stack(Stack { base: body, below: small, above: None })
    }
}

fn grid(rows: Vec<Vec<Row>>, align: &str) -> Node {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return Node::Row(Row::default());
    }
    if width * rows.len() > MAX_CELLS {
        return lost("matrix");
    }
    let rows = rows
        .into_iter()
        .map(|r| {
            let missing = width - r.len();
            r.into_iter().map(Node::Row).chain(std::iter::repeat_n(Node::Row(Row::default()), missing)).collect()
        })
        .collect();
    let align = align
        .chars()
        .map(|c| match c {
            'l' => Align::Left,
            'r' => Align::Right,
            _ => Align::Center,
        })
        .collect();
    Node::Grid(Grid { rows, align })
}

// -- characters ----------------------------------------------------------------------------- //

fn run(el: El<'_, '_>, name: u8, array: bool) -> Vec<Node> {
    let mut text = upright(&text_of(el));
    let style = value(el, "sty");
    if value(el, "scr") == Some("double-struck") {
        text = text
            .chars()
            .map(|c| match c {
                'C' => 'ℂ',
                'N' => 'ℕ',
                'Q' => 'ℚ',
                'R' => 'ℝ',
                'Z' => 'ℤ',
                c => c,
            })
            .collect();
    }
    let letters: String = text.chars().filter(|&c| !is_space(c) && !hidden(c)).collect();
    let known = is_function(&letters) || is_limit_function(&letters);
    let alpha = !letters.is_empty() && letters.chars().all(crate::is_alpha);
    if known && (name != 0 || style == Some("p")) || name == ANY && letters.chars().count() > 1 && alpha {
        return vec![Node::Sym(Sym::new(letters, SymKind::Func))];
    }
    if on(el, "nor") {
        let said = collapsed(&text.chars().filter(|&c| !hidden(c)).collect::<String>());
        if said.is_empty() {
            return Vec::new();
        }
        return vec![if trim(&said).is_empty() {
            Node::Gap(Gap { width: 0.5 })
        } else {
            Node::Sym(Sym::new(said, SymKind::Text))
        }];
    }
    signs(&alike(&text), array)
}

/// `re.sub(r"\s+", " ", text)`.
fn collapsed(text: &str) -> String {
    let mut out = String::new();
    let mut space = false;
    for c in text.chars() {
        if is_space(c) {
            if !space {
                out.push(' ');
            }
            space = true;
        } else {
            out.push(c);
            space = false;
        }
    }
    out
}

fn text_of(el: El<'_, '_>) -> String {
    let mut out = String::new();
    for child in children(el) {
        if xml::is(child, M, "t") || xml::is(child, W, "t") {
            out += &xml::text(child).unwrap_or_default();
        } else if xml::is(child, W, "sym") {
            out += &symbol(child.attribute((W, "font")).unwrap_or(""), child.attribute((W, "char")).unwrap_or(""));
        } else if xml::is(child, W, "tab") || xml::is(child, W, "br") || xml::is(child, W, "cr") {
            out.push(' ');
        } else if xml::is(child, W, "noBreakHyphen") {
            out.push('-');
        } else if !is_properties(child) {
            out += &text_of(child);
        }
    }
    out
}

fn signs(text: &str, array: bool) -> Vec<Node> {
    let mut out = Vec::new();
    for c in text.chars() {
        if hidden(c) {
            continue;
        }
        if is_combining(c) {
            combine(&mut out, c);
        } else if array && (c == '&' || c == '#') {
            out.push(if c == '&' { lost(COLUMN) } else { Node::Gap(Gap { width: WIDE }) });
        } else if is_space(c) {
            out.push(Node::Gap(Gap { width: space_width(c) }));
        } else if BIG_SIGNS.contains(c) {
            out.push(Node::Big(Big { sign: c.to_string(), sub: None, sup: None, limits: Limits::Auto }));
        } else {
            out.push(if c == '…' { sym("...") } else { Node::Sym(sign(c)) });
        }
    }
    out
}

/// A mark typed after its letter.
fn combine(out: &mut Vec<Node>, c: char) {
    let Some(Node::Sym(last)) = out.last_mut() else {
        out.push(sym(&c.to_string()));
        return;
    };
    let one = composed(&last.text, c);
    let cyrillic = one.is_some_and(|one| ('Ѐ'..='ӿ').contains(&one));
    if let Some(kind) = accent(c).filter(|_| !cyrillic) {
        let body = Box::new(Node::Row(Row { items: vec![Node::Sym(std::mem::take(last))] }));
        *out.last_mut().expect("the last sign") = Node::Mark(Mark { kind, body });
    } else if let Some(one) = one {
        *last = sign(one);
    } else if c == '\u{337}' || c == '\u{338}' {
        let body = Box::new(Node::Row(Row { items: vec![Node::Sym(std::mem::take(last))] }));
        *out.last_mut().expect("the last sign") = Node::Mark(Mark { kind: MarkKind::Cancel, body });
    } else {
        out.push(sym(&c.to_string()));
    }
}

// -- fonts of signs ----------------------------------------------------------------------------- //

/// The Symbol font from 0x20 and from 0xA0; a NUL is no sign.
const SYMBOL_LOW: &str = " !∀#∃%&∋()∗+,−./0123456789:;<=>?≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_‾αβχδεφγηιϕκλμνοπθρστυϖωξψζ{|}∼";
const SYMBOL_HIGH: &str = "€ϒ′≤/∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…⏐⎯↵ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇®©™∏√⋅¬∧∨⇔⇐⇑⇒⇓◊⟨®©™∑⎛⎜⎝⎡⎢⎣⎧⎨⎩⎪\0⟩∫⌠⎮⌡⎞⎟⎠⎤⎥⎦⎫⎬⎭";
const WINGDINGS: &[(u32, char)] = &[
    (0x20, ' '),
    (0x4A, '☺'),
    (0x4C, '☹'),
    (0x6C, '●'),
    (0x6E, '■'),
    (0x6F, '□'),
    (0x71, '□'),
    (0x72, '□'),
    (0x75, '◆'),
    (0x76, '❖'),
    (0x77, '◆'),
    (0x9E, '·'),
    (0x9F, '•'),
    (0xA1, '○'),
    (0xA7, '▪'),
    (0xA8, '☐'),
    (0xAB, '★'),
    (0xD8, '➢'),
    (0xDF, '←'),
    (0xE0, '→'),
    (0xE1, '↑'),
    (0xE2, '↓'),
    (0xE7, '←'),
    (0xE8, '→'),
    (0xE9, '↑'),
    (0xEA, '↓'),
    (0xEF, '⇐'),
    (0xF0, '⇒'),
    (0xF3, '⇔'),
    (0xFB, '✗'),
    (0xFC, '✓'),
    (0xFD, '☒'),
    (0xFE, '☑'),
];
const WINGDINGS_2: [(u32, char); 7] = [(0x20, ' '), (0x4F, '✗'), (0x50, '✓'), (0x51, '☒'), (0x52, '☑'), (0x97, '●'), (0xA3, '☐')];
const WEBDINGS: [(u32, char); 3] = [(0x20, ' '), (0x61, '✓'), (0x72, '✗')];
/// A letter no font has.
pub(crate) const UNKNOWN: char = '\u{fffd}';

/// The sign a font of signs has at a place, if it is one of them.
fn font_sign(font: &str, code: u32) -> Option<Option<char>> {
    let in_line = |line: &str, start: u32| {
        code.checked_sub(start).and_then(|i| line.chars().nth(usize::try_from(i).ok()?)).filter(|&c| c != '\0')
    };
    let listed = |list: &[(u32, char)]| list.iter().find(|&&(at, c)| at == code && c != '\0').map(|&(_, c)| c);
    Some(match font {
        "symbol" => in_line(SYMBOL_LOW, 0x20).filter(|_| code < 0xA0).or_else(|| in_line(SYMBOL_HIGH, 0xA0)),
        "wingdings" => listed(WINGDINGS),
        "wingdings 2" => listed(&WINGDINGS_2),
        "wingdings 3" => listed(&[(0x20, ' ')]),
        "webdings" => listed(&WEBDINGS),
        _ => return None,
    })
}

/// The sign of a `w:sym`; one that nobody knows is reported as a letter no font has.
pub(crate) fn symbol(font: &str, char_code: &str) -> String {
    let hex = (1..=6).contains(&char_code.len()) && char_code.bytes().all(|b| b.is_ascii_hexdigit());
    let code = if hex { u32::from_str_radix(char_code, 16).unwrap_or(0) } else { 0 };
    let font = trim(font).to_lowercase();
    if let Some(found) = font_sign(&font, code & 0xFF) {
        let usable = code < 0x100 || (0xF000..=0xF0FF).contains(&code);
        return found.filter(|_| usable).unwrap_or(UNKNOWN).to_string();
    }
    let usable = (0x20..0xD800).contains(&code) || (0xF900..0xFFFE).contains(&code);
    char::from_u32(code).filter(|_| usable).unwrap_or(UNKNOWN).to_string()
}

/// Signs of a symbol font, kept in the private area of Unicode: `_readable`.
pub(crate) fn readable(text: &str, font: &str) -> String {
    if !matches!(font.to_lowercase().as_str(), "symbol" | "wingdings" | "wingdings 2" | "wingdings 3" | "webdings") {
        return text.to_owned();
    }
    text.chars()
        .map(
            |c| {
                if (0xF000..=0xF0FF).contains(&u32::from(c)) {
                    symbol(font, &format!("{:x}", u32::from(c)))
                } else {
                    c.to_string()
                }
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(body: &str) -> Formula {
        let source = format!("<m:oMath xmlns:m=\"{M}\" xmlns:w=\"{W}\">{body}</m:oMath>");
        let doc = xml::parse(&source).expect("XML");
        formula(doc.root_element(), false)
    }

    #[test]
    fn signs_of_fonts_are_known() {
        assert_eq!(symbol("Symbol", "F061"), "α");
        assert_eq!(symbol(" symbol ", "d6"), "√");
        assert_eq!(symbol("Symbol", "E0"), "◊");
        assert_eq!(symbol("Symbol", "F0E0"), "◊");
        assert_eq!(symbol("Symbol", "F0F0"), "\u{fffd}");
        assert_eq!(symbol("Wingdings", "F0FC"), "✓");
        assert_eq!(symbol("Arial", "41"), "A");
        assert_eq!(symbol("Arial", "D800"), "\u{fffd}");
        assert_eq!(symbol("Arial", "x"), "\u{fffd}");
        assert_eq!(readable("\u{f061}b", "Symbol"), "αb");
    }

    #[test]
    fn letters_marks_and_spaces_are_read_as_python_reads_them() {
        assert_eq!(upright("𝑥ϕℂ"), "xφℂ");
        assert!(is_combining('\u{301}') && !is_combining('a'));
        assert_eq!(
            (composed("е", '\u{308}'), composed("a", '\u{340}'), composed("...", '\u{301}')),
            (Some('ё'), Some('à'), None)
        );
        assert_eq!(collapsed(" a \t b "), " a b ");
        assert_eq!(alike("a–b″"), "a−b′′");
    }

    #[test]
    fn formulas_become_trees() {
        let fraction = read("<m:f><m:num><m:r><m:t>a</m:t></m:r></m:num><m:den><m:r><m:t>2</m:t></m:r></m:den></m:f>");
        assert!(matches!(&fraction.tree.items[..], [Node::Frac(Frac { bar: true, .. })]), "{fraction:?}");
        let marked = read("<m:r><m:t>x\u{305}е\u{308}</m:t></m:r>");
        assert!(matches!(&marked.tree.items[0], Node::Mark(Mark { kind: MarkKind::Bar, .. })), "{marked:?}");
        let function = read("<m:func><m:fName><m:r><m:t>sin</m:t></m:r></m:fName><m:e><m:r><m:t>x</m:t></m:r></m:e></m:func>");
        assert_eq!(function.text(), "sin x");
    }
}
