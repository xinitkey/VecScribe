//! The tables of the text and how they are changed (`web/table.js`).
//!
//! A cell keeps its text as it is written, marks and all: the text crate reads it when the note is laid out. In the
//! text a table is written as in `document/tables.py`: `<<` and `^^` stand where a cell reaches over from the left or
//! from above, `<br>` is a new line in a cell, and a comment line before it tells the widths of the columns.

use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::widget::{Space, column, container, pin, row, scrollable, stack, text, text_editor, text_input};
use iced::{Center, Element, Fill, Length, Task};

use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::reach::{button, checkbox};

/// A cell that the cell at its left reaches over.
const CELL_LEFT: &str = "<<";
/// A cell that the cell above reaches over.
const CELL_UP: &str = "^^";
/// Cells of a table the editor takes.
pub const MOST_CELLS: usize = 2000;

/// A cell that is not covered by another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    /// Columns it takes.
    pub across: usize,
    /// Rows it takes.
    pub down: usize,
}

impl Cell {
    fn with(text: impl Into<String>) -> Self {
        Self { text: text.into(), across: 1, down: 1 }
    }

    fn blank() -> Self {
        Self::with("")
    }
}

/// Where text stands in a column, or a table on the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A table as the editor has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    /// All rows are equally long; `None` where another cell reaches over.
    pub rows: Vec<Vec<Option<Cell>>>,
    pub aligns: Vec<Align>,
    /// In mm; `None` is as wide as what stands in it.
    pub widths: Vec<Option<f64>>,
    /// The first row is repeated on every sheet.
    pub header: bool,
    /// Where the table stands on the sheet.
    pub place: Align,
    /// The words that say a place of its own, `x=20 y=40 sheet=2`: it was dragged there on the sheet.
    pub spot: Vec<String>,
}

/// Rows `r0..=r1` of columns `c0..=c1`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub r0: usize,
    pub c0: usize,
    pub r1: usize,
    pub c1: usize,
}

impl Area {
    /// The cells between two corners, whatever their order.
    pub fn between(a: (usize, usize), b: (usize, usize)) -> Self {
        Self { r0: a.0.min(b.0), c0: a.1.min(b.1), r1: a.0.max(b.0), c1: a.1.max(b.1) }
    }

    pub fn contains(&self, r: usize, c: usize) -> bool {
        (self.r0..=self.r1).contains(&r) && (self.c0..=self.c1).contains(&c)
    }
}

/// Why a table cannot be changed so.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Merged cells are in the way: the key of its text.
    SplitFirst,
}

/// A table of a text and its lines there, `start..end`.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    pub start: usize,
    pub end: usize,
    pub model: Model,
}

impl Model {
    /// An empty table.
    pub fn new(height: usize, width: usize) -> Self {
        Self {
            rows: vec![vec![Some(Cell::blank()); width]; height],
            aligns: vec![Align::Left; width],
            widths: vec![None; width],
            header: true,
            place: Align::Left,
            spot: Vec::new(),
        }
    }

    pub fn columns(&self) -> usize {
        self.rows.first().map_or(0, Vec::len)
    }

    pub fn cells(&self) -> usize {
        self.rows.len() * self.columns()
    }

    /// The text of the first cell that has one, for the name of the table.
    pub fn first_text(&self) -> &str {
        let first = self.rows.first().into_iter().flatten().flatten().find(|cell| !cell.text.trim().is_empty());
        first.map_or("", |cell| cell.text.lines().next().unwrap_or_default())
    }

