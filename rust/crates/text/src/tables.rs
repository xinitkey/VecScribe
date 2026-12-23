//! Tables: merging, and the way they are written in a text.
//!
//! Pipe tables as in Markdown, with what it lacks added so that other programs still show the table:
//!
//! ```text
//! <!-- table: 20 * 35 noheader -->      widths in mm, * for automatic; center or right for the whole table
//! | Name | Number ||
//! |:-----|-------:|:--:|
//! | two lines<br>in a cell | << | ^^ |
//! ```
//!
//! A cell "<<" belongs to the one on its left, "^^" to the one above. With `x=20 y=40 sheet=2` among the settings the table
//! stands at that place of a sheet, in mm, and the text goes around it.

use crate::chars::{
    after_word, float, is_decimal, is_space, key_and_value, six_figures, skip_upto, trim, trim_end, trim_start, words,
};
use crate::error::DocumentError;
use crate::model::{Align, Block, Cell, Kind, Span, Table};
use crate::picture::{FreePlace, said_place};

const LEFT: &str = "<<";
const UP: &str = "^^";
/// Cells of a sheet of a book.
pub const MAX_CELLS: usize = 20_000;
/// Cells of all the tables of a text; Python has no such limit, and no end with so many.
const MAX_TEXT_CELLS: usize = 1_000_000;

// ---- building ---------------------------------------------------------------------------- //

/// A table of rows of any length; `None` is covered by a cell that spans it.
pub fn make_table(rows: Vec<Vec<Option<Cell>>>, header: usize, widths: &[Option<f64>], aligns: &[Align]) -> Block {
    let count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut grid = rows;
    for row in &mut grid {
        row.resize_with(count, || Some(Cell::default()));
        for (cell, &align) in row.iter_mut().zip(aligns) {
            if let Some(cell) = cell
                && cell.align == Align::Left
            {
                cell.align = align;
            }
        }
    }
    clip(&mut grid, count);
    let mut widths = widths.to_vec();
    widths.resize(count, None);
    let header = header.min(grid.len());
    Block::new(Kind::Table(Table { rows: grid, header, widths, place: None }), Vec::new())
}

/// Every place belongs to exactly one cell, whatever the source claims.
fn clip(grid: &mut [Vec<Option<Cell>>], width: usize) {
    let height = grid.len();
    let mut taken = vec![false; height * width];
    for r in 0..height {
        for c in 0..width {
            if taken[r * width + c] {
                grid[r][c] = None;
                continue;
            }
            let cell = grid[r][c].get_or_insert_default();
            cell.across = cell.across.min(width - c);
            cell.down = cell.down.min(height - r);
            cell.across = (1..cell.across).find(|&i| taken[r * width + c + i]).unwrap_or(cell.across);
            for i in 0..cell.down {
                let begin = (r + i) * width + c;
                taken[begin..begin + cell.across].fill(true);
            }
        }
    }
}

/// A table of plain texts, as spreadsheets give them; numbers stand on the right.
pub fn from_texts(rows: &[Vec<String>], header: Option<usize>) -> Block {
    let cell = |text: &String| {
        let spans = if text.is_empty() { Vec::new() } else { vec![Span::new(text)] };
        let align = if is_number(text) { Align::Right } else { Align::Left };
        Some(Cell { spans, align, ..Cell::default() })
    };
    let cells = rows.iter().map(|row| row.iter().map(cell).collect()).collect();
    make_table(cells, header.unwrap_or_else(|| header_rows(rows)), &[], &[])
}

/// 1 if the first row looks like names of columns.
pub fn header_rows(rows: &[Vec<String>]) -> usize {
    let [row, _, _, ..] = rows else { return 0 };
    let names: Vec<&String> = row.iter().filter(|text| !trim(text).is_empty()).collect();
    // at least six in ten, as in `len(first) >= 0.6 * len(rows[0])`
    let enough = names.len() as f64 >= 0.6 * row.len() as f64;
    usize::from(names.len() > 1 && enough && !names.iter().any(|text| is_number(text)))
}

