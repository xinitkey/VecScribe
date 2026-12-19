//! LaTeX formulas -> a tree: what notes use, not the whole language.
//!
//! An unknown command is never dropped in silence: it stays in the tree as lost and is reported.
//! Nothing here fails: a formula is laid out while it is typed.

use crate::chars::{beginning, is_digit, is_letter, is_space, trim};
use crate::formula::{
    Arrow, Big, Fence, Formula, Frac, FracSize, Gap, Grid, Limits, Lost, Mark, MarkKind, Node, Place, Root, Row, RowBuilder,
    Script, Stack, Sym, SymKind, is_function, is_limit_function, is_low, plain_row, sign, take_down,
};
use crate::model::Align;

/// Rows one in the other; deeper than anybody writes.
const MAX_DEPTH: usize = 40;
/// Commands that wait for the argument of another; as many as Python can.
const MAX_WAITING: usize = 330;
/// Cells of a matrix, empty ones too; Python runs out of memory not far above.
const MAX_CELLS: usize = 10_000_000;
/// Letters of a formula that is too deep which are shown in its place.
const SHOWN: usize = 40;

/// Reads a formula.
pub fn parse_latex(source: &str, place: Place) -> Formula {
    let text = trim(source);
    let tree = Parser::new(text).whole();
    if is_low(&tree) {
        return Formula { source: text.to_owned(), tree, place };
    }
    take_down(tree);
    let lost = Node::Lost(Lost { name: beginning(text, SHOWN).to_owned() });
    Formula { source: text.to_owned(), tree: Row { items: vec![lost] }, place }
}

fn tokens(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let length = if first == '\\' {
            let name = rest[1..].find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len() - 1);
            match rest[1 + name..].chars().next() {
                Some('*') if name > 0 => name + 2,
                Some(c) if name == 0 => 1 + c.len_utf8(),
                _ => 1 + name,
            }
        } else if is_space(first) {
            rest.find(|c| !is_space(c)).unwrap_or(rest.len())
        } else {
            first.len_utf8()
        };
        let (token, after) = rest.split_at(length);
        out.push(token);
        rest = after;
    }
    out
}

fn is_blank(token: &str) -> bool {
    !token.is_empty() && token.chars().all(is_space)
}

fn is_figure(token: &str) -> bool {
    !token.is_empty() && token.chars().all(is_digit)
}

fn is_russian(token: &str) -> bool {
    token.starts_with(|c: char| matches!(c, 'А'..='я' | 'Ё' | 'ё'))
}

fn named_sign(name: &str) -> Option<&'static str> {
    Some(match name {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" | "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" | "vartheta" => "θ",
        "iota" => "ι",
        "kappa" | "varkappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "omicron" => "o",
        "pi" | "varpi" => "π",
        "rho" | "varrho" => "ρ",
        "sigma" | "varsigma" => "σ",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" | "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "forall" => "∀",
        "exists" => "∃",
        "nexists" => "∄",
        "emptyset" | "varnothing" => "∅",
        "degree" => "°",
        "angle" => "∠",
        "triangle" => "∆",
        "hbar" => "ℏ",
        "ell" => "ℓ",
        "ldots" | "dots" | "dotsc" => "...",
        "cdots" | "dotsb" => "⋯",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "prime" => "′",
        "neg" | "lnot" => "¬",
        "backslash" => "\\",
        "leq" | "le" | "leqslant" => "≤",
        "geq" | "ge" | "geqslant" => "≥",
        "neq" | "ne" => "≠",
        "approx" => "≈",
        "equiv" => "≡",
        "sim" => "∼",
        "simeq" | "cong" => "≅",
        "propto" => "∝",
        "ll" => "≪",
        "gg" => "≫",
        "to" | "rightarrow" | "longrightarrow" => "→",
        "leftarrow" | "gets" | "longleftarrow" => "←",
        "leftrightarrow" => "↔",
        "Rightarrow" | "implies" | "Longrightarrow" => "⇒",
        "Leftarrow" => "⇐",
        "Leftrightarrow" | "iff" | "Longleftrightarrow" => "⇔",
        "mapsto" => "↦",
        "uparrow" => "↑",
        "downarrow" => "↓",
        "in" => "∈",
        "notin" => "∉",
        "ni" => "∋",
        "subset" => "⊂",
        "supset" => "⊃",
        "subseteq" => "⊆",
        "supseteq" => "⊇",
        "mid" => "∣",
        "parallel" => "∥",
        "perp" => "⊥",
        "colon" => ":",
        "therefore" => "∴",
        "because" => "∵",
        "cdot" => "·",
        "times" => "×",
        "div" => "÷",
        "pm" => "±",
        "mp" => "∓",
        "ast" => "∗",
        "cup" => "∪",
        "cap" => "∩",
        "wedge" | "land" => "∧",
        "vee" | "lor" => "∨",
        "oplus" => "⊕",
        "otimes" => "⊗",
        "setminus" => "∖",
        "bullet" => "•",
        "circ" => "∘",
        "rightleftarrows" | "rightleftharpoons" => "⇄",
        "langle" => "⟨",
        "rangle" => "⟩",
        "lfloor" => "⌊",
        "rfloor" => "⌋",
        "lceil" => "⌈",
        "rceil" => "⌉",
        "lbrace" => "{",
        "rbrace" => "}",
        "lbrack" => "[",
        "rbrack" => "]",
        "vert" | "lvert" | "rvert" => "|",
        "Vert" | "lVert" | "rVert" => "‖",
        "euro" => "€",
        _ => return None,
    })
}