    /// The lines of the table in the text.
    pub fn write(&self) -> Vec<String> {
        let (height, width) = (self.rows.len(), self.columns());
        let mut texts = vec![vec![String::new(); width]; height];
        for (r, row) in self.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let Some(cell) = cell else { continue };
                for i in 0..cell.down {
                    for j in 0..cell.across {
                        if let Some(text) = texts.get_mut(r + i).and_then(|row| row.get_mut(c + j)) {
                            *text = if j > 0 { CELL_LEFT } else { CELL_UP }.to_owned();
                        }
                    }
                }
                let text = breaks(&cell.text.trim().replace('|', "\\|"));
                texts[r][c] = if text.is_empty() { " ".to_owned() } else { text };
            }
        }
        let mut options: Vec<String> = Vec::new();
        if self.widths.iter().any(|w| w.is_some_and(|w| w != 0.0)) {
            options.extend(self.widths.iter().map(|w| w.filter(|&w| w != 0.0).map_or("*".to_owned(), |w| format!("{w}"))));
        }
        match self.place {
            Align::Left => {}
            Align::Center => options.push("center".to_owned()),
            Align::Right => options.push("right".to_owned()),
        }
        options.extend(self.spot.iter().cloned());
        if !self.header {
            options.push("noheader".to_owned());
        }
        let line = |cells: Vec<&str>| format!("| {} |", cells.join(" | "));
        let rules = self
            .aligns
            .iter()
            .map(|a| match a {
                Align::Left => "---",
                Align::Center => ":-:",
                Align::Right => "--:",
            })
            .collect();
        let mut out = Vec::with_capacity(height + 2);
        if !options.is_empty() {
            out.push(format!("<!-- table: {} -->", options.join(" ")));
        }
        let mut rows = texts.iter().map(|row| line(row.iter().map(String::as_str).collect()));
        out.extend(rows.next());
        out.push(line(rules));
        out.extend(rows);
        out
    }

    /// Where each spot of the table belongs: the cell that reaches over it.
    fn owners(&self) -> Vec<Vec<(usize, usize)>> {
        let mut out: Vec<Vec<(usize, usize)>> =
            self.rows.iter().enumerate().map(|(r, row)| (0..row.len()).map(|c| (r, c)).collect()).collect();
        for (r, row) in self.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let Some(cell) = cell else { continue };
                for i in 0..cell.down {
                    for j in 0..cell.across {
                        if let Some(spot) = out.get_mut(r + i).and_then(|row| row.get_mut(c + j)) {
                            *spot = (r, c);
                        }
                    }
                }
            }
        }
        out
    }

    /// The cell that reaches over a spot.
    pub fn owner(&self, r: usize, c: usize) -> (usize, usize) {
        self.owners().get(r).and_then(|row| row.get(c)).copied().unwrap_or((r, c))
    }

    pub fn insert_column(&self, at: usize) -> Self {
        let (mut m, owner, width) = (self.clone(), self.owners(), self.columns());
        let mut grown = Vec::new();
        for (r, row) in m.rows.iter_mut().enumerate() {
            let inside = at > 0 && at < width && owner[r][at - 1] == owner[r][at];
            if inside && !grown.contains(&owner[r][at]) {
                grown.push(owner[r][at]);
            }
            row.insert(at, if inside { None } else { Some(Cell::blank()) });
        }
        for (r, c) in grown {
            if let Some(cell) = m.rows[r][c].as_mut() {
                cell.across += 1;
            }
        }
        m.aligns.insert(at, Align::Left);
        m.widths.insert(at, None);
        m
    }

    pub fn delete_column(&self, c: usize) -> Self {
        if self.columns() < 2 {
            return self.clone();
        }
        let (mut m, owner) = (self.clone(), self.owners());
        for r in 0..m.rows.len() {
            let (or, oc) = owner[r][c];
            match m.rows[r][c].clone() {
                Some(cell) if cell.across > 1 => m.rows[r][c + 1] = Some(Cell { across: cell.across - 1, ..cell }),
                None if or == r && oc < c => {
                    if let Some(cell) = m.rows[or][oc].as_mut() {
                        cell.across -= 1;
                    }
                }
                _ => {}
            }
        }
        for row in &mut m.rows {
            row.remove(c);
        }
        m.aligns.remove(c);
        m.widths.remove(c);
        m
    }

    /// Swaps two columns; merged cells may only reach over both.
    pub fn move_column(&self, c: usize, to: usize) -> Result<Self, Refusal> {
        if to >= self.columns() || c >= self.columns() {
            return Ok(self.clone());
        }
        let owner = self.owners();
        let both: Vec<bool> = owner.iter().map(|row| row[c] == row[to]).collect();
        let alone = |k: usize| {
            owner.iter().enumerate().all(|(r, row)| {
                let (or, oc) = row[k];
                both[r] || (oc == k && self.rows[or][k].as_ref().is_some_and(|cell| cell.across == 1))
            })
        };
        if !alone(c) || !alone(to) {
            return Err(Refusal::SplitFirst);
        }
        let mut m = self.clone();
        for (row, &both) in m.rows.iter_mut().zip(&both) {
            if !both {
                row.swap(c, to);
            }
        }
        m.aligns.swap(c, to);
        m.widths.swap(c, to);
        Ok(m)
    }

    /// The table on its side: rows are columns.
    fn turned(&self) -> Self {
        let rows = (0..self.columns())
            .map(|c| {
                let turn = |cell: &Cell| Cell { text: cell.text.clone(), across: cell.down, down: cell.across };
                self.rows.iter().map(|row| row[c].as_ref().map(turn)).collect()
            })
            .collect();
        let height = self.rows.len();
        let (aligns, widths) = (vec![Align::Left; height], vec![None; height]);
        Self { rows, aligns, widths, header: self.header, place: self.place, spot: self.spot.clone() }
    }

    /// A change of columns done to rows.
    fn on_rows(&self, work: impl FnOnce(&Self) -> Self) -> Self {
        Self { aligns: self.aligns.clone(), widths: self.widths.clone(), ..work(&self.turned()).turned() }
    }

    pub fn insert_row(&self, at: usize) -> Self {
        self.on_rows(|m| m.insert_column(at))
    }

    pub fn delete_row(&self, r: usize) -> Self {
        if self.rows.len() < 2 {
            return self.clone();
        }
        self.on_rows(|m| m.delete_column(r))
    }

    pub fn move_row(&self, r: usize, to: usize) -> Result<Self, Refusal> {
        let turned = self.turned().move_column(r, to)?;
        Ok(Self { aligns: self.aligns.clone(), widths: self.widths.clone(), ..turned.turned() })
    }

    /// The smallest rectangle around an area that cuts no merged cell.
    pub fn whole_area(&self, area: Area) -> Area {
        let owner = self.owners();
        let last = Area { r0: 0, c0: 0, r1: self.rows.len().saturating_sub(1), c1: self.columns().saturating_sub(1) };
        let mut out =
            Area { r0: area.r0.min(last.r1), c0: area.c0.min(last.c1), r1: area.r1.min(last.r1), c1: area.c1.min(last.c1) };
        loop {
            let mut grown = out;
            for row in &owner[out.r0..=out.r1] {
                for &(or, oc) in &row[out.c0..=out.c1] {
                    let Some(cell) = &self.rows[or][oc] else { continue };
                    grown = Area {
                        r0: grown.r0.min(or),
                        c0: grown.c0.min(oc),
                        r1: grown.r1.max(or + cell.down - 1),
                        c1: grown.c1.max(oc + cell.across - 1),
                    };
                }
            }
            if grown == out {
                return out;
            }
            out = grown;
        }
    }

    /// One cell over the area, with the texts of all its cells.
    pub fn merge(&self, area: Area) -> Self {
        let (mut m, a) = (self.clone(), self.whole_area(area));
        let mut texts = Vec::new();
        for row in &mut m.rows[a.r0..=a.r1] {
            for spot in &mut row[a.c0..=a.c1] {
                if let Some(cell) = spot.take()
                    && !cell.text.trim().is_empty()
                {
                    texts.push(cell.text.trim().to_owned());
                }
            }
        }
        m.rows[a.r0][a.c0] = Some(Cell { text: texts.join("\n"), across: a.c1 - a.c0 + 1, down: a.r1 - a.r0 + 1 });
        m
    }

    /// Every cell of the area on its own.
    pub fn split(&self, area: Area) -> Self {
        let (mut m, a) = (self.clone(), self.whole_area(area));
        for row in &mut m.rows[a.r0..=a.r1] {
            for cell in &mut row[a.c0..=a.c1] {
                *cell = Some(match cell.take() {
                    Some(cell) => Cell { across: 1, down: 1, ..cell },
                    None => Cell::blank(),
                });
            }
        }
        m
    }

    /// Cells from the clipboard, from (r, c) on; the table grows as needed.
    pub fn fill(&self, r: usize, c: usize, texts: &[Vec<String>]) -> Self {
        let mut m = self.clone();
        while m.rows.len() < r + texts.len() {
            m = m.insert_row(m.rows.len());
        }
        let wide = texts.iter().map(Vec::len).max().unwrap_or(0);
        while m.columns() < c + wide {
            m = m.insert_column(m.columns());
        }
        let owner = m.owners();
        for (i, row) in texts.iter().enumerate() {
            for (j, text) in row.iter().enumerate() {
                if owner[r + i][c + j] == (r + i, c + j)
                    && let Some(cell) = m.rows[r + i][c + j].as_mut()
                {
                    cell.text = text.trim().to_owned();
                }
            }
        }
        m
    }

    /// Whether any cell of the area is merged.
    pub fn has_merged(&self, a: Area) -> bool {
        (a.r0..=a.r1).any(|r| (a.c0..=a.c1).any(|c| self.rows[r][c].as_ref().is_none_or(|cell| cell.across * cell.down > 1)))
    }
}

/// Where each of the sizes begins, after the first and a gap.
fn starts(first: f32, sizes: &[f32]) -> Vec<f32> {
    let mut at = first + GAP;
    sizes
        .iter()
        .map(|size| {
            let here = at;
            at += size + GAP;
            here
        })
        .collect()
}

/// `\s*\n\s*` as `<br>`: a run of blanks with a line end in it.
fn breaks(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut run = String::new();
    for c in text.chars() {
        if c.is_whitespace() {
            run.push(c);
            continue;
        }
        out.push_str(if run.contains('\n') { "<br>" } else { &run });
        run.clear();
        out.push(c);
    }
    out.push_str(if run.contains('\n') { "<br>" } else { &run });
    out
}

/// `\s*<br\s*/?>\s*` as a line end, in any case.
fn lines_of(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let (mut out, mut at, mut from) = (String::new(), 0, 0);
    while let Some(i) = lower[from..].find("<br").map(|i| from + i) {
        let rest = text[i + 3..].trim_start();
        let Some(after) = rest.strip_prefix('/').unwrap_or(rest).strip_prefix('>') else {
            from = i + 3;
            continue;
        };
        out.push_str(text[at..i].trim_end());
        out.push('\n');
        at = text.len() - after.trim_start().len();
        from = at;
    }
    out.push_str(&text[at..]);
    out
}

/// The cells of a line of a table: `|` without a `\` before it parts them.
fn split_row(line: &str) -> Vec<String> {
    let line = line.trim();
    let bytes = line.as_bytes();
    let (mut parts, mut start) = (Vec::new(), 0);
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'|' && (i == 0 || bytes[i - 1] != b'\\') {
            parts.push(&line[start..i]);
            start = i + 1;
        }
    }
    parts.push(&line[start..]);
    if parts.first().is_some_and(|p| p.trim().is_empty()) {
        parts.remove(0);
    }
    if parts.last().is_some_and(|p| p.trim().is_empty()) {
        parts.pop();
    }
    parts.iter().map(|part| part.replace("\\|", "|").trim().to_owned()).collect()
}

