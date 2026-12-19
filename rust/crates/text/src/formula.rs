//! A formula as a tree, whatever it was written in.
//!
//! [`plain`] gives a line of text that can be searched and counted, [`latex`] the source the
//! formula is edited as.

use crate::chars::{is_digit, is_letter, is_word, trim, trim_end};
use crate::model::Align;

/// How many parts one in the other a formula that was read has at most, its row counted.
/// Whoever walks through one may call itself.
///
/// Python lays out no formula that is deeper.
pub const MAX_HEIGHT: usize = 400;

/// What a sign is, and so the room around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SymKind {
    /// Letters and figures.
    #[default]
    Ord,
    /// An operation.
    Bin,
    /// A relation.
    Rel,
    /// A comma or a semicolon.
    Punct,
    /// An opening bracket.
    Open,
    /// A closing bracket.
    Close,
    /// The name of a function.
    Func,
    /// Words.
    Text,
}

/// Letters, figures or one sign.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Sym {
    /// What is written.
    pub text: String,
    /// What it is.
    pub kind: SymKind,
}

impl Sym {
    /// A sign of a kind.
    pub fn new(text: impl Into<String>, kind: SymKind) -> Self {
        Self { text: text.into(), kind }
    }

    fn is(&self, text: &str, kind: SymKind) -> bool {
        self.kind == kind && self.text == text
    }
}

/// One after the other.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Row {
    /// What stands in it.
    pub items: Vec<Node>,
}

impl Row {
    /// The only part of a row, or the row.
    pub(crate) fn single(mut self) -> Node {
        match self.items.pop() {
            Some(only) if self.items.is_empty() => only,
            Some(last) => {
                self.items.push(last);
                Node::Row(self)
            }
            None => Node::Row(self),
        }
    }
}

/// Parts side by side: letters become one sign, brackets that match become a fence.
impl FromIterator<Node> for Row {
    fn from_iter<I: IntoIterator<Item = Node>>(items: I) -> Self {
        let mut row = RowBuilder::default();
        row.extend(items);
        row.finish()
    }
}

/// How large a fraction is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FracSize {
    /// As large as its place allows.
    #[default]
    Auto,
    /// As on a line of its own.
    Display,
    /// As in a line of text.
    Text,
}

/// One above the other.
#[derive(Debug, Clone, PartialEq)]
pub struct Frac {
    /// Above.
    pub top: Box<Node>,
    /// Below.
    pub bottom: Box<Node>,
    /// Whether there is a line between them.
    pub bar: bool,
    /// How large it is.
    pub size: FracSize,
}

/// A root.
#[derive(Debug, Clone, PartialEq)]
pub struct Root {
    /// What stands under it.
    pub body: Box<Node>,
    /// The small figure before it.
    pub degree: Option<Box<Node>>,
}

/// Small letters behind something.
#[derive(Debug, Clone, PartialEq)]
pub struct Script {
    /// What they stand behind.
    pub base: Box<Node>,
    /// The index.
    pub sub: Option<Box<Node>>,
    /// The exponent.
    pub sup: Option<Box<Node>>,
}

/// Where the limits of a large operator stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Limits {
    /// Above and below it in a formula on a line of its own.
    #[default]
    Auto,
    /// Above and below it.
    Above,
    /// Behind it.
    Behind,
}

/// A large operator.
#[derive(Debug, Clone, PartialEq)]
pub struct Big {
    /// Its sign.
    pub sign: String,
    /// The lower limit.
    pub sub: Option<Box<Node>>,
    /// The upper limit.
    pub sup: Option<Box<Node>>,
    /// Where they stand.
    pub limits: Limits,
}

/// Something small below or above: the limit of "lim", the label of a brace.
#[derive(Debug, Clone, PartialEq)]
pub struct Stack {
    /// What it belongs to.
    pub base: Box<Node>,
    /// Below.
    pub below: Option<Box<Node>>,
    /// Above.
    pub above: Option<Box<Node>>,
}

/// An arrow as long as what is written over or under it.
#[derive(Debug, Clone, PartialEq)]
pub struct Arrow {
    /// Its sign.
    pub sign: String,
    /// Below.
    pub below: Option<Box<Node>>,
    /// Above.
    pub above: Option<Box<Node>>,
}

