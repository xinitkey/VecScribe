//! Markdown subset used in notes -> blocks.
//!
//! Headings, paragraphs, nested lists, task lists, quotes, fenced code, rules, tables, pictures,
//! fenced `qr` and `graph`; inline bold (drawn underlined), italic (wavy underline), strike, code,
//! links, `$math$`, and "-> text <-" / "-> text ->" for centre / right.

pub use crate::inline::parse_inline;

use crate::Lines;
use crate::chars::{after_word, decimal_value, is_decimal, is_space, skip_upto, trim, trim_end, trim_start, words};
use crate::error::DocumentError;
use crate::formula;
use crate::mathtext::math_spans;
use crate::model::{Align, Block, Figure, Kind, Span, Task};
use crate::picture::{fenced_align, fenced_picture, picture_line};
use crate::plain::split_alignment;
use crate::tables::{Room, table_at};

/// Lines of a formula.
const MAX_FORMULA: usize = 60;
/// The sizes a formula on a line of its own may have.
const SMALLEST: f64 = 0.5;
const LARGEST: f64 = 4.0;

/// Reads Markdown.
///
/// # Errors
///
/// [`DocumentError::TableLarge`] for tables nobody could draw.
pub fn parse_markdown(text: &str) -> Result<Vec<Block>, DocumentError> {
    parse_with_places(text).map(|(blocks, _)| blocks)
}

/// Reads Markdown and tells the lines every block comes from.
///
/// # Errors
///
/// As [`parse_markdown`].
pub fn parse_with_places(text: &str) -> Result<(Vec<Block>, Vec<Lines>), DocumentError> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n").replace('\t', "    ");
    Parser::new(&text).run()
}

// -- what a line is ----------------------------------------------------------------------- //

fn without_margin(line: &str) -> &str {
    skip_upto(line, 3, |c| c == ' ').1
}

fn heading(line: &str) -> Option<(usize, &str)> {
    let (level, rest) = skip_upto(without_margin(line), 6, |c| c == '#');
    if level == 0 || !rest.starts_with(is_space) {
        return None;
    }
    Some((level, trim_end(trim(rest).trim_end_matches('#'))))
}

fn is_rule(line: &str) -> bool {
    let line = without_margin(line);
    let Some(first) = line.chars().next().filter(|c| matches!(c, '-' | '*' | '_')) else { return false };
    line.chars().filter(|&c| c == first).count() >= 3 && line.chars().all(|c| c == first || is_space(c))
}

/// The marks that begin a fenced block.
fn fence(line: &str) -> Option<&str> {
    let line = without_margin(line);
    let after = line.trim_start_matches(line.chars().next().filter(|c| matches!(c, '`' | '~'))?);
    let marks = &line[..line.len() - after.len()];
    (marks.len() >= 3).then_some(marks)
}

/// A line of a list.
#[derive(Debug)]
struct Item<'t> {
    indent: usize,
    marker: &'t str,
    text: &'t str,
}

fn item(line: &str) -> Option<Item<'_>> {
    let (indent, rest) = skip_upto(line, usize::MAX, is_space);
    let (marker, after) = match rest.strip_prefix(['-', '*', '+']) {
        Some(after) => ("", after),
        None => {
            let (figures, after) = skip_upto(rest, 3, is_decimal);
            let after = after.strip_prefix(['.', ')']).filter(|_| figures > 0)?;
            (&rest[..rest.len() - after.len()], after)
        }
    };
    after.starts_with(is_space).then(|| Item { indent, marker, text: trim_start(after) })
}

fn task(text: &str) -> Option<(Task, &str)> {
    let rest = text.strip_prefix('[')?;
    let after = rest.strip_prefix([' ', 'x', 'X', 'х', 'Х'])?.strip_prefix(']')?;
    let task = if rest.starts_with(' ') { Task::Open } else { Task::Done };
    after.starts_with(is_space).then(|| (task, trim_start(after)))
}

/// How deep a quotation is, and what is quoted.
fn quote(line: &str) -> Option<(usize, &str)> {
    let mut rest = without_margin(line);
    let mut level = 0;
    while let Some(after) = rest.strip_prefix('>') {
        level += 1;
        rest = skip_upto(after, 1, is_space).1;
    }
    (level > 0).then_some((level, rest))
}

fn display(line: &str) -> Option<&str> {
    trim_start(line).strip_prefix("$$")
}

fn is_page_break(line: &str) -> bool {
    let line = trim(line);
    let comment = line.strip_prefix("<!--").and_then(|rest| rest.strip_suffix("-->")).map(trim);
    ["\\newpage", "\\pagebreak"].into_iter().any(|word| after_word(line, word) == Some(""))
        || comment.is_some_and(|word| after_word(word, "pagebreak") == Some(""))
}

/// Whether a paragraph ends before this line.
fn starts_block(line: &str) -> bool {
    heading(line).is_some()
        || is_rule(line)
        || fence(line).is_some()
        || item(line).is_some()
        || quote(line).is_some()
        || ["|", "<!-- table:", "&nbsp;", "!["].into_iter().any(|word| trim(line).starts_with(word))
}