/// `|---|:-:|--:|`: the line under the first row.
fn is_rule(line: &str) -> bool {
    let line = line.trim();
    let line = line.strip_prefix('|').unwrap_or(line);
    let line = line.strip_suffix('|').unwrap_or(line);
    line.split('|').all(|part| {
        let part = part.trim();
        let part = part.strip_prefix(':').unwrap_or(part);
        let part = part.strip_suffix(':').unwrap_or(part);
        !part.is_empty() && part.bytes().all(|b| b == b'-')
    })
}

/// `<!-- table: ... -->`: what it says.
fn options_of(line: &str) -> Option<&str> {
    let inside = line.trim().strip_prefix("<!--")?.trim_start().strip_prefix("table:")?;
    Some(inside.strip_suffix("-->")?.trim())
}

/// `\d{1,3}(\.\d+)?`: a width in mm.
fn is_width(word: &str) -> bool {
    let (whole, part) = word.split_once('.').unwrap_or((word, "1"));
    (1..=3).contains(&whole.len())
        && whole.bytes().all(|b| b.is_ascii_digit())
        && !part.is_empty()
        && part.bytes().all(|b| b.is_ascii_digit())
}

/// The table that begins in line `i`.
pub fn table_at(lines: &[&str], i: usize) -> Option<Placed> {
    let options = options_of(lines[i]);
    let start = if options.is_some() { i + 1 } else { i };
    if start + 1 >= lines.len() || !lines[start].contains('|') || !lines[start + 1].contains('|') || !is_rule(lines[start + 1]) {
        return None;
    }
    let mut texts = vec![split_row(lines[start])];
    let mut end = start + 2;
    while end < lines.len() && lines[end].contains('|') {
        texts.push(split_row(lines[end]));
        end += 1;
    }
    let width = texts.iter().map(Vec::len).max().unwrap_or(0);
    if width == 0 {
        return None;
    }
    for row in &mut texts {
        row.resize(width, String::new());
    }
    let words: Vec<&str> = options.map(|o| o.split_whitespace().collect()).unwrap_or_default();
    let widths: Vec<Option<f64>> =
        words.iter().filter(|w| **w == "*" || is_width(w)).map(|w| w.parse::<f64>().ok().filter(|&w| w != 0.0)).collect();
    let rules = split_row(lines[start + 1]);
    let align = |rule: Option<&String>| match rule {
        Some(rule) if rule.ends_with(':') && rule.starts_with(':') => Align::Center,
        Some(rule) if rule.ends_with(':') => Align::Right,
        _ => Align::Left,
    };
    let place = words.iter().find_map(|w| match *w {
        "center" => Some(Align::Center),
        "right" => Some(Align::Right),
        _ => None,
    });
    Some(Placed {
        start: i,
        end,
        model: Model {
            rows: cells_of(&texts),
            aligns: (0..width).map(|c| align(rules.get(c))).collect(),
            widths: (0..width).map(|c| widths.get(c).copied().flatten()).collect(),
            header: !words.contains(&"noheader"),
            place: place.unwrap_or_default(),
            spot: words.iter().filter(|w| crate::frames::says_place(w)).map(|&w| w.to_owned()).collect(),
        },
    })
}

/// The cells of the texts of a table: `<<` and `^^` join a cell to the one at the left or above, when they make a
/// rectangle.
fn cells_of(texts: &[Vec<String>]) -> Vec<Vec<Option<Cell>>> {
    let (height, width) = (texts.len(), texts[0].len());
    let mut owner = vec![vec![(0, 0); width]; height];
    let mut members: Vec<Vec<(usize, usize)>> = vec![Vec::new(); height * width];
    for (r, row) in texts.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            owner[r][c] = if text == CELL_LEFT && c > 0 {
                owner[r][c - 1]
            } else if text == CELL_UP && r > 0 {
                owner[r - 1][c]
            } else {
                (r, c)
            };
            let (or, oc) = owner[r][c];
            members[or * width + oc].push((r, c));
        }
    }
    let mut rows = vec![vec![None; width]; height];
    for places in members.iter().filter(|places| !places.is_empty()) {
        let (r, c) = places[0];
        let down = places.iter().map(|p| p.0).max().unwrap_or(r) - r + 1;
        let across = places.iter().map(|p| p.1).max().unwrap_or(c) - c + 1;
        let whole = down * across == places.len();
        for &(a, b) in places {
            rows[a][b] = (!whole).then(Cell::blank);
        }
        let text = &texts[r][c];
        let text = if text == CELL_LEFT || text == CELL_UP { String::new() } else { lines_of(text) };
        let (across, down) = if whole { (across, down) } else { (1, 1) };
        rows[r][c] = Some(Cell { text, across, down });
    }
    rows
}

/// `^ {0,3}(```|~~~)`: the mark of a fence.
fn fence_mark(line: &str) -> Option<&'static str> {
    let spaces = line.bytes().take_while(|&b| b == b' ').count();
    let rest = &line[spaces..];
    (spaces <= 3).then(|| ["```", "~~~"].into_iter().find(|mark| rest.starts_with(mark))).flatten()
}

/// Every table of a text, but those in fences.
pub fn tables_of(text: &str) -> Vec<Placed> {
    let lines: Vec<&str> = text.split('\n').collect();
    let (mut found, mut fence, mut i) = (Vec::new(), None, 0);
    while i < lines.len() {
        let mark = fence_mark(lines[i]);
        if let Some(mark) = mark
            && (fence.is_none() || fence == Some(mark))
        {
            fence = if fence.is_some() { None } else { Some(mark) };
        }
        if fence.is_none()
            && mark.is_none()
            && let Some(table) = table_at(&lines, i)
        {
            i = table.end;
            found.push(table);
            continue;
        }
        i += 1;
    }
    found
}

/// Lines put into the text after the line of the cursor, with blank lines around them.
pub fn put_lines(text: &str, cursor: usize, put: &[String]) -> String {
    let cursor = (0..=cursor.min(text.len())).rev().find(|&i| text.is_char_boundary(i)).unwrap_or(0);
    let mut lines: Vec<&str> = text.split('\n').collect();
    let at = if text.trim().is_empty() { 0 } else { text[..cursor].matches('\n').count() + 1 };
    let mut new: Vec<&str> = Vec::new();
    if at > 0 && !lines[at - 1].trim().is_empty() {
        new.push("");
    }
    new.extend(put.iter().map(String::as_str));
    if lines.get(at).is_some_and(|line| !line.trim().is_empty()) {
        new.push("");
    }
    lines.splice(at..at, new);
    lines.join("\n")
}

// ---- from other programs ------------------------------------------------------------------------------------------

/// A number as a spreadsheet shows it: `-1 234,5 %`.
fn numeric(text: &str) -> bool {
    let text = text.trim();
    let text = text.strip_prefix(['-', '+', '−']).unwrap_or(text);
    let tail = |rest: &str| {
        let rest = match rest.strip_prefix(['.', ',']) {
            Some(fraction) => {
                let digits = fraction.bytes().take_while(u8::is_ascii_digit).count();
                if digits == 0 {
                    return false;
                }
                &fraction[digits..]
            }
            None => rest,
        };
        let rest = rest.trim_start();
        rest.strip_prefix(['%', '₽', '$', '€']).unwrap_or(rest).is_empty()
    };
    for (k, c) in text.char_indices() {
        if !(c.is_ascii_digit() || c.is_whitespace()) {
            break;
        }
        if c.is_ascii_digit() && tail(&text[k + 1..]) {
            return true;
        }
    }
    false
}