/// Brackets as high as what they hold; an empty string is no bracket.
#[derive(Debug, Clone, PartialEq)]
pub struct Fence {
    /// The left bracket.
    pub left: String,
    /// The right bracket.
    pub right: String,
    /// What they hold.
    pub body: Box<Node>,
}

/// Matrices and systems.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    /// The rows; what a row lacks at its end is empty.
    pub rows: Vec<Vec<Node>>,
    /// Of the columns, repeated.
    pub align: Vec<Align>,
}

impl Grid {
    /// How many columns there are.
    pub fn columns(&self) -> usize {
        self.rows.iter().map(Vec::len).max().unwrap_or(0)
    }
}

/// What a mark is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MarkKind {
    /// An arrow above.
    Vec,
    /// A line above.
    Bar,
    /// A hat.
    Hat,
    /// A tilde above.
    Tilde,
    /// A dot above.
    Dot,
    /// Two dots above.
    Ddot,
    /// A line below.
    Under,
    /// A brace above.
    Overbrace,
    /// A brace below.
    Underbrace,
    /// A box around it.
    Boxed,
    /// A stroke through it.
    Cancel,
}

impl MarkKind {
    const ALL: [Self; 11] = [
        Self::Vec,
        Self::Bar,
        Self::Hat,
        Self::Tilde,
        Self::Dot,
        Self::Ddot,
        Self::Under,
        Self::Overbrace,
        Self::Underbrace,
        Self::Boxed,
        Self::Cancel,
    ];

    /// The LaTeX command without its backslash.
    pub fn command(self) -> &'static str {
        match self {
            Self::Vec => "vec",
            Self::Bar => "overline",
            Self::Hat => "hat",
            Self::Tilde => "tilde",
            Self::Dot => "dot",
            Self::Ddot => "ddot",
            Self::Under => "underline",
            Self::Overbrace => "overbrace",
            Self::Underbrace => "underbrace",
            Self::Boxed => "boxed",
            Self::Cancel => "cancel",
        }
    }

    pub(crate) fn of_command(name: &str) -> Option<Self> {
        Some(match name {
            "overrightarrow" => Self::Vec,
            "bar" => Self::Bar,
            "widehat" => Self::Hat,
            "widetilde" => Self::Tilde,
            "bcancel" | "xcancel" => Self::Cancel,
            "fbox" => Self::Boxed,
            "mathring" => Self::Dot,
            _ => return Self::ALL.into_iter().find(|kind| kind.command() == name),
        })
    }

    /// What an accent of a formula of Word means.
    pub fn of_accent(accent: char) -> Option<Self> {
        Some(match accent {
            '\u{20d7}' | '→' | '\u{20d1}' => Self::Vec,
            '\u{305}' | '¯' | '\u{304}' | 'ˉ' | '‾' => Self::Bar,
            '\u{302}' | '^' => Self::Hat,
            '\u{303}' | '~' => Self::Tilde,
            '\u{307}' | '˙' => Self::Dot,
            '\u{308}' | '¨' => Self::Ddot,
            '\u{332}' | '_' => Self::Under,
            '\u{336}' => Self::Cancel,
            _ => return None,
        })
    }
}

/// Something with a mark.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// The mark.
    pub kind: MarkKind,
    /// What has it.
    pub body: Box<Node>,
}

/// Empty room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    /// In heights of a small letter.
    pub width: f64,
}

/// Something nobody here can draw; it is reported like a letter no font has.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Lost {
    /// What it was called.
    pub name: String,
}

/// One part of a formula.
#[derive(Debug, Clone, PartialEq)]
pub enum Node {
    /// Letters, figures or one sign.
    Sym(Sym),
    /// One after the other.
    Row(Row),
    /// One above the other.
    Frac(Frac),
    /// A root.
    Root(Root),
    /// Small letters behind something.
    Script(Script),
    /// A large operator.
    Big(Big),
    /// Something small below or above.
    Stack(Stack),
    /// An arrow.
    Arrow(Arrow),
    /// Brackets.
    Fence(Fence),
    /// A matrix or a system.
    Grid(Grid),
    /// Something with a mark.
    Mark(Mark),
    /// Empty room.
    Gap(Gap),
    /// Something nobody here can draw.
    Lost(Lost),
}