/// What stands after the `$$` at the end of a formula.
enum Size {
    Usual,
    Percent(u32),
}

/// `{size=150}`
fn size(text: &str) -> Option<Size> {
    let text = trim(text);
    if text.is_empty() {
        return Some(Size::Usual);
    }
    let value = trim_start(trim_start(text.strip_prefix('{')?).strip_prefix("size")?).strip_prefix('=')?;
    let value = trim_start(value);
    let (figures, rest) = skip_upto(value, 3, is_decimal);
    let rest = trim_start(rest);
    let rest = trim_start(rest.strip_prefix('%').unwrap_or(rest));
    if figures < 2 || rest != "}" {
        return None;
    }
    Some(Size::Percent(value.chars().take(figures).filter_map(decimal_value).fold(0, |sum, figure| 10 * sum + figure)))
}

// -- the whole text ----------------------------------------------------------------------- //

#[derive(Debug)]
struct Parser<'t> {
    lines: Vec<&'t str>,
    /// Whether the decimal sign of the text is a comma.
    comma: bool,
    i: usize,
    blocks: Vec<Block>,
    places: Vec<Lines>,
    buffer: Vec<&'t str>,
    list_indents: Vec<usize>,
    /// The next line that is not empty, as far as it was looked for.
    next_text: usize,
    room: Room,
}

impl<'t> Parser<'t> {
    fn new(text: &'t str) -> Self {
        // the last ones are old forms of letters Python takes for the same when it ignores the case
        let is_russian = |c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё' | '\u{1c80}'..='\u{1c86}');
        Self {
            lines: text.split('\n').collect(),
            comma: text.contains(is_russian),
            i: 0,
            blocks: Vec::new(),
            places: Vec::new(),
            buffer: Vec::new(),
            list_indents: Vec::new(),
            next_text: 0,
            room: Room::default(),
        }
    }

    fn run(mut self) -> Result<(Vec<Block>, Vec<Lines>), DocumentError> {
        while let Some(&line) = self.lines.get(self.i) {
            let (first, known) = (self.i, self.blocks.len());
            self.line(line)?;
            self.places.resize(self.blocks.len(), first..self.i);
            if known == self.blocks.len()
                && self.buffer.is_empty()
                && !trim(line).is_empty()
                && let Some(place) = self.places.last_mut()
            {
                place.end = self.i; // a list item goes on
            }
        }
        self.flush();
        Ok((self.blocks, self.places))
    }

    fn flush(&mut self) {
        if self.buffer.is_empty() {
            return;
        }
        let first = self.i - self.buffer.len();
        let mut joined = String::new();
        for line in std::mem::take(&mut self.buffer) {
            joined.push_str(trim(trim_end(line).trim_end_matches('\\')));
            joined.push(if line.ends_with("  ") || line.ends_with('\\') { '\n' } else { ' ' });
        }
        for (n, part) in trim(&joined).split('\n').enumerate() {
            if let Some((text, align)) = split_alignment(part) {
                let kind = Kind::Paragraph { indent: false, scale: 1.0 };
                self.blocks.push(Block { kind, spans: parse_inline(text), align });
            } else if !trim(part).is_empty() {
                self.push(Kind::Paragraph { indent: n == 0, scale: 1.0 }, parse_inline(trim(part)));
            }
        }
        self.places.resize(self.blocks.len(), first..self.i);
    }

    fn push(&mut self, kind: Kind, spans: Vec<Span>) {
        self.blocks.push(Block::new(kind, spans));
    }

    fn line(&mut self, line: &'t str) -> Result<(), DocumentError> {
        if trim(line).is_empty() {
            self.blank();
        } else if let Some(marks) = fence(line) {
            self.code(marks);
        } else if is_page_break(line) {
            self.add(Block::new(Kind::PageBreak, Vec::new()));
        } else if let Some((level, title)) = heading(line) {
            let align = if level == 1 { Align::Center } else { Align::Left };
            self.add(Block { kind: Kind::Heading { level }, spans: parse_inline(title), align });
        } else if display(line).is_some_and(|rest| self.display(rest)) {
            // it is read
        } else if is_rule(line) {
            self.add(Block::new(Kind::Rule, Vec::new()));
        } else if quote(line).is_some() && split_alignment(line).is_none() {
            self.quote();
        } else if let Some(item) = item(line) {
            self.item(&item);
        } else if let Some((block, after)) = table_at(&self.lines, self.i, parse_inline, &mut self.room)? {
            self.flush();
            self.list_indents.clear();
            self.blocks.push(block);
            self.i = after;
        } else {
            self.text(line);
        }
        Ok(())
    }