/// A table of the texts of cells: a header when the first row looks like one, numbers at the right.
fn from_texts(texts: &[Vec<String>]) -> Model {
    let width = texts.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let mut m = Model::new(texts.len(), width);
    for (r, row) in texts.iter().enumerate() {
        for (c, text) in row.iter().enumerate() {
            m.rows[r][c] = Some(Cell::with(text.trim()));
        }
    }
    let first: Vec<&String> = texts[0].iter().filter(|text| !text.trim().is_empty()).collect();
    m.header =
        texts.len() > 2 && first.len() > 1 && first.len() as f64 >= 0.6 * width as f64 && !first.iter().any(|text| numeric(text));
    let skip = usize::from(m.header);
    m.aligns = (0..width)
        .map(|c| {
            let filled: Vec<&str> = texts[skip..]
                .iter()
                .map(|row| row.get(c).map_or("", String::as_str))
                .filter(|text| !text.trim().is_empty())
                .collect();
            let numbers = filled.iter().filter(|text| numeric(text)).count();
            if !filled.is_empty() && numbers as f64 > 0.6 * filled.len() as f64 { Align::Right } else { Align::Left }
        })
        .collect();
    m
}

/// A quoted cell of a spreadsheet at the start: its text and length.
fn quoted(s: &str) -> Option<(String, usize)> {
    let rest = s.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((k, c)) = chars.next() {
        if c != '"' {
            out.push(c);
            continue;
        }
        let after = &rest[k + 1..];
        if after.starts_with('"') {
            out.push('"');
            chars.next();
            continue;
        }
        return (after.is_empty() || after.starts_with(['\t', '\n'])).then_some((out, k + 2));
    }
    None
}

fn unix_lines(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Cells as a spreadsheet copies them: tabs between, quotes around those with line ends.
pub fn parse_tabs(text: &str) -> Vec<Vec<String>> {
    let source = unix_lines(text);
    let source = source.strip_suffix('\n').unwrap_or(&source);
    let (mut rows, mut i) = (vec![Vec::new()], 0);
    loop {
        let cell = match quoted(&source[i..]) {
            Some((cell, length)) => {
                i += length;
                cell
            }
            None => {
                let end = source[i..].find(['\t', '\n']).map_or(source.len(), |e| i + e);
                let cell = source[i..end].to_owned();
                i = end;
                cell
            }
        };
        rows.last_mut().expect("a row").push(cell);
        if i >= source.len() {
            return rows;
        }
        if source.as_bytes()[i] == b'\n' {
            rows.push(Vec::new());
        }
        i += 1;
    }
}

/// `\d{1,3}[.)]` or a bullet at the start: its length.
fn list_mark(s: &str) -> Option<usize> {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&digits) && matches!(s.as_bytes().get(digits), Some(b'.' | b')')) {
        return Some(digits + 1);
    }
    let c = s.chars().next()?;
    "•·o▪–—*-".contains(c).then(|| c.len_utf8())
}

/// Numbered lines of a word processor have tabs, too.
fn list_like(rows: &[Vec<String>]) -> bool {
    rows[0].len() == 2
        && rows.iter().all(|row| {
            let first = row[0].trim();
            first.is_empty() || list_mark(first) == Some(first.len())
        })
}

/// A list item with a tab after its mark: the mark of Markdown.
fn list_tab(line: &str) -> String {
    let lead = line.len() - line.trim_start().len();
    let rest = &line[lead..];
    match list_mark(rest) {
        Some(n) if rest[n..].starts_with('\t') => {
            let mark = if rest.as_bytes()[0].is_ascii_digit() { &rest[..n] } else { "-" };
            format!("{}{mark} {}", &line[..lead], &rest[n + 1..])
        }
        _ => line.to_owned(),
    }
}

/// Text with tables in it, ready for the editor, and how many tables; none when there is no table.
pub fn pasted_text(text: &str) -> Option<(String, usize)> {
    if !text.contains('\t') {
        return None;
    }
    let whole = parse_tabs(text);
    let width = whole[0].len();
    if whole.len() * width > 1 && width > 1 && whole.iter().all(|row| row.len() == width) && !list_like(&whole) {
        return Some((from_texts(&whole).write().join("\n"), 1));
    }
    let source = unix_lines(text);
    let lines: Vec<&str> = source.split('\n').collect();
    let (mut out, mut tables, mut i) = (Vec::new(), 0, 0);
    while i < lines.len() {
        let n = lines[i].split('\t').count();
        let mut j = i;
        while j < lines.len() && n > 1 && lines[j].split('\t').count() == n {
            j += 1;
        }
        let rows: Vec<Vec<String>> = lines[i..j].iter().map(|line| line.split('\t').map(str::to_owned).collect()).collect();
        if rows.len() > 1 && !list_like(&rows) {
            out.push(String::new());
            out.extend(from_texts(&rows).write());
            out.push(String::new());
            tables += 1;
            i = j;
        } else {
            out.push(list_tab(lines[i]).replace('\t', " "));
            i += 1;
        }
    }
    if tables == 0 {
        return None;
    }
    let mut joined = out.join("\n");
    while joined.contains("\n\n\n") {
        joined = joined.replace("\n\n\n", "\n\n");
    }
    Some((joined.trim().to_owned(), tables))
}

// ---- the dialog ---------------------------------------------------------------------------------------------------

/// Pixels of a column without a width.
const COLUMN: f32 = 150.0;
/// Pixels of a millimetre of a column's width, as on the page.
const PER_MM: f32 = 3.4;
/// The row of widths and the column of row numbers.
const HEAD: f32 = 34.0;
const NUMBERS: f32 = 34.0;
/// Between cells.
const GAP: f32 = 2.0;
/// Of a cell: the size of its letters, a line of them and the room around.
const LETTERS: f32 = 14.0;
const LINE: f32 = 19.0;
const PAD: f32 = 7.0;

/// The editor of one table: its cells, what is chosen and the steps back.
pub struct Dialog {
    model: Model,
    /// Lines of the table in the text, `start..end`; none for a new table.
    pub lines: Option<(usize, usize)>,
    from: (usize, usize),
    to: (usize, usize),
    history: Vec<Model>,
    /// The editors of the cells, where a cell begins.
    editors: Vec<Vec<Option<text_editor::Content>>>,
    /// The chosen cell was typed in: one step back for all of it.
    touched: bool,
    /// The width fields as typed.
    widths: Vec<String>,
    /// The column whose width was typed last: one step back for all of it.
    typing_width: Option<usize>,
    /// The place of its own that the table had, as its words; none if it stands in the text.
    spot: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Cell(usize, usize, text_editor::Action),
    /// An arrow at the top or the bottom of a cell: to the next cell up or down.
    Leave(usize, usize, Step),
    Column(usize),
    Row(usize),
    Width(usize, String),
    Tool(Tool),
    Header(bool),
    /// Whether it keeps its own place on the sheet or goes back into the text.
    Free(bool),
    Undo,
    Save,
    Remove,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Up,
    Down,
}

/// The buttons of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    ColumnBefore,
    ColumnAfter,
    ColumnLeft,
    ColumnRight,
    ColumnDelete,
    RowAbove,
    RowBelow,
    RowUp,
    RowDown,
    RowDelete,
    Merge,
    Split,
    Text(Align),
}