impl From<Sym> for Node {
    fn from(sym: Sym) -> Self {
        Self::Sym(sym)
    }
}

impl From<Row> for Node {
    fn from(row: Row) -> Self {
        Self::Row(row)
    }
}

impl Node {
    /// The parts right below this one.
    fn children(&self) -> Vec<&Node> {
        let mut out: Vec<&Node> = Vec::new();
        match self {
            Self::Sym(_) | Self::Gap(_) | Self::Lost(_) => {}
            Self::Row(row) => out.extend(&row.items),
            Self::Frac(frac) => out.extend([&*frac.top, &*frac.bottom]),
            Self::Root(root) => {
                out.push(&root.body);
                out.extend(root.degree.as_deref());
            }
            Self::Script(Script { base, sub: first, sup: second }) | Self::Stack(Stack { base, below: first, above: second }) => {
                out.push(base);
                out.extend([first, second].into_iter().flatten().map(|part| &**part));
            }
            Self::Big(Big { sub: first, sup: second, .. }) | Self::Arrow(Arrow { below: first, above: second, .. }) => {
                out.extend([first, second].into_iter().flatten().map(|part| &**part));
            }
            Self::Fence(fence) => out.push(&fence.body),
            Self::Grid(grid) => out.extend(grid.rows.iter().flatten()),
            Self::Mark(mark) => out.push(&mark.body),
        }
        out
    }

    fn into_children(self, out: &mut Vec<Node>) {
        match self {
            Self::Sym(_) | Self::Gap(_) | Self::Lost(_) => {}
            Self::Row(row) => out.extend(row.items),
            Self::Frac(frac) => out.extend([*frac.top, *frac.bottom]),
            Self::Root(root) => {
                out.push(*root.body);
                out.extend(root.degree.map(|part| *part));
            }
            Self::Script(Script { base, sub: first, sup: second }) | Self::Stack(Stack { base, below: first, above: second }) => {
                out.push(*base);
                out.extend([first, second].into_iter().flatten().map(|part| *part));
            }
            Self::Big(Big { sub: first, sup: second, .. }) | Self::Arrow(Arrow { below: first, above: second, .. }) => {
                out.extend([first, second].into_iter().flatten().map(|part| *part));
            }
            Self::Fence(fence) => out.push(*fence.body),
            Self::Grid(grid) => out.extend(grid.rows.into_iter().flatten()),
            Self::Mark(mark) => out.push(*mark.body),
        }
    }
}

/// Whether the tree of a row, the row counted, is at most [`MAX_HEIGHT`] parts high.
pub(crate) fn is_low(row: &Row) -> bool {
    let mut level: Vec<&Node> = row.items.iter().collect();
    for _ in 1..MAX_HEIGHT {
        if level.is_empty() {
            return true;
        }
        level = level.into_iter().flat_map(Node::children).collect();
    }
    level.is_empty()
}

/// Drops a tree that may be too high for the stack.
pub(crate) fn take_down(row: Row) {
    let mut left = row.items;
    while let Some(node) = left.pop() {
        node.into_children(&mut left);
    }
}

/// Where a formula stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Place {
    /// Among words.
    #[default]
    Line,
    /// On a line of its own.
    Display,
}

/// A formula and the source it is edited as.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Formula {
    /// LaTeX.
    pub source: String,
    /// What is drawn.
    pub tree: Row,
    /// Where it stands.
    pub place: Place,
}

impl Formula {
    /// A formula that was not written as LaTeX.
    pub fn of(tree: Node, place: Place) -> Self {
        let tree = match tree {
            Node::Row(row) => row,
            other => Row { items: vec![other] },
        };
        Self { source: trim(&latex_row(&tree)).to_owned(), tree, place }
    }

    /// A line of text that says the same.
    pub fn text(&self) -> String {
        plain_row(&self.tree)
    }
}

/// The signs that are drawn large, with limits.
pub const BIG_SIGNS: &str = "∑∏∐⋃⋂∫∬∭∮⨁⨂";
const RELATIONS: &str = "=<>≤≥≠≈≡∼≅≃∝≪≫≺≻→←↔⇒⇐⇔↦⇄∈∉∋⊂⊃⊆⊇⊄⊅∣∥⊥:⟶⟹↑↓⇑⇓≜";
const OPERATIONS: &str = "+−-±∓×÷·⋅∙∗*∪∩∧∨⊕⊗⊙∖∘•";