    /// A picture, an empty line that was asked for, or words.
    fn text(&mut self, line: &'t str) {
        if let Some((caption, picture, align)) = picture_line(line) {
            let kind = Kind::Picture(Figure::Picture(picture));
            self.add(Block { kind, spans: parse_inline(caption), align });
        } else if trim(line) == "&nbsp;" {
            self.add(Block::new(Kind::Blank, Vec::new()));
        } else if split_alignment(line).is_some() {
            self.flush();
            self.buffer.push(line);
            self.i += 1;
            self.flush();
        } else if !self.list_indents.is_empty()
            && line.starts_with(' ')
            && self.buffer.is_empty()
            && let Some(Block { kind: Kind::ListItem { .. }, spans, .. }) = self.blocks.last_mut()
        {
            spans.push(Span::new(" "));
            spans.extend(parse_inline(trim(line)));
            self.i += 1;
        } else {
            self.list_indents.clear();
            self.buffer.push(line);
            self.i += 1;
        }
    }

    fn add(&mut self, block: Block) {
        self.flush();
        self.list_indents.clear();
        self.blocks.push(block);
        self.i += 1;
    }

    fn blank(&mut self) {
        self.flush();
        self.i += 1;
        self.next_text = self.next_text.max(self.i);
        while self.lines.get(self.next_text).is_some_and(|line| trim(line).is_empty()) {
            self.next_text += 1;
        }
        let (Some(previous), Some(&following)) = (self.blocks.last(), self.lines.get(self.next_text)) else { return };
        // a blank line separates paragraphs; in a notebook the indent does that,
        // so keep the gap only around structure, not between plain paragraphs
        let together = match previous.kind {
            Kind::Blank => true,
            Kind::ListItem { .. } => item(following).is_some(),
            Kind::Paragraph { .. } => !starts_block(following),
            _ => false,
        };
        if !together && trim(following) != "&nbsp;" {
            self.push(Kind::Blank, Vec::new());
        }
    }

    fn code(&mut self, marks: &str) {
        self.flush();
        let word = trim(self.lines[self.i]).strip_prefix(marks).unwrap_or("");
        let first = self.i + 1;
        let is_end = |line: &&str| trim(line).starts_with(marks);
        let count = self.lines[first..].iter().take_while(|line| !is_end(line)).count();
        self.i = first + count + 1;
        let inside = &self.lines[first..first + count];
        if let Some(picture) = fenced_picture(word, inside, self.comma) {
            self.list_indents.clear();
            let align = fenced_align(&picture);
            self.blocks.push(Block { kind: Kind::Picture(Figure::Picture(picture)), spans: Vec::new(), align });
        } else {
            self.blocks.extend(inside.iter().map(|line| Block::new(Kind::Code, vec![Span::new(*line)])));
        }
    }

    /// $$...$$ on lines of its own, with {size=150} after it.
    fn display(&mut self, first: &str) -> bool {
        let mut parts: Vec<&str> = Vec::new();
        let end = self.lines.len().min(self.i + MAX_FORMULA);
        for n in self.i..end {
            let rest = if n > self.i { self.lines[n] } else { first };
            if let Some((inside, after)) = rest.split_once("$$") {
                parts.push(inside);
                let Some(size) = size(after).filter(|_| parts.iter().any(|part| !trim(part).is_empty())) else {
                    return false;
                };
                let scale = match size {
                    Size::Usual => 1.0,
                    Size::Percent(percent) => (f64::from(percent) / 100.0).clamp(SMALLEST, LARGEST),
                };
                self.flush();
                self.list_indents.clear();
                self.places.push(self.i..n + 1);
                let spans = math_spans(&parts.join(" "), formula::Place::Display);
                let kind = Kind::Paragraph { indent: false, scale };
                self.blocks.push(Block { kind, spans, align: Align::Center });
                self.i = n + 1;
                return true;
            }
            parts.push(rest);
            if n > self.i && trim(rest).is_empty() {
                return false;
            }
        }
        false
    }

    fn quote(&mut self) {
        self.flush();
        let mut parts: Vec<&str> = Vec::new();
        let mut deepest = 1;
        while let Some((level, rest)) = self.lines.get(self.i).and_then(|line| quote(line)) {
            deepest = deepest.max(level);
            parts.push(trim(rest));
            self.i += 1;
        }
        for chunk in parts.join("\n").split("\n\n") {
            let text = words(chunk).collect::<Vec<_>>().join(" ");
            if !text.is_empty() {
                self.push(Kind::Quote { level: deepest }, parse_inline(&text));
            }
        }
    }

    fn item(&mut self, item: &Item<'_>) {
        self.flush();
        while self.list_indents.last().is_some_and(|&last| item.indent < last) {
            self.list_indents.pop();
        }
        if self.list_indents.last().is_none_or(|&last| item.indent > last) {
            self.list_indents.push(item.indent);
        }
        let (task, text) = match task(item.text) {
            Some((task, text)) => (Some(task), text),
            None => (None, item.text),
        };
        let level = self.list_indents.len() - 1;
        self.push(Kind::ListItem { level, marker: item.marker.to_owned(), task }, parse_inline(text));
        self.i += 1;
    }
}