fn named_big(name: &str) -> Option<&'static str> {
    Some(match name {
        "sum" => "∑",
        "prod" => "∏",
        "coprod" => "∐",
        "bigcup" => "⋃",
        "bigcap" => "⋂",
        "int" => "∫",
        "iint" => "∬",
        "iiint" => "∭",
        "oint" => "∮",
        "bigoplus" => "⨁",
        "bigotimes" => "⨂",
        _ => return None,
    })
}

fn named_gap(name: &str) -> Option<f64> {
    Some(match name {
        "," | "thinspace" => 0.25,
        ":" => 0.35,
        ";" => 0.4,
        "!" => 0.0,
        " " => 0.5,
        "quad" => 1.4,
        "qquad" => 2.8,
        "enspace" => 0.7,
        _ => return None,
    })
}

fn named_arrow(name: &str) -> Option<&'static str> {
    Some(match name {
        "xrightarrow" => "→",
        "xleftarrow" => "←",
        "xRightarrow" => "⇒",
        "xrightleftarrows" => "⇄",
        "xleftrightarrow" => "↔",
        "xLeftrightarrow" => "⇔",
        _ => return None,
    })
}

/// Commands whose argument is taken as words.
fn is_text(name: &str) -> bool {
    matches!(name, "text" | "textrm" | "textit" | "textbf" | "textup" | "textnormal" | "mbox" | "hbox" | "mathrm" | "mathop")
}

/// Commands that only change how their argument looks.
fn is_style(name: &str) -> bool {
    matches!(
        name,
        "mathbf"
            | "mathit"
            | "mathsf"
            | "mathtt"
            | "mathcal"
            | "mathfrak"
            | "mathscr"
            | "boldsymbol"
            | "bm"
            | "mathnormal"
            | "mathstrut"
            | "mathbin"
            | "mathrel"
            | "mathord"
            | "mathinner"
            | "mathopen"
            | "mathclose"
    )
}

fn is_ignored(name: &str) -> bool {
    matches!(
        name,
        "displaystyle"
            | "textstyle"
            | "scriptstyle"
            | "scriptscriptstyle"
            | "limits"
            | "nolimits"
            | "big"
            | "Big"
            | "bigg"
            | "Bigg"
            | "bigl"
            | "bigr"
            | "Bigl"
            | "Bigr"
            | "biggl"
            | "biggr"
            | "Biggl"
            | "Biggr"
            | "nonumber"
            | "notag"
            | "rm"
            | "bf"
            | "it"
            | "left"
            | "right"
            | "middle"
            | "hline"
            | "centering"
            | "strut"
            | "allowbreak"
            | "nobreak"
            | "noindent"
    )
}