/// A single character with the room it gets around itself.
pub fn sign(c: char) -> Sym {
    let kind = match c {
        '(' | '[' | '{' | '⟨' | '⌊' | '⌈' => SymKind::Open,
        ')' | ']' | '}' | '⟩' | '⌋' | '⌉' => SymKind::Close,
        ',' | ';' => SymKind::Punct,
        _ if RELATIONS.contains(c) => SymKind::Rel,
        _ if OPERATIONS.contains(c) => SymKind::Bin,
        _ => SymKind::Ord,
    };
    let shown = match c {
        '-' => '−',
        '*' => '∗',
        _ => c,
    };
    Sym::new(shown, kind)
}

/// Brackets one in the other; more is nothing anybody writes.
const MOST_FENCES: usize = 30;

/// A row that grows part by part.  What was in it stays as it would be in a row made at once.
#[derive(Debug, Default)]
pub(crate) struct RowBuilder {
    out: Vec<Node>,
    opened: Vec<usize>,
}

impl RowBuilder {
    pub(crate) fn push(&mut self, node: Node) {
        match node {
            Node::Row(row) => row.items.into_iter().for_each(|item| self.push_part(item)),
            other => self.push_part(other),
        }
    }

    pub(crate) fn extend(&mut self, nodes: impl IntoIterator<Item = Node>) {
        nodes.into_iter().for_each(|node| self.push(node));
    }

    fn push_part(&mut self, item: Node) {
        if let Node::Sym(sym) = &item {
            if sym.kind == SymKind::Open && "([{".contains(&sym.text) && self.opened.len() < MOST_FENCES {
                self.opened.push(self.out.len());
            } else if sym.kind == SymKind::Close && ")]}".contains(&sym.text) && self.close(&sym.text) {
                return;
            }
        }
        self.out.push(item);
    }

    fn close(&mut self, right: &str) -> bool {
        let Some(start) = self.opened.pop() else { return false };
        let body = joined(self.out.split_off(start + 1));
        let Some(Node::Sym(left)) = self.out.pop() else { return false };
        let body = Box::new(Node::Row(Row { items: body }));
        self.out.push(Node::Fence(Fence { left: left.text, right: right.to_owned(), body }));
        true
    }

    pub(crate) fn finish(self) -> Row {
        Row { items: joined(self.out) }
    }
}

fn joined(items: Vec<Node>) -> Vec<Node> {
    let mut out: Vec<Node> = Vec::with_capacity(items.len());
    for item in items {
        match (out.last_mut(), item) {
            (Some(Node::Sym(last)), Node::Sym(sym)) if sym.kind == SymKind::Ord && last.kind == SymKind::Ord => {
                last.text.push_str(&sym.text);
            }
            (_, item) => out.push(item),
        }
    }
    out
}

/// 2,5 is one number, f(2, 5) is not.
pub fn decimal_commas(mut items: Vec<Node>) -> Vec<Node> {
    let ends_in_digit = |node: &Node| matches!(node, Node::Sym(sym) if sym.text.chars().next_back().is_some_and(is_digit));
    for i in 1..items.len().saturating_sub(1) {
        let between = ends_in_digit(&items[i - 1]) && ends_in_digit(&items[i + 1]);
        if let Node::Sym(sym) = &mut items[i]
            && between
            && sym.is(",", SymKind::Punct)
        {
            sym.kind = SymKind::Ord;
        }
    }
    items
}

// -- a line of text --------------------------------------------------------------------- //