/// Whether a text is a number, with its thousands apart or a currency behind.
pub fn is_number(text: &str) -> bool {
    let text = trim(text);
    let text = text.strip_prefix(['-', '+', '−']).unwrap_or(text);
    let text = trim_end(text.strip_suffix(['%', '₽', '$', '€']).unwrap_or(text));
    let whole = match text.rsplit_once(['.', ',']) {
        Some((whole, decimals)) if !decimals.is_empty() && decimals.chars().all(is_decimal) => whole,
        Some(_) => return false,
        None => text,
    };
    whole.ends_with(is_decimal) && whole.chars().all(|c| is_decimal(c) || is_space(c))
}

/// Without the empty rows and columns around the table.
pub fn trimmed(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let is_empty = |row: &&Vec<String>| row.iter().all(|text| trim(text).is_empty());
    let begin = rows.iter().take_while(is_empty).count();
    let end = rows.len() - rows[begin..].iter().rev().take_while(is_empty).count();
    let rows = &rows[begin..end];
    let used = |row: &Vec<String>| row.iter().enumerate().filter(|(_, text)| !trim(text).is_empty()).map(|(c, _)| c).collect();
    let columns: Vec<usize> = rows.iter().flat_map(|row| -> Vec<usize> { used(row) }).collect();
    let (Some(&first), Some(&last)) = (columns.iter().min(), columns.iter().max()) else {
        return vec![Vec::new(); rows.len()];
    };
    let cut = |row: &Vec<String>| (first..=last).map(|c| row.get(c).cloned().unwrap_or_default()).collect();
    rows.iter().map(cut).collect()
}

// ---- reading ------------------------------------------------------------------------------- //

/// How many cells the tables of a text may still have.
#[derive(Debug)]
pub(crate) struct Room(usize);

impl Default for Room {
    fn default() -> Self {
        Self(MAX_TEXT_CELLS)
    }
}

/// The table that begins in this line and the line after it.
pub(crate) fn table_at(
    lines: &[&str],
    i: usize,
    inline: impl Fn(&str) -> Vec<Span>,
    room: &mut Room,
) -> Result<Option<(Block, usize)>, DocumentError> {
    let options = options_of(lines[i]);
    let start = if options.is_some() { i + 1 } else { i };
    let (Some(&first), Some(&rule)) = (lines.get(start), lines.get(start + 1)) else { return Ok(None) };
    if !first.contains('|') || !rule.contains('|') || !is_rule(rule) {
        return Ok(None);
    }
    let more = lines[start + 2..].iter().take_while(|line| line.contains('|'));
    let mut texts = vec![split_row(first)];
    texts.extend(more.map(|line| split_row(line)));
    let end = start + 1 + texts.len();
    let width = texts.iter().map(Vec::len).max().unwrap_or(0);
    let count = width.saturating_mul(texts.len());
    room.0 = room.0.checked_sub(count).ok_or(DocumentError::TableLarge)?;
    let aligns: Vec<Align> = split_row(rule).iter().map(|cell| rule_align(cell)).collect();
    let options: Vec<&str> = words(options.unwrap_or("")).collect();
    let widths: Vec<Option<f64>> = options.iter().filter_map(|word| column_width(word)).collect();
    let header = usize::from(!options.contains(&"noheader"));
    let mut block = make_table(cells(texts, width, inline), header, &widths, &aligns);
    block.align = options.iter().find_map(|word| Align::named(word).filter(|&align| align != Align::Left)).unwrap_or_default();
    if let Kind::Table(table) = &mut block.kind {
        let said = options.iter().rev().filter_map(|word| key_and_value(word));
        table.place = said_place(|key| said.clone().find(|(k, _)| *k == key).map(|(_, value)| value));
    }
    Ok(Some((block, end)))
}

/// What is written in `<!-- table: ... -->`.
fn options_of(line: &str) -> Option<&str> {
    let inside = trim_start(trim(line).strip_prefix("<!--")?).strip_prefix("table:")?;
    inside.strip_suffix("-->")
}