/// A command that waits for its argument, with the arguments it already has.
#[derive(Debug)]
enum Waiting {
    Mark(MarkKind),
    Style,
    Not,
    FracTop(FracSize),
    FracBottom(FracSize, Row),
    BinomTop,
    BinomBottom(Row),
    Root(Option<Row>),
    Small(Over),
    Base(Over, Row),
    Arrow(&'static str, Option<Row>),
}

/// Where the small argument of a command stands.
#[derive(Debug, Clone, Copy)]
enum Over {
    Above,
    Below,
}

/// What a token or an argument leads to.
#[derive(Debug)]
enum Step {
    Done(Option<Node>),
    Wants(Waiting),
}

impl Step {
    fn made(node: impl Into<Node>) -> Self {
        Self::Done(Some(node.into()))
    }
}

/// An argument, or what `\not` stands before.
#[derive(Debug)]
enum Given {
    Braces(Row),
    Atom(Option<Node>),
}

impl Given {
    fn into_row(self) -> Row {
        match self {
            Self::Braces(row) => row,
            Self::Atom(atom) => atom.into_iter().collect(),
        }
    }

    fn into_atom(self) -> Option<Node> {
        match self {
            Self::Braces(row) => Some(row.single()),
            Self::Atom(atom) => atom,
        }
    }
}

fn boxed(row: Row) -> Box<Node> {
    Box::new(Node::Row(row))
}

/// What a command becomes with its next argument.
fn fed(waiting: Waiting, given: Given) -> Step {
    match waiting {
        Waiting::Mark(kind) => Step::Done(Some(Node::Mark(Mark { kind, body: boxed(given.into_row()) }))),
        Waiting::Style => Step::Done(Some(given.into_row().single())),
        Waiting::Not => Step::Done(Some(negated(given.into_atom()))),
        Waiting::FracTop(size) => Step::Wants(Waiting::FracBottom(size, given.into_row())),
        Waiting::FracBottom(size, top) => {
            let bottom = boxed(given.into_row());
            Step::Done(Some(Node::Frac(Frac { top: boxed(top), bottom, bar: true, size })))
        }
        Waiting::BinomTop => Step::Wants(Waiting::BinomBottom(given.into_row())),
        Waiting::BinomBottom(top) => {
            let bottom = boxed(given.into_row());
            let body = Box::new(Node::Frac(Frac { top: boxed(top), bottom, bar: false, size: FracSize::Auto }));
            Step::Done(Some(Node::Fence(Fence { left: "(".into(), right: ")".into(), body })))
        }
        Waiting::Root(degree) => Step::Done(Some(Node::Root(Root { body: boxed(given.into_row()), degree: degree.map(boxed) }))),
        Waiting::Small(over) => Step::Wants(Waiting::Base(over, given.into_row())),
        Waiting::Base(over, small) => {
            let (below, above) = match over {
                Over::Below => (Some(boxed(small)), None),
                Over::Above => (None, Some(boxed(small))),
            };
            Step::Done(Some(Node::Stack(Stack { base: boxed(given.into_row()), below, above })))
        }
        Waiting::Arrow(sign, below) => {
            let above = Some(boxed(given.into_row()));
            Step::Done(Some(Node::Arrow(Arrow { sign: sign.into(), below: below.map(boxed), above })))
        }
    }
}

fn negated(what: Option<Node>) -> Node {
    let other = match &what {
        Some(Node::Sym(sym)) => match &*sym.text {
            "=" => Some('≠'),
            "∈" => Some('∉'),
            "∃" => Some('∄'),
            "⊂" => Some('⊄'),
            _ => None,
        },
        _ => None,
    };
    match other {
        Some(other) => sign(other).into(),
        None => {
            let body = Box::new(what.unwrap_or_else(|| Row::default().into()));
            Node::Mark(Mark { kind: MarkKind::Cancel, body })
        }
    }
}

struct Parser<'s> {
    tokens: Vec<&'s str>,
    i: usize,
    depth: usize,
    waiting: usize,
}