/// A line of text that says the same.
pub fn plain(node: &Node) -> String {
    match node {
        Node::Sym(sym) => plain_sym(sym),
        Node::Row(row) => plain_row(row),
        Node::Frac(frac) => [group(&frac.top), group(&frac.bottom)].join("/"),
        Node::Root(root) => {
            let degree = plain_option(root.degree.as_deref());
            degree + "√" + &group(&root.body)
        }
        Node::Script(script) => plain_script(script),
        Node::Big(big) => [&big.sign, &*scripts(big.sub.as_deref(), big.sup.as_deref()), " "].concat(),
        Node::Stack(stack) => {
            let base = plain(&stack.base);
            [trim_end(&base), &scripts(stack.below.as_deref(), stack.above.as_deref()), " "].concat()
        }
        Node::Arrow(arrow) => [" ", &arrow.sign, &scripts(arrow.below.as_deref(), arrow.above.as_deref()), " "].concat(),
        Node::Fence(fence) => [&fence.left, &*plain(&fence.body), &fence.right].concat(),
        Node::Grid(grid) => plain_grid(grid),
        Node::Mark(mark) => plain(&mark.body),
        Node::Gap(_) => " ".to_owned(),
        Node::Lost(lost) => lost.name.clone(),
    }
}

fn plain_option(node: Option<&Node>) -> String {
    node.map(plain).unwrap_or_default()
}

fn plain_sym(sym: &Sym) -> String {
    let (before, after) = match sym.kind {
        SymKind::Rel | SymKind::Bin => (" ", " "),
        SymKind::Punct | SymKind::Func => ("", " "),
        SymKind::Ord | SymKind::Open | SymKind::Close | SymKind::Text => ("", ""),
    };
    [before, &sym.text, after].concat()
}

pub(crate) fn plain_row(row: &Row) -> String {
    let whole: String = row.items.iter().map(plain).collect();
    let mut out = String::with_capacity(whole.len());
    for c in trim(&whole).chars() {
        if c != ' ' || !out.ends_with(' ') {
            out.push(c);
        }
    }
    out
}

fn plain_script(script: &Script) -> String {
    let space = match &*script.base {
        Node::Sym(sym) if sym.kind == SymKind::Func => " ",
        _ => "",
    };
    let base = plain(&script.base);
    [trim_end(&base), &scripts(script.sub.as_deref(), script.sup.as_deref()), space].concat()
}

fn plain_grid(grid: &Grid) -> String {
    let rows: Vec<String> =
        grid.rows.iter().map(|row| trim(&row.iter().map(plain).collect::<Vec<_>>().join(" ")).to_owned()).collect();
    rows.join("; ")
}

fn group(node: &Node) -> String {
    let text = plain(node);
    let inside = text.strip_prefix('(').and_then(|rest| rest.strip_suffix(')'));
    let single = text.chars().all(|c| is_word(c) || matches!(c, '.' | ',' | '√'));
    if single || inside.is_some_and(|inside| !inside.contains(['(', ')'])) { text } else { ["(", &text, ")"].concat() }
}

fn scripts(sub: Option<&Node>, sup: Option<&Node>) -> String {
    let mut out = String::new();
    for (mark, part) in [('_', sub), ('^', sup)] {
        if let Some(part) = part {
            out.push(mark);
            out.push_str(&group(part));
        }
    }
    out
}

// -- LaTeX -------------------------------------------------------------------------------- //

fn named(c: char) -> Option<&'static str> {
    Some(match c {
        'α' => "alpha",
        'β' => "beta",
        'γ' => "gamma",
        'δ' => "delta",
        'ε' => "varepsilon",
        'ζ' => "zeta",
        'η' => "eta",
        'θ' => "theta",
        'ι' => "iota",
        'κ' => "kappa",
        'λ' => "lambda",
        'μ' => "mu",
        'ν' => "nu",
        'ξ' => "xi",
        'π' => "pi",
        'ρ' => "rho",
        'σ' => "sigma",
        'τ' => "tau",
        'υ' => "upsilon",
        'φ' => "varphi",
        'χ' => "chi",
        'ψ' => "psi",
        'ω' => "omega",
        'Γ' => "Gamma",
        'Δ' => "Delta",
        'Θ' => "Theta",
        'Λ' => "Lambda",
        'Ξ' => "Xi",
        'Π' => "Pi",
        'Σ' => "Sigma",
        'Φ' => "Phi",
        'Ψ' => "Psi",
        'Ω' => "Omega",
        '≤' => "le",
        '≥' => "ge",
        '≠' => "ne",
        '≈' => "approx",
        '→' => "to",
        '⇒' => "Rightarrow",
        '∞' => "infty",
        '∂' => "partial",
        '∇' => "nabla",
        '±' => "pm",
        '×' => "times",
        '·' => "cdot",
        '∈' => "in",
        '∣' => "mid",
        _ => return None,
    })
}