/// What the window does after a message of the dialog.
pub enum Outcome {
    Stay(Task<Msg>),
    /// Not done: the key of why.
    Refused(&'static str),
    /// The lines of the table, to be put into the text.
    Save(Vec<String>),
    Remove,
    Cancel,
}

fn cell_id(r: usize, c: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("table-{r}-{c}"))
}

/// The text of an editor, without the line end the editor adds.
fn text_of(content: &text_editor::Content) -> String {
    let mut text = content.text();
    if text.ends_with('\n') {
        text.pop();
    }
    text
}

impl Dialog {
    pub fn new(model: Model, lines: Option<(usize, usize)>) -> Self {
        let mut d = Self {
            spot: model.spot.clone(),
            model,
            lines,
            from: (0, 0),
            to: (0, 0),
            history: Vec::new(),
            editors: Vec::new(),
            touched: false,
            widths: Vec::new(),
            typing_width: None,
        };
        d.rebuild();
        d
    }

    /// The first cell, ready to be typed in.
    pub fn start(&self) -> Task<Msg> {
        iced::widget::operation::focus(cell_id(0, 0))
    }

    fn rebuild(&mut self) {
        let row = |row: &Vec<Option<Cell>>| {
            row.iter().map(|cell| cell.as_ref().map(|c| text_editor::Content::with_text(&c.text))).collect()
        };
        self.editors = self.model.rows.iter().map(row).collect();
        self.widths = self.model.widths.iter().map(|w| w.map(|w| format!("{w}")).unwrap_or_default()).collect();
        self.touched = false;
        self.typing_width = None;
    }

    fn area(&self) -> Area {
        self.model.whole_area(Area::between(self.from, self.to))
    }

    fn focus(&self, spot: (usize, usize)) -> Task<Msg> {
        let (r, c) = self.model.owner(spot.0, spot.1);
        iced::widget::operation::focus(cell_id(r, c))
    }

    fn choose(&mut self, from: (usize, usize), to: (usize, usize), extend: bool) {
        if !extend {
            self.from = from;
        }
        self.to = to;
        self.touched = false;
        self.typing_width = None;
    }

    /// A change of the whole table: a step back of its own, then the cell to go on in.
    fn change(&mut self, work: impl FnOnce(&Model, Area) -> Result<Model, Refusal>, focus: Option<(usize, usize)>) -> Outcome {
        let after = match work(&self.model, self.area()) {
            Ok(after) => after,
            Err(Refusal::SplitFirst) => return Outcome::Refused("tableSplitFirst"),
        };
        if after.cells() > MOST_CELLS {
            return Outcome::Refused("tableLarge");
        }
        self.history.push(std::mem::replace(&mut self.model, after));
        let (h, w) = (self.model.rows.len(), self.model.columns());
        let keep = |(r, c): (usize, usize)| (r.min(h - 1), c.min(w - 1));
        self.from = keep(focus.unwrap_or(self.from));
        self.to = keep(focus.unwrap_or(self.to));
        self.rebuild();
        Outcome::Stay(self.focus(self.from))
    }

    pub fn update(&mut self, msg: Msg, shift: bool) -> Outcome {
        let none = || Outcome::Stay(Task::none());
        match msg {
            Msg::Cell(r, c, action) => {
                if let text_editor::Action::Edit(text_editor::Edit::Paste(pasted)) = &action {
                    let texts = parse_tabs(pasted);
                    if texts.len() * texts[0].len() >= 2 && texts.iter().any(|row| row.len() > 1) {
                        return self.change(|m, _| Ok(m.fill(r, c, &texts)), Some((r, c)));
                    }
                }
                if matches!(action, text_editor::Action::Click(_)) && (self.from, self.to) != ((r, c), (r, c)) {
                    self.choose((r, c), (r, c), shift);
                    if shift {
                        return none();
                    }
                }
                let edits = action.is_edit();
                if edits && !self.touched {
                    self.history.push(self.model.clone());
                    self.touched = true;
                }
                let Some(content) = self.editors.get_mut(r).and_then(|row| row.get_mut(c)).and_then(Option::as_mut) else {
                    return none();
                };
                content.perform(action);
                if edits {
                    let text = text_of(content);
                    if let Some(cell) = self.model.rows[r][c].as_mut() {
                        cell.text = text;
                    }
                }
                none()
            }
            Msg::Leave(r, c, step) => {
                let down = self.model.rows[r][c].as_ref().map_or(1, |cell| cell.down);
                let row = match step {
                    Step::Up => r.checked_sub(1),
                    Step::Down => Some(r + down).filter(|&row| row < self.model.rows.len()),
                };
                let Some(row) = row else { return none() };
                let spot = self.model.owner(row, c);
                self.choose(spot, spot, false);
                Outcome::Stay(self.focus(spot))
            }
            Msg::Column(c) => {
                let last = self.model.rows.len() - 1;
                self.choose((0, c), (last, c), shift);
                none()
            }
            Msg::Row(r) => {
                let last = self.model.columns() - 1;
                self.choose((r, 0), (r, last), shift);
                none()
            }
            Msg::Width(c, typed) => {
                let width = typed.trim().replace(',', ".").parse::<f64>().ok().filter(|&w| w >= 5.0).map(|w| w.min(400.0));
                if self.typing_width != Some(c) {
                    self.history.push(self.model.clone());
                    self.typing_width = Some(c);
                }
                self.widths[c] = typed;
                self.model.widths[c] = width;
                none()
            }
            Msg::Tool(tool) => self.tool(tool),
            Msg::Header(on) => {
                self.history.push(self.model.clone());
                self.model.header = on;
                none()
            }
            Msg::Free(on) => {
                self.history.push(self.model.clone());
                self.model.spot = if on { self.spot.clone() } else { Vec::new() };
                none()
            }
            Msg::Undo => {
                let Some(before) = self.history.pop() else { return none() };
                self.model = before;
                self.from = (0, 0);
                self.to = (0, 0);
                self.rebuild();
                Outcome::Stay(self.focus((0, 0)))
            }
            Msg::Save => Outcome::Save(self.model.write()),
            Msg::Remove => Outcome::Remove,
            Msg::Cancel => Outcome::Cancel,
        }
    }

    fn tool(&mut self, tool: Tool) -> Outcome {
        let Area { r0, c0, r1, c1 } = self.area();
        let each = |from: usize, to: usize, work: fn(&Model, usize) -> Model| {
            move |m: &Model, _: Area| Ok((from..=to).rev().fold(m.clone(), |m, k| work(&m, k)))
        };
        match tool {
            Tool::ColumnBefore => self.change(|m, _| Ok(m.insert_column(c0)), Some((r0, c0))),
            Tool::ColumnAfter => self.change(|m, _| Ok(m.insert_column(c1 + 1)), Some((r0, c1 + 1))),
            Tool::ColumnLeft => self.change(|m, _| m.move_column(c0, c0.wrapping_sub(1)), Some((r0, c0.saturating_sub(1)))),
            Tool::ColumnRight => self.change(|m, _| m.move_column(c0, c0 + 1), Some((r0, c0 + 1))),
            Tool::ColumnDelete => self.change(each(c0, c1, Model::delete_column), Some((r0, c0))),
            Tool::RowAbove => self.change(|m, _| Ok(m.insert_row(r0)), Some((r0, c0))),
            Tool::RowBelow => self.change(|m, _| Ok(m.insert_row(r1 + 1)), Some((r1 + 1, c0))),
            Tool::RowUp => self.change(|m, _| m.move_row(r0, r0.wrapping_sub(1)), Some((r0.saturating_sub(1), c0))),
            Tool::RowDown => self.change(|m, _| m.move_row(r0, r0 + 1), Some((r0 + 1, c0))),
            Tool::RowDelete => self.change(each(r0, r1, Model::delete_row), Some((r0, c0))),
            Tool::Merge => self.change(|m, a| Ok(m.merge(a)), Some((r0, c0))),
            Tool::Split => self.change(|m, a| Ok(m.split(a)), Some((r0, c0))),
            Tool::Text(align) => self.change(
                |m, _| {
                    let mut out = m.clone();
                    out.aligns[c0..=c1].fill(align);
                    Ok(out)
                },
                None,
            ),
        }
    }