impl<'s> Parser<'s> {
    fn new(text: &'s str) -> Self {
        Self { tokens: tokens(text), i: 0, depth: 0, waiting: 0 }
    }

    fn whole(&mut self) -> Row {
        let mut lines: Vec<Vec<RowBuilder>> = vec![vec![RowBuilder::default()]];
        while self.i < self.tokens.len() {
            let items = self.row(&["&", "\\\\", "}"]).items;
            if let Some(cell) = lines.last_mut().and_then(|line| line.last_mut()) {
                cell.extend(items);
            }
            match self.next() {
                "&" => {
                    if let Some(line) = lines.last_mut() {
                        line.push(RowBuilder::default());
                    }
                }
                "\\\\" => lines.push(vec![RowBuilder::default()]),
                _ => {}
            }
        }
        let mut lines: Vec<Vec<Row>> = lines.into_iter().map(|line| line.into_iter().map(RowBuilder::finish).collect()).collect();
        match &mut *lines {
            [line] if line.len() == 1 => line.pop().unwrap_or_default(),
            _ => Row { items: vec![grid(lines, &[Align::Right, Align::Left], "aligned")] },
        }
    }

    // -- tokens ---------------------------------------------------------------------- //

    fn peek(&self) -> &'s str {
        self.tokens.get(self.i).copied().unwrap_or("")
    }

    fn next(&mut self) -> &'s str {
        let token = self.peek();
        self.i += 1;
        token
    }

    fn skip_spaces(&mut self) {
        while is_blank(self.peek()) {
            self.i += 1;
        }
    }

    /// The characters of {...} as they are.
    fn raw_group(&mut self) -> String {
        self.skip_spaces();
        if self.peek() != "{" {
            return self.next().to_owned();
        }
        self.i += 1;
        let mut out = String::new();
        let mut level = 1;
        while self.i < self.tokens.len() {
            let token = self.next();
            match token {
                "{" => level += 1,
                "}" => level -= 1,
                _ => {}
            }
            if level == 0 {
                break;
            }
            out.push_str(token);
        }
        out
    }

    fn option(&mut self) -> Option<Row> {
        self.skip_spaces();
        if self.peek() != "[" {
            return None;
        }
        Some(self.group("]"))
    }

    /// From a bracket to the one that closes it.
    fn group(&mut self, closing: &str) -> Row {
        self.i += 1;
        let inside = self.row(&[closing]);
        self.i += 1;
        inside
    }

    fn argument(&mut self) -> Row {
        self.skip_spaces();
        if self.peek() == "{" { self.group("}") } else { self.atom().into_iter().collect() }
    }

    // -- rows ------------------------------------------------------------------------ //

    fn row(&mut self, until: &[&str]) -> Row {
        self.depth += 1;
        let mut items = RowBuilder::default();
        while self.depth < MAX_DEPTH && self.i < self.tokens.len() {
            let token = self.peek();
            if until.contains(&token) || token == "}" || token.starts_with("\\end") {
                break;
            }
            items.extend(self.scripted());
        }
        if self.depth >= MAX_DEPTH {
            self.i = self.tokens.len();
        }
        self.depth -= 1;
        items.finish()
    }

    fn scripted(&mut self) -> Option<Node> {
        let start = self.i;
        let atom = if matches!(self.peek(), "^" | "_") { None } else { self.atom() };
        if atom.is_none() && self.i > start {
            return None;
        }
        let mut sub: Option<RowBuilder> = None;
        let mut sup: Option<RowBuilder> = None;
        let mut limits = Limits::Auto;
        loop {
            let before = self.i;
            self.skip_spaces();
            match self.peek() {
                "\\limits" => {
                    limits = Limits::Above;
                    self.i += 1;
                }
                "\\nolimits" => {
                    limits = Limits::Behind;
                    self.i += 1;
                }
                mark @ ("^" | "_") => {
                    self.i += 1;
                    let part = self.argument();
                    let script = if mark == "^" { &mut sup } else { &mut sub };
                    script.get_or_insert_default().extend(part.items);
                }
                "'" => {
                    let mut primes = String::new();
                    while self.peek() == "'" {
                        primes.push('′');
                        self.i += 1;
                    }
                    sup.get_or_insert_default().push(Sym::new(primes, SymKind::Ord).into());
                }
                _ => {
                    self.i = before;
                    break;
                }
            }
        }
        with_scripts(atom, sub.map(RowBuilder::finish), sup.map(RowBuilder::finish), limits)
    }

    /// One part of a row.  Commands that wait for an argument are kept aside, not on the stack.
    fn atom(&mut self) -> Option<Node> {
        let mut waiting: Vec<Waiting> = Vec::new();
        let mut step = self.head();
        loop {
            step = match step {
                Step::Done(made) => match waiting.pop() {
                    None => return made,
                    Some(command) => {
                        self.waiting -= 1;
                        fed(command, Given::Atom(made))
                    }
                },
                Step::Wants(command) => {
                    self.skip_spaces();
                    if self.peek() == "{" {
                        let inside = self.group("}");
                        fed(command, Given::Braces(inside))
                    } else if self.waiting >= MAX_WAITING {
                        self.i = self.tokens.len();
                        fed(command, Given::Atom(None))
                    } else {
                        self.waiting += 1;
                        waiting.push(command);
                        self.head()
                    }
                }
            };
        }
    }

    fn head(&mut self) -> Step {
        let token = self.next();
        if is_blank(token) {
            // words that were not put into \text
            let before = self.i.checked_sub(2).and_then(|at| self.tokens.get(at));
            let words = is_russian(self.peek()) || before.is_some_and(|token| is_russian(token));
            return Step::Done(words.then_some(Node::Gap(Gap { width: 0.5 })));
        }
        if let Some(name) = token.strip_prefix('\\')
            && !name.is_empty()
        {
            return self.command(name.trim_end_matches('*'));
        }
        match token {
            "{" => {
                let inside = self.row(&["}"]);
                self.i += 1;
                return Step::Done(Some(inside.single()));
            }
            "~" => return Step::Done(Some(Node::Gap(Gap { width: 0.5 }))),
            "," if self.is_decimal_comma() => return Step::made(Sym::new(",", SymKind::Ord)),
            "}" | "&" | "$" => return Step::Done(None),
            _ => {}
        }
        Step::Done(token.chars().next().map(|c| sign(c).into()))
    }

    /// 2,5 is one number, f(2, 5) is not.
    fn is_decimal_comma(&self) -> bool {
        let before = self.i.checked_sub(2).and_then(|at| self.tokens.get(at));
        is_figure(self.peek()) && before.is_some_and(|token| is_figure(token))
    }

    // -- commands ---------------------------------------------------------------------- //

    fn command(&mut self, name: &str) -> Step {
        if let Some(text) = named_sign(name) {
            let mut letters = text.chars();
            return match (letters.next(), letters.next()) {
                (Some(only), None) => Step::made(sign(only)),
                _ => Step::made(Sym::new(text, SymKind::Ord)),
            };
        }
        if let Some(sign) = named_big(name) {
            let big = Big { sign: sign.into(), sub: None, sup: None, limits: Limits::Auto };
            return Step::Done(Some(Node::Big(big)));
        }
        if is_function(name) || is_limit_function(name) {
            let shown = match name {
                "tan" => "tg",
                "cot" => "ctg",
                _ => name,
            };
            return Step::made(Sym::new(shown, SymKind::Func));
        }
        if let Some(width) = named_gap(name) {
            return Step::Done(Some(Node::Gap(Gap { width })));
        }
        if let Some(kind) = MarkKind::of_command(name) {
            return Step::Wants(Waiting::Mark(kind));
        }
        if is_text(name) {
            return Step::made(Sym::new(self.raw_group().replace('~', " "), SymKind::Text));
        }
        if let Some(sign) = named_arrow(name) {
            return Step::Wants(Waiting::Arrow(sign, self.option()));
        }
        if is_style(name) {
            return Step::Wants(Waiting::Style);
        }
        self.structure(name)
    }

    /// The commands that are in none of the lists.
    fn structure(&mut self, name: &str) -> Step {
        match name {
            "operatorname" => Step::made(Sym::new(self.raw_group(), SymKind::Func)),
            "frac" => Step::Wants(Waiting::FracTop(FracSize::Auto)),
            "dfrac" | "cfrac" => Step::Wants(Waiting::FracTop(FracSize::Display)),
            "tfrac" => Step::Wants(Waiting::FracTop(FracSize::Text)),
            "binom" => Step::Wants(Waiting::BinomTop),
            "sqrt" => Step::Wants(Waiting::Root(self.option())),
            "overset" | "stackrel" => Step::Wants(Waiting::Small(Over::Above)),
            "underset" => Step::Wants(Waiting::Small(Over::Below)),
            "mathbb" => Step::made(Sym::new(blackboard(&self.raw_group()), SymKind::Ord)),
            "not" => Step::Wants(Waiting::Not),
            "left" => Step::Done(Some(self.left_right())),
            "begin" => {
                let name = self.raw_group();
                Step::Done(Some(self.environment(name.trim_end_matches('*'))))
            }
            "tag" => {
                let inside = self.raw_group();
                Step::made(Sym::new(format!("({inside})"), SymKind::Text))
            }
            "color" | "textcolor" | "phantom" | "hspace" | "vspace" | "label" => {
                self.raw_group();
                Step::Done(None)
            }
            "|" => Step::made(sign('‖')),
            _ if is_ignored(name) => Step::Done(None),
            _ => {
                let mut letters = name.chars();
                match (letters.next(), letters.next()) {
                    // \{ \% \& \_
                    (Some(only), None) if !is_letter(only) => Step::made(sign(only)),
                    _ => Step::Done(Some(Node::Lost(Lost { name: format!("\\{name}") }))),
                }
            }
        }
    }

    fn delimiter(&mut self) -> &'s str {
        self.skip_spaces();
        let token = self.next();
        match token.strip_prefix('\\') {
            None if token == "." => "",
            None => token,
            Some(name) => named_sign(name).unwrap_or(match name {
                "{" => "{",
                "}" => "}",
                "|" => "‖",
                _ => "",
            }),
        }
    }

    fn left_right(&mut self) -> Node {
        let left = self.delimiter().to_owned();
        let mut items = RowBuilder::default();
        let mut right = "";
        while self.i < self.tokens.len() {
            items.extend(self.row(&["\\right", "\\middle"]).items);
            match self.next() {
                "\\middle" => {
                    let sign = self.delimiter().replace('|', "∣");
                    items.push(Sym::new(sign, SymKind::Rel).into());
                }
                "\\right" => {
                    right = self.delimiter();
                    break;
                }
                token if token.starts_with("\\end") => {
                    self.i -= 1;
                    break;
                }
                _ => {}
            }
        }
        Node::Fence(Fence { left, right: right.to_owned(), body: boxed(items.finish()) })
    }

    fn environment(&mut self, name: &str) -> Node {
        let mut align = vec![Align::Center];
        match name {
            "array" | "tabular" => align = columns(&self.raw_group()),
            "alignedat" | "alignat" => {
                self.raw_group();
            }
            _ if name.ends_with("matrix") && self.peek() == "[" => {
                align = columns(&self.option().map(|row| plain_row(&row)).unwrap_or_default());
            }
            _ => {}
        }
        let rows = self.cells();
        let fenced = |left: &str, right: &str, rows, align: &[Align]| {
            Node::Fence(Fence { left: left.into(), right: right.into(), body: Box::new(grid(rows, align, name)) })
        };
        const PAIRS: [Align; 2] = [Align::Right, Align::Left];
        match name {
            "pmatrix" => fenced("(", ")", rows, &align),
            "bmatrix" => fenced("[", "]", rows, &align),
            "vmatrix" => fenced("|", "|", rows, &align),
            "Vmatrix" => fenced("‖", "‖", rows, &align),
            "Bmatrix" => fenced("{", "}", rows, &align),
            "cases" => fenced("{", "", rows, &[Align::Left]),
            "rcases" => fenced("", "}", rows, &[Align::Left]),
            "equation" | "math" | "displaymath" if rows.len() == 1 => {
                rows.into_iter().flatten().map(Node::Row).collect::<Row>().into()
            }
            "array" | "tabular" | "matrix" | "smallmatrix" => grid(rows, &align, name),
            "aligned" | "align" | "split" | "alignedat" | "alignat" | "eqnarray" | "equation" => grid(rows, &PAIRS, name),
            "gather" | "gathered" | "multline" => grid(rows, &[Align::Center], name),
            _ => {
                let lost = Node::Lost(Lost { name: format!("\\begin{{{name}}}") });
                Row { items: vec![lost, grid(rows, &[Align::Left], name)] }.into()
            }
        }
    }

    /// The cells of an environment up to its end.
    fn cells(&mut self) -> Vec<Vec<Row>> {
        let mut rows: Vec<Vec<Row>> = vec![Vec::new()];
        while self.i < self.tokens.len() {
            let cell = self.row(&["&", "\\\\"]);
            if let Some(row) = rows.last_mut() {
                row.push(cell);
            }
            match self.next() {
                "\\\\" => {
                    self.option();
                    rows.push(Vec::new());
                }
                token if token.starts_with("\\end") => {
                    self.raw_group();
                    break;
                }
                _ => {}
            }
        }
        while rows.len() > 1 && rows.last().is_some_and(|row| row.iter().all(|cell| cell.items.is_empty())) {
            rows.pop();
        }
        rows
    }
}