const GAPS: [(f64, &str); 8] = [
    (0.0, "\\!"),
    (0.25, "\\,"),
    (0.35, "\\:"),
    (0.4, "\\;"),
    (0.5, "\\ "),
    (0.7, "\\enspace "),
    (1.4, "\\quad "),
    (2.8, "\\qquad "),
];

fn big_name(sign: &str) -> Option<&'static str> {
    Some(match sign {
        "∑" => "sum",
        "∏" => "prod",
        "∫" => "int",
        "∬" => "iint",
        "∭" => "iiint",
        "∮" => "oint",
        "⋃" => "bigcup",
        "⋂" => "bigcap",
        "∐" => "coprod",
        "⨁" => "bigoplus",
        "⨂" => "bigotimes",
        _ => return None,
    })
}

pub(crate) fn is_function(name: &str) -> bool {
    matches!(
        name,
        "sin"
            | "cos"
            | "tan"
            | "tg"
            | "ctg"
            | "cot"
            | "sec"
            | "csc"
            | "cosec"
            | "arcsin"
            | "arccos"
            | "arctan"
            | "arctg"
            | "arcctg"
            | "arccot"
            | "sinh"
            | "cosh"
            | "tanh"
            | "coth"
            | "sh"
            | "ch"
            | "th"
            | "cth"
            | "ln"
            | "lg"
            | "log"
            | "exp"
            | "det"
            | "dim"
            | "ker"
            | "deg"
            | "gcd"
            | "hom"
            | "arg"
            | "rank"
            | "rang"
            | "sgn"
            | "sign"
            | "const"
            | "div"
            | "rot"
            | "grad"
            | "Re"
            | "Im"
    )
}

pub(crate) fn is_limit_function(name: &str) -> bool {
    matches!(name, "lim" | "max" | "min" | "sup" | "inf" | "limsup" | "liminf" | "argmax" | "argmin")
}

/// Whether a text ends in a command of letters, which the next letter would become a part of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ending {
    Other,
    Backslash,
    Command,
    /// Python's `$` also matches before a line feed at the end.
    CommandAndFeed,
}

impl Ending {
    fn of(text: &str) -> Self {
        // only the letters at the end and the sign before them matter
        let line = text.strip_suffix('\n').unwrap_or(text);
        let letters = line.trim_end_matches(|c: char| c.is_ascii_alphabetic()).len();
        line[..letters].chars().next_back().into_iter().chain(text[letters..].chars()).fold(Self::Other, Self::after)
    }

    fn after(self, c: char) -> Self {
        match (self, c) {
            (_, '\\') => Self::Backslash,
            (Self::Backslash | Self::Command, 'a'..='z' | 'A'..='Z') => Self::Command,
            (Self::Command, '\n') => Self::CommandAndFeed,
            _ => Self::Other,
        }
    }

    fn is_command(self) -> bool {
        matches!(self, Self::Command | Self::CommandAndFeed)
    }
}

/// The LaTeX a tree is edited as.
pub fn latex(node: &Node) -> String {
    match node {
        Node::Sym(sym) => latex_sym(sym),
        Node::Row(row) => latex_row(row),
        Node::Frac(frac) => latex_frac(frac),
        Node::Root(root) => {
            let degree = latex_in("[", root.degree.as_deref(), "]");
            ["\\sqrt", &degree, "{", &latex(&root.body), "}"].concat()
        }
        Node::Script(script) => latex_script(script),
        Node::Big(big) => latex_big(big),
        Node::Stack(stack) => latex_stack(stack),
        Node::Arrow(arrow) => latex_arrow(arrow),
        Node::Fence(fence) => latex_fence(fence),
        Node::Grid(grid) => {
            let name = match &*grid.align {
                [Align::Right, Align::Left] => "aligned",
                [Align::Center] => "matrix",
                _ => "array",
            };
            latex_grid(grid, name)
        }
        Node::Mark(mark) => latex_mark(mark),
        Node::Gap(gap) => latex_gap(*gap).to_owned(),
        Node::Lost(lost) => lost.name.clone(),
    }
}

fn latex_in(left: &str, node: Option<&Node>, right: &str) -> String {
    node.map(|node| [left, &latex(node), right].concat()).unwrap_or_default()
}