/// The width of a column as it is written, `None` in it for an automatic one; nothing if it is none.
fn column_width(word: &str) -> Option<Option<f64>> {
    if word == "*" {
        return Some(None);
    }
    let (count, rest) = skip_upto(word, 3, is_decimal);
    let decimals = match rest.strip_prefix('.') {
        Some("") => return None,
        Some(decimals) => decimals,
        None => rest,
    };
    let fits = count > 0 && decimals.chars().all(is_decimal) && (rest.is_empty() || rest.starts_with('.'));
    if fits { float(word).map(Some) } else { None }
}

/// The line under the first row: `|:---|:-:|`.
fn is_rule(line: &str) -> bool {
    let inside = trim(line);
    let inside = inside.strip_prefix('|').unwrap_or(inside);
    let inside = inside.strip_suffix('|').unwrap_or(inside);
    inside.split('|').all(|cell| {
        let cell = trim(cell);
        let dashes = cell.strip_prefix(':').unwrap_or(cell);
        let dashes = dashes.strip_suffix(':').unwrap_or(dashes);
        !dashes.is_empty() && dashes.chars().all(|c| c == '-')
    })
}

fn rule_align(rule: &str) -> Align {
    match (rule.starts_with(':'), rule.ends_with(':')) {
        (true, true) => Align::Center,
        (false, true) => Align::Right,
        _ => Align::Left,
    }
}

/// The texts of the cells of a line.
pub(crate) fn split_row(line: &str) -> Vec<String> {
    let line = trim(line);
    let mut parts: Vec<&str> = Vec::new();
    let mut begin = 0;
    for (at, _) in line.match_indices('|') {
        if !line[..at].ends_with('\\') {
            parts.push(&line[begin..at]);
            begin = at + 1;
        }
    }
    parts.push(&line[begin..]);
    let mut parts = &*parts;
    if let [first, rest @ ..] = parts
        && trim(first).is_empty()
    {
        parts = rest;
    }
    if let [rest @ .., last] = parts
        && trim(last).is_empty()
    {
        parts = rest;
    }
    parts.iter().map(|part| trim(&part.replace("\\|", "|")).to_owned()).collect()
}

/// What the cells that say they belong to another come to.
#[derive(Debug, Clone, Copy, Default)]
struct Claim {
    /// Of the cell they belong to: its place in the table.
    owner: usize,
    /// Of an owner: the last row and column that belong to it, and how many places do.
    last: (usize, usize),
    count: usize,
}

fn cells(texts: Vec<Vec<String>>, width: usize, inline: impl Fn(&str) -> Vec<Span>) -> Vec<Vec<Option<Cell>>> {
    let mut claims = vec![Claim::default(); texts.len() * width];
    for (r, row) in texts.iter().enumerate() {
        for c in 0..width {
            let place = r * width + c;
            let owner = match row.get(c).map(String::as_str) {
                Some(LEFT) if c > 0 => claims[place - 1].owner,
                Some(UP) if r > 0 => claims[place - width].owner,
                _ => place,
            };
            claims[place].owner = owner;
            let claim = &mut claims[owner];
            claim.last = (claim.last.0.max(r), claim.last.1.max(c));
            claim.count += 1;
        }
    }
    let cell = |r: usize, c: usize, text: &str| {
        let claim = claims[r * width + c];
        if claim.count == 0 {
            return None;
        }
        let (down, across) = (claim.last.0 - r + 1, claim.last.1 - c + 1);
        // an odd shape cannot be one cell
        let (down, across) = if claim.count == down * across { (down, across) } else { (1, 1) };
        // a column's alignment says nothing about a cell that reaches over several
        let align = if across > 1 { Align::Center } else { Align::Left };
        let spans = if matches!(text, LEFT | UP) { Vec::new() } else { lines_of(text, &inline) };
        Some(Cell { spans, align, across, down })
    };
    let whole_row =
        |(r, row): (usize, &Vec<String>)| (0..width).map(|c| cell(r, c, row.get(c).map_or("", String::as_str))).collect();
    texts.iter().enumerate().map(whole_row).collect()
}