fn with_scripts(atom: Option<Node>, sub: Option<Row>, sup: Option<Row>, limits: Limits) -> Option<Node> {
    let sub = sub.map(boxed);
    if let Some(Node::Big(big)) = atom {
        return Some(Node::Big(Big { sign: big.sign, sub, sup: sup.map(boxed), limits }));
    }
    if sub.is_none() {
        match &sup {
            None => return atom,
            Some(Row { items }) if matches!(&**items, [Node::Sym(sym)] if *sym == sign('∘')) => {
                // 90^\circ
                let degree = Node::from(Sym::new("°", SymKind::Ord));
                return Some(Node::Row(atom.into_iter().chain([degree]).collect()));
            }
            Some(_) => {}
        }
    }
    let base = Box::new(atom.unwrap_or_else(|| Row::default().into()));
    let sup = sup.map(boxed);
    Some(match &*base {
        Node::Sym(sym) if is_limit_function(&sym.text) => Node::Stack(Stack { base, below: sub, above: sup }),
        Node::Mark(Mark { kind: MarkKind::Overbrace | MarkKind::Underbrace, .. }) => {
            Node::Stack(Stack { base, below: sub, above: sup })
        }
        _ => Node::Script(Script { base, sub, sup }),
    })
}

fn blackboard(letters: &str) -> String {
    let bold = |c| match c {
        'R' => 'ℝ',
        'N' => 'ℕ',
        'Z' => 'ℤ',
        'Q' => 'ℚ',
        'C' => 'ℂ',
        _ => c,
    };
    letters.chars().map(bold).collect()
}

fn columns(letters: &str) -> Vec<Align> {
    let found: Vec<Align> = letters
        .chars()
        .filter_map(|c| match c {
            'l' => Some(Align::Left),
            'c' => Some(Align::Center),
            'r' => Some(Align::Right),
            _ => None,
        })
        .collect();
    if found.is_empty() { vec![Align::Center] } else { found }
}

fn grid(rows: Vec<Vec<Row>>, align: &[Align], name: &str) -> Node {
    let grid =
        Grid { rows: rows.into_iter().map(|row| row.into_iter().map(Node::Row).collect()).collect(), align: align.to_vec() };
    if grid.columns().saturating_mul(grid.rows.len()) > MAX_CELLS {
        return Node::Lost(Lost { name: format!("\\begin{{{name}}}") });
    }
    Node::Grid(grid)
}