    pub fn view(&self, lang: Lang, look: Look) -> Element<'_, Msg> {
        let m = &self.model;
        let (h, w) = (m.rows.len(), m.columns());
        let area = self.area();
        let Area { r0, c0, r1, c1 } = area;
        let many = r0 != r1 || c0 != c1;
        let soft = look.soft();
        let tool = |key: &str, t: Tool, off: bool| -> Element<'_, Msg> {
            button(text(lang.t(key)).size(12))
                .padding([4, 9])
                .style(look::quiet(look))
                .on_press_maybe((!off).then_some(Msg::Tool(t)))
                .into()
        };
        let group = |key: &str, tools: Vec<Element<'static, Msg>>| -> Element<'static, Msg> {
            let mut items = vec![text(lang.t(key)).size(12).color(soft).into()];
            items.extend(tools);
            row(items).spacing(4).align_y(Center).into()
        };
        let cell = m.rows[r0][c0].as_ref();
        let merge_off = (r0 == r1 && c0 == c1) || cell.is_some_and(|x| x.down == r1 - r0 + 1 && x.across == c1 - c0 + 1);
        let tools = row![
            group(
                "tableColumns",
                vec![
                    tool("tableBefore", Tool::ColumnBefore, false),
                    tool("tableAfter", Tool::ColumnAfter, false),
                    tool("tableToLeft", Tool::ColumnLeft, c0 != c1 || c0 == 0),
                    tool("tableToRight", Tool::ColumnRight, c0 != c1 || c1 == w - 1),
                    tool("tableDelete", Tool::ColumnDelete, c1 - c0 + 1 >= w),
                ]
            ),
            group(
                "tableRows",
                vec![
                    tool("tableAbove", Tool::RowAbove, false),
                    tool("tableBelow", Tool::RowBelow, false),
                    tool("tableUp", Tool::RowUp, r0 != r1 || r0 == 0),
                    tool("tableDown", Tool::RowDown, r0 != r1 || r1 == h - 1),
                    tool("tableDelete", Tool::RowDelete, r1 - r0 + 1 >= h),
                ]
            ),
            group(
                "tableCells",
                vec![tool("tableMerge", Tool::Merge, merge_off), tool("tableSplit", Tool::Split, !m.has_merged(area))]
            ),
            group(
                "tableText",
                vec![
                    tool("tableLeft", Tool::Text(Align::Left), false),
                    tool("tableCenter", Tool::Text(Align::Center), false),
                    tool("tableRight", Tool::Text(Align::Right), false),
                ]
            ),
            button(text(lang.t("tableUndo")).size(12))
                .padding([4, 9])
                .style(look::quiet(look))
                .on_press_maybe((!self.history.is_empty()).then_some(Msg::Undo)),
        ]
        .spacing(16)
        .wrap()
        .vertical_spacing(8);

        // where the columns and rows stand
        let widths: Vec<f32> = m.widths.iter().map(|w| w.map_or(COLUMN, |w| (w as f32 * PER_MM).max(48.0))).collect();
        let span = |sizes: &[f32], from: usize, n: usize| sizes[from..from + n].iter().sum::<f32>() + GAP * (n - 1) as f32;
        let heights = self.heights(&widths);
        let xs = starts(NUMBERS, &widths);
        let ys = starts(HEAD, &heights);
        let (total_w, total_h) = (xs[w - 1] + widths[w - 1] + 1.0, ys[h - 1] + heights[h - 1] + 1.0);
        let mut layers: Vec<Element<'_, Msg>> = Vec::new();
        let head = |label: String, message: Msg| {
            button(text(label).size(11).center()).padding([2, 4]).style(look::quiet(look)).on_press(message)
        };
        for c in 0..w {
            let field = text_input(&lang.t("tableAuto"), &self.widths[c])
                .on_input(move |typed| Msg::Width(c, typed))
                .size(12)
                .padding([3, 5])
                .style(look::input(look));
            let top = row![head(format!("{}", c + 1), Msg::Column(c)), field].spacing(4).align_y(Center);
            layers.push(pin(container(top).width(widths[c]).height(HEAD).center_y(HEAD)).x(xs[c]).y(0.0).into());
        }
        for r in 0..h {
            layers.push(pin(head(format!("{}", r + 1), Msg::Row(r)).width(NUMBERS).height(heights[r])).x(0.0).y(ys[r]).into());
        }
        let line = look.line();
        for (r, cells) in m.rows.iter().enumerate() {
            for (c, cell) in cells.iter().enumerate() {
                let (Some(cell), Some(Some(content))) = (cell, self.editors.get(r).and_then(|row| row.get(c))) else { continue };
                let on = many && area.contains(r, c);
                let at = content.cursor().position.line;
                let (top, bottom) = (at == 0, at + 1 >= content.line_count());
                let editor =
                    text_editor(content)
                        .id(cell_id(r, c))
                        .on_action(move |action| Msg::Cell(r, c, action))
                        .size(LETTERS)
                        .padding(PAD)
                        .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
                        .width(span(&widths, c, cell.across))
                        .height(span(&heights, r, cell.down))
                        .key_binding(move |press| {
                            // every cell is asked about every key, whichever has the keyboard
                            let here = matches!(press.status, text_editor::Status::Focused { .. });
                            let plain = here && !(press.modifiers.shift() || press.modifiers.alt() || press.modifiers.command());
                            match press.key {
                                Key::Named(Named::ArrowUp) if plain && top => {
                                    Some(text_editor::Binding::Custom(Msg::Leave(r, c, Step::Up)))
                                }
                                Key::Named(Named::ArrowDown) if plain && bottom => {
                                    Some(text_editor::Binding::Custom(Msg::Leave(r, c, Step::Down)))
                                }
                                _ => text_editor::Binding::from_key_press(press),
                            }
                        })
                        .style(move |theme: &iced::Theme, status| {
                            let base = text_editor::default(theme, status);
                            let accent = theme.palette().primary;
                            let tint = accent.scale_alpha(0.12);
                            let focused = matches!(status, text_editor::Status::Focused { .. });
                            text_editor::Style {
                                background: if on { tint.into() } else { look.field().into() },
                                border: iced::Border::default()
                                    .color(if focused || on { accent } else { line })
                                    .width(if focused { 2.0 } else { 1.0 }),
                                ..base
                            }
                        });
                layers.push(pin(editor).x(xs[c]).y(ys[r]).into());
            }
        }
        let grid = stack(layers).width(total_w).height(total_h);
        let grid = scrollable(grid)
            .direction(scrollable::Direction::Both {
                vertical: scrollable::Scrollbar::new().width(5).scroller_width(5).margin(2),
                horizontal: scrollable::Scrollbar::new().width(5).scroller_width(5).margin(2),
            })
            .style(look::scroll(look))
            .height(Length::Shrink);
        let foot = row![
            button(text(lang.t("tableRemove")).size(13)).padding([7, 14]).style(look::quiet(look)).on_press(Msg::Remove),
            Space::new().width(Fill),
            button(text(lang.t("tableCancel")).size(13)).padding([7, 14]).style(look::quiet(look)).on_press(Msg::Cancel),
            button(text(lang.t("tableSave")).size(13)).padding([7, 18]).style(look::main).on_press(Msg::Save),
        ]
        .spacing(8)
        .align_y(Center);
        let hint = lang.own(
            "Над столбцами их ширина в миллиметрах. Несколько ячеек: щёлкните с Shift или по номеру строки и столбца. Ячейки из Excel можно вставить прямо в ячейку.",
            "Above the columns: their width in millimetres. Several cells: click with Shift, or on the number of a row or column. Cells of a spreadsheet can be pasted into a cell.",
        );
        let body = column![
            row![
                text(lang.t("tableTitle")).size(19).width(Fill),
                button(text(lang.t("close")).size(14)).padding([8, 16]).style(look::quiet(look)).on_press(Msg::Cancel),
            ]
            .align_y(Center),
            tools,
            container(grid).max_height(460.0),
            checkbox(m.header).label(lang.t("tableHeader")).text_size(13).on_toggle(Msg::Header),
            (!self.spot.is_empty()).then(|| {
                let label = lang.own(
                    "Стоит на своём месте листа. Без галочки вернётся в текст",
                    "Stands at a place of its own. Without the tick it goes back into the text",
                );
                checkbox(!m.spot.is_empty()).label(label).text_size(13).on_toggle(Msg::Free)
            }),
            text(hint).size(12).color(soft),
            foot,
        ]
        .spacing(12);
        container(body).padding(22).max_width(1120).style(look::dialog(look)).into()
    }

    /// The heights of the rows: what the texts of their cells need, as they wrap.
    fn heights(&self, widths: &[f32]) -> Vec<f32> {
        let m = &self.model;
        let lines = |text: &str, width: f32| {
            let per_line = ((width - 2.0 * PAD) / (LETTERS * 0.56)).max(1.0) as usize;
            text.split('\n').map(|line| line.chars().count().div_ceil(per_line).max(1)).sum::<usize>()
        };
        let need = |text: &str, width: f32| lines(text, width) as f32 * LINE + 2.0 * PAD;
        let mut heights = vec![LINE + 2.0 * PAD; m.rows.len()];
        let width_of = |c: usize, across: usize| widths[c..c + across].iter().sum::<f32>() + GAP * (across - 1) as f32;
        for (r, row) in m.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                if let Some(cell) = cell.as_ref().filter(|cell| cell.down == 1) {
                    heights[r] = heights[r].max(need(&cell.text, width_of(c, cell.across)));
                }
            }
        }
        // a merged cell that needs more than its rows give: its last row grows
        for (r, row) in m.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                if let Some(cell) = cell.as_ref().filter(|cell| cell.down > 1) {
                    let has = heights[r..r + cell.down].iter().sum::<f32>() + GAP * (cell.down - 1) as f32;
                    let short = need(&cell.text, width_of(c, cell.across)) - has;
                    if short > 0.0 {
                        heights[r + cell.down - 1] += short;
                    }
                }
            }
        }
        heights
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vecscribe_text::model::Kind;
    use vecscribe_text::plain::parse_plain;

    fn model(text: &str) -> Model {
        tables_of(text).remove(0).model
    }

    fn show(m: &Model) -> String {
        m.write().join("\n")
    }

    fn texts(m: &Model) -> Vec<Vec<Option<String>>> {
        m.rows.iter().map(|row| row.iter().map(|cell| cell.as_ref().map(|c| c.text.clone())).collect()).collect()
    }

    const FULL: &str =
        "<!-- table: 20 * 35 noheader -->\n| a | b | c |\n|---|:-:|--:|\n| one<br>two | << | x\\|y |\n| ^^ | << | 5 |";

    #[test]
    fn everything_a_table_can_say_is_read_and_written_back() {
        let m = model(FULL);
        assert_eq!(
            texts(&m),
            [
                [Some("a"), Some("b"), Some("c")].map(|t| t.map(str::to_owned)).to_vec(),
                [Some("one\ntwo"), None, Some("x|y")].map(|t| t.map(str::to_owned)).to_vec(),
                [None, None, Some("5")].map(|t| t.map(str::to_owned)).to_vec(),
            ]
        );
        assert_eq!((m.rows[1][0].as_ref().map(|c| (c.down, c.across))), Some((2, 2)));
        assert_eq!((m.widths.clone(), m.header), (vec![Some(20.0), None, Some(35.0)], false));
        assert_eq!(m.aligns, [Align::Left, Align::Center, Align::Right]);
        assert_eq!(model(&show(&m)), m);
        let centred = model("<!-- table: center -->\n| a |\n|---|\n| b |");
        assert_eq!(centred.place, Align::Center);
        assert_eq!(show(&centred.insert_row(1)).lines().next(), Some("<!-- table: center -->"), "the place is kept");
        let free = model("<!-- table: 20 x=30 y=40.5 sheet=2 noheader -->\n| a |\n|---|\n| b |");
        assert_eq!(free.widths, [Some(20.0)]);
        let first = "<!-- table: 20 x=30 y=40.5 sheet=2 noheader -->";
        assert_eq!(show(&free.insert_row(1)).lines().next(), Some(first), "so is one of its own");
        let mut dialog = Dialog::new(free, Some((0, 4)));
        for (on, line) in [(false, "<!-- table: 20 noheader -->"), (true, first)] {
            let _ = dialog.update(Msg::Free(on), false);
            assert_eq!(show(&dialog.model).lines().next(), Some(line));
        }
        assert!(tables_of("a | b\nc | d\n\n```\n| a | b |\n|---|---|\n```").is_empty());
        assert!(tables_of("|\n|-|\n|").is_empty(), "no cells");
    }

    /// A random table in the text, as the page's test makes them.
    struct Lcg(u64);

    impl Lcg {
        fn below(&mut self, n: usize) -> usize {
            self.0 = (self.0 * 1_103_515_245 + 12_345) % 2_147_483_648;
            (self.0 / 65_536) as usize % n
        }
    }

    #[test]
    fn the_editor_reads_tables_as_the_note_does() {
        let mut rnd = Lcg(11);
        let words = ["a", "b c", "x\\|y", "1", "", "<<", "^^", "q<br>w"];
        let mut sources = vec![FULL.to_owned()];
        for _ in 0..60 {
            let (n, m) = (rnd.below(5) + 1, rnd.below(5) + 1);
            let rows: Vec<String> = (0..m)
                .map(|_| format!("| {} |", (0..n).map(|_| words[rnd.below(words.len())]).collect::<Vec<_>>().join(" | ")))
                .collect();
            let options = ["", "noheader", &vec!["20"; n].join(" ")][rnd.below(3)].to_owned();
            let mut lines = vec![rows[0].clone(), format!("|{}", "---|".repeat(n))];
            lines.extend(rows[1..].iter().cloned());
            let head = if options.is_empty() { String::new() } else { format!("<!-- table: {options} -->\n") };
            sources.push(head + &lines.join("\n"));
        }
        for source in &sources {
            let first = model(source);
            assert_eq!(model(&show(&first)), first, "{source}");
            let blocks = parse_plain(source).expect("read");
            let Some(Kind::Table(table)) = blocks.iter().map(|b| &b.kind).find(|k| matches!(k, Kind::Table(_))) else {
                panic!("no table in {source}")
            };
            let theirs: Vec<Vec<Option<String>>> =
                table.rows.iter().map(|row| row.iter().map(|c| c.as_ref().map(|c| c.text())).collect()).collect();
            assert_eq!(texts(&first), theirs, "{source}");
            for (mine, theirs) in first.rows.iter().flatten().zip(table.rows.iter().flatten()) {
                assert_eq!(mine.as_ref().map(|c| (c.across, c.down)), theirs.as_ref().map(|c| (c.across, c.down)), "{source}");
            }
            assert_eq!((first.widths.clone(), first.header), (table.widths.clone(), table.header > 0), "{source}");
        }
    }

    #[test]
    fn columns_and_rows_are_edited_as_on_the_page() {
        let start = model("| a | b | c |\n|---|:-:|--:|\n| d | << | f |\n| g | h | i |");
        let area = |r0, c0, r1, c1| Area { r0, c0, r1, c1 };
        let done = [
            start.insert_column(1),
            start.insert_column(0),
            start.delete_column(0),
            start.delete_column(2),
            start.insert_row(2),
            start.delete_row(1),
            start.delete_row(1).move_column(0, 1).expect("moved"),
            start.move_row(1, 2).expect("moved"),
            start.merge(area(1, 1, 2, 1)),
            start.split(area(1, 0, 1, 0)),
            start.merge(area(0, 2, 2, 2)),
            start.fill(2, 2, &[vec!["1".into(), "2".into()], vec!["3".into(), "4".into()]]),
        ];
        let want = [
            "| a |   | b | c |\n| --- | --- | :-: | --: |\n| d | << | << | f |\n| g |   | h | i |",
            "|   | a | b | c |\n| --- | --- | :-: | --: |\n|   | d | << | f |\n|   | g | h | i |",
            "| b | c |\n| :-: | --: |\n| d | f |\n| h | i |",
            "| a | b |\n| --- | :-: |\n| d | << |\n| g | h |",
            "| a | b | c |\n| --- | :-: | --: |\n| d | << | f |\n|   |   |   |\n| g | h | i |",
            "| a | b | c |\n| --- | :-: | --: |\n| g | h | i |",
            "| b | a | c |\n| :-: | --- | --: |\n| h | g | i |",
            "| a | b | c |\n| --- | :-: | --: |\n| g | h | i |\n| d | << | f |",
            "| a | b | c |\n| --- | :-: | --: |\n| d<br>g<br>h | << | f |\n| ^^ | << | i |",
            "| a | b | c |\n| --- | :-: | --: |\n| d |   | f |\n| g | h | i |",
            "| a | b | c<br>f<br>i |\n| --- | :-: | --: |\n| d | << | ^^ |\n| g | h | ^^ |",
            "| a | b | c |   |\n| --- | :-: | --: | --- |\n| d | << | f |   |\n| g | h | 1 | 2 |\n|   |   | 3 | 4 |",
        ];
        for (i, (m, want)) in done.iter().zip(want).enumerate() {
            assert_eq!(show(m), want, "change {i}");
        }
        assert_eq!(start.move_column(1, 2), Err(Refusal::SplitFirst), "half of a merged cell");
    }

    #[test]
    fn editing_never_breaks_a_table() {
        let mut rnd = Lcg(5);
        let mut m = Model::new(3, 3);
        for step in 0..3000 {
            let (h, w) = (m.rows.len(), m.columns());
            let (r, c) = (rnd.below(h), rnd.below(w));
            let (r1, c1) = ((r + rnd.below(3)).min(h - 1), (c + rnd.below(3)).min(w - 1));
            let area = Area { r0: r, c0: c, r1, c1 };
            m = match rnd.below(8) {
                0 => m.insert_column(rnd.below(w + 1)),
                1 => m.delete_column(c),
                2 => m.insert_row(rnd.below(h + 1)),
                3 => m.delete_row(r),
                4 => m.merge(area),
                5 => m.split(area),
                6 => m.move_column(c, c + 1).unwrap_or(m),
                _ => m.move_row(r, r.wrapping_sub(1)).unwrap_or(m),
            };
            let mut seen = vec![vec![0; m.columns()]; m.rows.len()];
            for (a, row) in m.rows.iter().enumerate() {
                for (b, cell) in row.iter().enumerate() {
                    let Some(cell) = cell else { continue };
                    for i in 0..cell.down {
                        for j in 0..cell.across {
                            seen[a + i][b + j] += 1;
                        }
                    }
                }
            }
            assert!(seen.iter().flatten().all(|&n| n == 1), "step {step}: {m:?}");
            assert_eq!((m.aligns.len(), m.widths.len()), (m.columns(), m.columns()));
            assert_eq!(model(&show(&m)).rows, m.rows, "step {step}");
            if m.rows.len() > 8 {
                m = m.delete_row(0);
            }
            if m.columns() > 8 {
                m = m.delete_column(0);
            }
        }
    }

    #[test]
    fn cells_of_a_spreadsheet_become_a_table() {
        let tables = |text: &str| {
            let (text, n) = pasted_text(text).expect("a table");
            assert_eq!(n, 1);
            let m = model(&text);
            m.rows
                .iter()
                .map(|row| row.iter().map(|c| c.as_ref().map_or(String::new(), |c| c.text.clone())).collect())
                .collect::<Vec<Vec<_>>>()
        };
        let s = |rows: &[&[&str]]| rows.iter().map(|row| row.iter().map(|t| (*t).to_owned()).collect()).collect::<Vec<Vec<_>>>();
        assert_eq!(tables("a\tb\n1\t2\n"), s(&[&["a", "b"], &["1", "2"]]));
        assert_eq!(tables("Имя\tЦена\r\nБолт\t1,5\r\nГайка\t2"), s(&[&["Имя", "Цена"], &["Болт", "1,5"], &["Гайка", "2"]]));
        assert_eq!(
            tables("\"две\nстроки\"\tx\ny\t\"он сказал \"\"да\"\"\""),
            s(&[&["две\nстроки", "x"], &["y", "он сказал \"да\""]])
        );
        assert_eq!(tables("a\tb\tc"), s(&[&["a", "b", "c"]]));
        assert_eq!(tables("\tx\n1\t2"), s(&[&["", "x"], &["1", "2"]]));
        let (text, _) = pasted_text("Текст до\na\tb\n1\t2\nпосле").expect("a table");
        assert!(text.starts_with("Текст до\n\n<!-- table: noheader -->\n|") && text.ends_with("|\n\nпосле"), "{text}");
        let (text, _) = pasted_text("Имя\tЦена\nБолт\t1 200 ₽\nГайка\t2,5 ₽").expect("a table");
        assert_eq!(text, "| Имя | Цена |\n| --- | --: |\n| Болт | 1 200 ₽ |\n| Гайка | 2,5 ₽ |");
        for text in ["просто текст", "1.\tпервый\n2.\tвторой", "•\tраз\n•\tдва", "\tотступ\n\tещё", "один"]
        {
            assert_eq!(pasted_text(text), None, "{text}");
        }
        assert!(["12", "-1 234,5 %", "+3.5€", "−7"].iter().all(|t| numeric(t)));
        assert!(!["", "1.", "a1", "1 a", ".5", "1,2,3"].iter().any(|t| numeric(t)));
    }

    #[test]
    fn a_table_goes_after_the_line_of_the_cursor_in_a_block_of_its_own() {
        let put = vec!["| a |".to_owned(), "|---|".to_owned()];
        assert_eq!(put_lines("", 0, &put), "| a |\n|---|\n");
        assert_eq!(put_lines("abc\ndef", 1, &put), "abc\n\n| a |\n|---|\n\ndef");
        assert_eq!(put_lines("abc\n\ndef", 4, &put), "abc\n\n| a |\n|---|\n\ndef");
        assert_eq!(put_lines("abc", 3, &put), "abc\n\n| a |\n|---|");
    }
}