fn latex_row(row: &Row) -> String {
    let mut out = String::new();
    let mut after_comma = false;
    for item in &row.items {
        let part = latex(item);
        let first = part.chars().next();
        let letter = first.is_some_and(|c| c.is_ascii_alphabetic());
        if (letter && Ending::of(&out).is_command()) || (after_comma && first.is_some_and(is_digit)) {
            out.push(' ');
        }
        out.push_str(&part);
        after_comma = matches!(item, Node::Sym(sym) if sym.is(",", SymKind::Punct));
    }
    out
}

fn latex_frac(frac: &Frac) -> String {
    let (top, bottom) = (latex(&frac.top), latex(&frac.bottom));
    if frac.bar {
        ["\\frac{", &top, "}{", &bottom, "}"].concat()
    } else {
        ["\\begin{matrix}", &top, " \\\\ ", &bottom, "\\end{matrix}"].concat()
    }
}

fn latex_script(script: &Script) -> String {
    let base = latex(&script.base);
    let base = trim(&base);
    let command = base.strip_prefix('\\').is_some_and(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic()));
    let simple = matches!(&*script.base, Node::Fence(_) | Node::Mark(_)) || base.chars().nth(1).is_none() || command;
    let (left, right) = if simple { ("", "") } else { ("{", "}") };
    [left, base, right, &latex_scripts(script.sub.as_deref(), script.sup.as_deref())].concat()
}

fn latex_scripts(sub: Option<&Node>, sup: Option<&Node>) -> String {
    latex_in("_{", sub, "}") + &latex_in("^{", sup, "}")
}

fn latex_big(big: &Big) -> String {
    let name = big_name(&big.sign).map_or_else(|| big.sign.clone(), |name| format!("\\{name}"));
    let limits = match big.limits {
        Limits::Auto => "",
        Limits::Above => "\\limits",
        Limits::Behind => "\\nolimits",
    };
    [&name, limits, &latex_scripts(big.sub.as_deref(), big.sup.as_deref()), " "].concat()
}

fn latex_stack(stack: &Stack) -> String {
    let base = latex(&stack.base);
    match &*stack.base {
        Node::Sym(sym) if is_limit_function(&sym.text) && stack.above.is_none() => {
            [trim_end(&base), &latex_scripts(stack.below.as_deref(), None), " "].concat()
        }
        Node::Mark(Mark { kind: MarkKind::Overbrace | MarkKind::Underbrace, .. }) => {
            base + &latex_scripts(stack.below.as_deref(), stack.above.as_deref())
        }
        _ => {
            let above = latex_in("\\overset{", stack.above.as_deref(), "}");
            let below = latex_in("\\underset{", stack.below.as_deref(), "}");
            let with_above = if stack.above.is_some() { [&above, "{", &base, "}"].concat() } else { base };
            if stack.below.is_some() { [&below, "{", &with_above, "}"].concat() } else { with_above }
        }
    }
}

fn latex_arrow(arrow: &Arrow) -> String {
    let name = match &*arrow.sign {
        "←" => "xleftarrow",
        "⇒" => "xRightarrow",
        "⇄" => "xrightleftarrows",
        "↔" => "xleftrightarrow",
        "⇔" => "xLeftrightarrow",
        _ => "xrightarrow",
    };
    let below = latex_in("[", arrow.below.as_deref(), "]");
    let above = arrow.above.as_deref().map(latex).unwrap_or_default();
    ["\\", name, &below, "{", &above, "}"].concat()
}

fn latex_mark(mark: &Mark) -> String {
    let body = latex(&mark.body);
    let long = body.chars().nth(1).is_some();
    let name = if mark.kind == MarkKind::Vec && long { "overrightarrow" } else { mark.kind.command() };
    ["\\", name, "{", &body, "}"].concat()
}

fn latex_gap(gap: Gap) -> &'static str {
    let mut best = GAPS[0];
    for candidate in GAPS {
        if (candidate.0 - gap.width).abs() < (best.0 - gap.width).abs() {
            best = candidate;
        }
    }
    best.1
}

