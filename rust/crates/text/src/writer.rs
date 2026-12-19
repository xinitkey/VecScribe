//! Blocks -> Markdown, so that an opened file can be edited as a text.

use crate::chars::{is_decimal, is_space, skip_upto, trim, trim_end, trim_start};
use crate::formula::{Place, without_marks};
use crate::inline::parse_inline;
use crate::model::{Align, Block, Figure, Kind, Shift, Span, Task, text_of};
use crate::picture::{is_fenced, write_fenced, write_picture};
use crate::tables::write_table;

/// Writes a text that gives the same note.
pub fn to_markdown(blocks: &[Block]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut previous: Option<&Kind> = None;
    for block in blocks {
        write_block(block, previous, &mut lines);
        previous = Some(&block.kind);
    }
    let mut text = lines.join("\n").trim_matches('\n').to_owned();
    text.push('\n');
    text
}

fn write_block(block: &Block, previous: Option<&Kind>, lines: &mut Vec<String>) {
    let mut apart = |line: String| lines.extend([String::new(), line]);
    match &block.kind {
        Kind::Blank => apart("&nbsp;".to_owned()),
        Kind::PageBreak => apart("\\newpage".to_owned()),
        Kind::Rule => apart("---".to_owned()),
        Kind::Heading { level } => apart(format!("{} {}", "#".repeat((*level).clamp(1, 6)), one_line(&block.spans))),
        Kind::Quote { level } => apart(format!("{} {}", ">".repeat((*level).max(1)), one_line(&block.spans))),
        Kind::Paragraph { scale, .. } => apart(paragraph(block, *scale)),
        Kind::ListItem { level, marker, task } => {
            if !matches!(previous, Some(Kind::ListItem { .. })) {
                lines.push(String::new());
            }
            let marker = if marker.is_empty() { "-" } else { marker };
            let checkbox = match task {
                None => "",
                Some(Task::Done) => "[x] ",
                Some(Task::Open) => "[ ] ",
            };
            lines.push(format!("{}{marker} {checkbox}{}", "   ".repeat(*level), one_line(&block.spans)));
        }
        Kind::Code => {
            if matches!(previous, Some(Kind::Code)) {
                lines.pop();
            } else {
                lines.extend([String::new(), "```".to_owned()]);
            }
            lines.extend([block.text(), "```".to_owned()]);
        }
        Kind::Picture(Figure::Picture(picture)) if is_fenced(&picture.name) => {
            lines.push(String::new());
            lines.extend(write_fenced(picture));
        }
        Kind::Picture(Figure::Picture(picture)) => {
            let caption = one_line(&block.spans).replace(['[', ']'], "");
            lines.extend([String::new(), write_picture(picture, &caption, block.align)]);
        }
        Kind::Picture(Figure::LostPicture | Figure::LostEquation) => {}
        Kind::Table(table) => {
            lines.push(String::new());
            lines.extend(write_table(table, block.align, inline));
        }
    }
}

fn paragraph(block: &Block, scale: f64) -> String {
    if let [Span { math: Some(formula), .. }] = &*block.spans
        && formula.place == Place::Display
    {
        let size = if scale == 1.0 { String::new() } else { format!("{{size={:.0}}}", 100.0 * scale) };
        return format!("$${}$${size}", formula.source);
    }
    let text = one_line(&block.spans);
    match block.align {
        Align::Left => not_a_mark(text),
        Align::Center => format!("-> {text} <-"),
        Align::Right => format!("-> {text} ->"),
    }
}

/// A paragraph that begins like something else, so that it stays one.
fn not_a_mark(text: String) -> String {
    let (figures, after) = skip_upto(&text, 3, is_decimal);
    if figures > 0 && after.strip_prefix(['.', ')']).is_some_and(|rest| rest.starts_with(is_space)) {
        let (number, rest) = text.split_at(text.len() - after.len());
        return format!("{number}\\{rest}");
    }
    let (hashes, after) = skip_upto(&text, 6, |c| c == '#');
    let heading = hashes > 0 && after.starts_with(is_space);
    let bullet = text.strip_prefix(['-', '*', '+']).is_some_and(|rest| rest.starts_with(is_space));
    let other = [">", "|", "```", "~~~", "->", "---"].into_iter().any(|mark| text.starts_with(mark));
    if heading || bullet || other { format!("\\{text}") } else { text }
}

fn one_line(spans: &[Span]) -> String {
    let whole = inline(spans);
    let mut out = String::with_capacity(whole.len());
    let mut rest = &*whole;
    while let Some(at) = rest.find(is_space) {
        let spaces = rest.len() - at - trim_start(&rest[at..]).len();
        let (text, after) = rest.split_at(at);
        let (space, after) = after.split_at(spaces);
        out.push_str(text);
        out.push_str(if space.contains('\n') { " " } else { space });
        rest = after;
    }
    out.push_str(rest);
    trim(&out).to_owned()
}

/// Writes the marks inside a line.
pub fn inline(spans: &[Span]) -> String {
    let mut out = String::new();
    for span in merged(spans) {
        if let Some(formula) = &span.math {
            out.extend(["$", &formula.source, "$"]);
            continue;
        }
        let text = &*span.text;
        let inner = trim(text);
        if span.shift != Shift::None && !inner.is_empty() {
            let mark = if span.shift == Shift::Up { "^" } else { "_" };
            out.extend(["$", mark, "{", &without_marks(inner), "}$"]);
            continue;
        }
        let marks: Vec<&str> = [(span.underline, "**"), (span.wavy, "*"), (span.strike, "~~")]
            .into_iter()
            .filter_map(|(is_set, mark)| is_set.then_some(mark))
            .collect();
        if inner.is_empty() || marks.is_empty() {
            out.push_str(&escaped(text));
            continue;
        }
        out.push_str(&text[..text.len() - trim_start(text).len()]);
        out.extend(marks.iter().copied());
        out.push_str(&escaped(inner));
        out.extend(marks.iter().rev().copied());
        out.push_str(&text[trim_end(text).len()..]);
    }
    out
}

/// Word cuts a sentence into many runs of the same style.
fn merged(spans: &[Span]) -> Vec<Span> {
    let style = |span: &Span| (span.underline, span.wavy, span.strike, span.shift);
    let mut out: Vec<Span> = Vec::new();
    for span in spans {
        match out.last_mut() {
            Some(last) if last.math.is_none() && span.math.is_none() && style(last) == style(span) => {
                last.text.push_str(&span.text);
            }
            _ => out.push(span.clone()),
        }
    }
    out
}

/// With backslashes only where the text would be read as marks.
fn escaped(text: &str) -> String {
    let read: Vec<Span> = text.split('\n').flat_map(parse_inline).collect();
    if read.iter().all(Span::is_plain) && text_of(&read) == text.replace('\n', "") {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 8);
    for c in text.chars() {
        if matches!(c, '\\' | '`' | '*' | '_' | '[' | ']' | '~' | '$') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}