/// The text of a cell, with its lines apart.
fn lines_of(text: &str, inline: impl Fn(&str) -> Vec<Span>) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some((before, after)) = split_at_break(rest) {
        spans.extend(inline(before));
        spans.push(Span::new("\n"));
        rest = after;
    }
    spans.extend(inline(rest));
    spans
}

/// What stands before and after the first `<br>`.
fn split_at_break(text: &str) -> Option<(&str, &str)> {
    text.match_indices('<').find_map(|(at, _)| {
        let inside = trim_start(after_word(&text[at + 1..], "br")?);
        let after = inside.strip_prefix('/').unwrap_or(inside).strip_prefix('>')?;
        Some((trim_end(&text[..at]), trim_start(after)))
    })
}

// ---- writing ------------------------------------------------------------------------------- //

/// The lines of a table that is read back as it was; `inline` writes the text of a cell.
pub(crate) fn write_table(table: &Table, align: Align, inline: impl Fn(&[Span]) -> String) -> Vec<String> {
    let Some(first) = table.rows.first() else { return Vec::new() };
    let width = first.len();
    let mut texts = vec![vec![String::new(); width]; table.rows.len()];
    for (r, row) in table.rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate().take(width) {
            let Some(cell) = cell else { continue };
            for covered in texts.iter_mut().skip(r).take(cell.down) {
                for (j, text) in covered.iter_mut().skip(c).take(cell.across).enumerate() {
                    *text = if j > 0 { LEFT } else { UP }.to_owned();
                }
            }
            let written = inline(&cell.spans).replace('\n', "<br>").replace('|', "\\|");
            let written = trim(&written);
            texts[r][c] = if written.is_empty() { " ".to_owned() } else { written.to_owned() };
        }
    }
    let mut out = Vec::with_capacity(texts.len() + 2);
    out.extend(options_line(table, align));
    let column_align = |c: usize| {
        let cells = table.rows.iter().filter_map(|row| row.get(c)?.as_ref());
        usual(cells.filter(|cell| cell.across == 1).map(|cell| cell.align))
    };
    let rules: Vec<&str> = (0..width)
        .map(|c| match column_align(c) {
            Align::Left => "---",
            Align::Center => ":-:",
            Align::Right => "--:",
        })
        .collect();
    for (n, row) in texts.iter().enumerate() {
        out.push(format!("| {} |", row.join(" | ")));
        if n == 0 {
            out.push(format!("| {} |", rules.join(" | ")));
        }
    }
    out
}

fn options_line(table: &Table, align: Align) -> Option<String> {
    let mut options: Vec<String> = Vec::new();
    if table.widths.iter().flatten().any(|&width| width != 0.0) {
        options.extend(table.widths.iter().map(|width| width.map_or_else(|| "*".to_owned(), six_figures)));
    }
    if align != Align::Left {
        options.push(align.as_str().to_owned());
    }
    if table.header == 0 {
        options.push("noheader".to_owned());
    }
    if let Some(FreePlace { sheet, x, y }) = table.place {
        options.extend([format!("x={}", six_figures(x)), format!("y={}", six_figures(y))]);
        options.extend((sheet > 1).then(|| format!("sheet={sheet}")));
    }
    (!options.is_empty()).then(|| format!("<!-- table: {} -->", options.join(" ")))
}

fn usual(aligns: impl Iterator<Item = Align>) -> Align {
    let mut counts = [(0_usize, Align::Center), (0, Align::Left), (0, Align::Right)];
    for align in aligns {
        for count in &mut counts {
            count.0 += usize::from(count.1 == align);
        }
    }
    let mut best = (0, Align::Left);
    for count in counts {
        if count.0 > best.0 {
            best = count;
        }
    }
    best.1
}