fn latex_sym(sym: &Sym) -> String {
    match sym.kind {
        SymKind::Text => ["\\text{", &without_marks(&sym.text), "}"].concat(),
        SymKind::Func => {
            // tan and cot would be read as tg and ctg
            let known = is_function(&sym.text) || is_limit_function(&sym.text);
            let kept = known && !matches!(&*sym.text, "tan" | "cot");
            if kept { ["\\", &sym.text, " "].concat() } else { ["\\operatorname{", &sym.text, "}"].concat() }
        }
        _ => latex_letters(&sym.text),
    }
}

/// Without what LaTeX would read as more than a letter.
pub(crate) fn without_marks(text: &str) -> String {
    text.chars().filter(|c| !matches!(c, '{' | '}' | '$' | '\\')).collect()
}

fn latex_letters(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut ending = Ending::Other;
    for c in text.chars() {
        let mut one = [0; 4];
        let (slash, part): (&str, &str) = match c {
            '−' => ("", "-"),
            '∗' => ("", "*"),
            '{' => ("", "\\{"),
            '}' => ("", "\\}"),
            '%' => ("", "\\%"),
            '$' => ("", ""),
            '\\' => ("", "\\backslash"),
            '_' => ("", "\\_"),
            '&' => ("", "\\&"),
            '#' => ("", "\\#"),
            _ => match named(c) {
                Some(name) => ("\\", name),
                None => ("", c.encode_utf8(&mut one)),
            },
        };
        if ending.is_command() && slash.is_empty() && part.chars().next().is_some_and(is_letter) {
            out.push(' ');
            ending = Ending::Other;
        }
        out.push_str(slash);
        out.push_str(part);
        ending = slash.chars().chain(part.chars()).fold(ending, Ending::after);
    }
    out
}

fn latex_fence(fence: &Fence) -> String {
    let only = match &*fence.body {
        Node::Row(Row { items }) if items.len() == 1 => &items[0],
        body => body,
    };
    let both = [&*fence.left, &*fence.right].concat();
    match only {
        Node::Frac(frac) if !frac.bar && both == "()" => {
            return ["\\binom{", &latex(&frac.top), "}{", &latex(&frac.bottom), "}"].concat();
        }
        Node::Grid(grid) if grid.align == [if both == "{" { Align::Left } else { Align::Center }] => {
            let name = match &*both {
                "()" => Some("pmatrix"),
                "[]" => Some("bmatrix"),
                "||" => Some("vmatrix"),
                "‖‖" => Some("Vmatrix"),
                "{}" => Some("Bmatrix"),
                "{" => Some("cases"),
                _ => None,
            };
            if let Some(name) = name {
                return latex_grid(grid, name);
            }
        }
        _ => {}
    }
    let round_or_square = |text: &str, signs: &str| !text.is_empty() && signs.contains(text);
    let body = latex(&fence.body);
    if round_or_square(&fence.left, "([") && round_or_square(&fence.right, ")]") {
        return [&fence.left, &*body, &fence.right].concat();
    }
    ["\\left", delimiter(&fence.left), &body, "\\right", delimiter(&fence.right)].concat()
}

fn delimiter(sign: &str) -> &str {
    match sign {
        "" => ".",
        "{" => "\\{",
        "}" => "\\}",
        "‖" => "\\|",
        "⟨" => "\\langle ",
        "⟩" => "\\rangle ",
        "⌊" => "\\lfloor ",
        "⌋" => "\\rfloor ",
        "⌈" => "\\lceil ",
        "⌉" => "\\rceil ",
        other => other,
    }
}

fn latex_grid(grid: &Grid, name: &str) -> String {
    let columns = grid.columns();
    let rows: Vec<String> = grid
        .rows
        .iter()
        .map(|row| {
            let mut cells: Vec<String> = row.iter().map(latex).collect();
            cells.resize(columns, String::new());
            cells.join(" & ")
        })
        .collect();
    let mut out = format!("\\begin{{{name}}}");
    if name == "array" {
        // the alignments are written nine times over at most
        let letters = grid.align.iter().cycle().take(9 * grid.align.len()).take(columns.max(1)).map(|align| match align {
            Align::Left => 'l',
            Align::Center => 'c',
            Align::Right => 'r',
        });
        out.push('{');
        out.extend(letters);
        out.push('}');
    }
    out + &rows.join(" \\\\ ") + &format!("\\end{{{name}}}")
}
