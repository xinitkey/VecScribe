//! Tables on a sheet: columns as wide as they need, rows on the printed grid.
//!
//! A table that is too wide gets smaller letters first, then broken words. Rows go on to the next sheet with the header
//! above them; a row higher than a sheet is continued on the next one.
//!
//! A table with a place of its own is measured before the text and cut into the pieces its sheets have room for.

use std::collections::HashMap;

use vecscribe_geometry::Point;
use vecscribe_text::model::{Align, Cell, Span, Table};
use vecscribe_text::picture::FreePlace;

use crate::notebook::{ElementKind, Frame, NotebookLayout, Word, aligned};
use crate::pens::Part;
use crate::python::{ceil, largest, max, min, sum, whole};

const SCALES: [f64; 7] = [1.0, 0.92, 0.85, 0.78, 0.72, 0.66, 0.6];
/// Heights of small letters on both sides of a cell.
const PAD: f64 = 0.6;
/// Of a line's height.
const BASELINE: f64 = 0.72;
/// Mm, the narrowest a table is stretched to.
const LEAST_COLUMN: f64 = 8.0;
/// Heights of small letters a line needs, from "Й" to "р".
const TALL: f64 = 2.8;

type Line = Vec<Word>;

/// A width the author asked for; none, or nought, is as wide as the column needs.
fn asked(width: Option<f64>) -> Option<f64> {
    width.filter(|&w| w != 0.0)
}

/// What stands on one sheet of a table with a place of its own.
#[derive(Debug, Clone)]
pub(crate) struct Piece {
    pub(crate) frame: Frame,
    /// Row, its first line here, and how many of them.
    rows: Vec<(usize, usize, usize)>,
    began: bool,
    goes_on: bool,
}

#[derive(Debug, Clone)]
pub(crate) struct TableLayout {
    rows: Vec<Vec<Option<Cell>>>,
    header: usize,
    align: Align,
    count: usize,
    scale: f64,
    widths: Vec<f64>,
    pad: f64,
    step: f64,
    lines: HashMap<(usize, usize), Vec<Line>>,
    /// In lines.
    heights: Vec<usize>,
    top: f64,
    /// Rows of this sheet: number, top, bottom.
    done: Vec<(usize, f64, f64)>,
    /// Whether a part of it is ruled already.
    begun: bool,
    /// The left edge of one with a place of its own; others stand between the margins.
    left: Option<f64>,
}

impl TableLayout {
    /// A table no wider than `room`.
    pub(crate) fn new(note: &mut NotebookLayout<'_>, table: &Table, align: Align, room: f64) -> Self {
        let count = table.rows.first().map_or(0, Vec::len);
        let mut widths = table.widths.clone();
        widths.resize(count, None);
        let mut layout = Self {
            rows: table.rows.clone(),
            header: table.header,
            align,
            count,
            scale: 1.0,
            widths: Vec::new(),
            pad: 0.0,
            step: 0.0,
            lines: HashMap::new(),
            heights: Vec::new(),
            top: 0.0,
            done: Vec::new(),
            begun: false,
            left: None,
        };
        (layout.scale, layout.widths) = layout.fit(note, &widths, room);
        layout.pad = PAD * note.xh() * layout.scale;
        layout.step = layout.step_of(note);
        layout.measure(note);
        layout.undo_tall_merges(note);
        // merged cells may reach out of the header
        let header = layout.header;
        layout.header = layout.bands().into_iter().find(|&(a, b)| a < header && header <= b).map_or(header, |(_, b)| b);
        layout
    }

    // -- columns ----------------------------------------------------------------- //
    /// The words of every line the author wrote.
    fn words(note: &mut NotebookLayout<'_>, cell: &Cell, scale: f64) -> Vec<Vec<Word>> {
        let mut parts: Vec<Vec<Span>> = vec![Vec::new()];
        for span in &cell.spans {
            let texts: Vec<&str> = if span.math.is_some() { vec![span.text.as_str()] } else { span.text.split('\n').collect() };
            for (n, text) in texts.into_iter().enumerate() {
                if n > 0 {
                    parts.push(Vec::new());
                }
                if !text.is_empty() {
                    let part = if span.math.is_some() { span.clone() } else { Span { text: text.to_owned(), ..span.clone() } };
                    parts.last_mut().expect("there is always a part").push(part);
                }
            }
        }
        parts.iter().map(|p| note.words_of(p, scale)).collect()
    }

    fn fit(&self, note: &mut NotebookLayout<'_>, asked_widths: &[Option<f64>], room: f64) -> (f64, Vec<f64>) {
        let mut fixed: Vec<Option<f64>> = asked_widths.iter().map(|&w| asked(w)).collect();
        let total = sum(fixed.iter().filter_map(|&w| asked(w)));
        let free = (fixed.iter().filter(|w| w.is_none()).count() * 4) as f64 * note.xh();
        if total != 0.0 && total + free > room {
            // more than there is: in proportion
            let share = max(room - free, 0.3 * room);
            fixed = fixed.iter().map(|&w| w.map(|w| if w != 0.0 { w * share / total } else { w })).collect();
        }
        for scale in SCALES {
            let (natural, least) = self.needs(note, scale);
            let kept = sum(fixed.iter().zip(&least).map(|(&f, &n)| asked(f).unwrap_or(n)));
            let wide_enough = fixed.iter().zip(&least).all(|(&f, &n)| asked(f).is_none_or(|f| f >= n - 1e-6));
            let fits = kept <= room + 1e-6 && wide_enough;
            if fits || scale == SCALES[SCALES.len() - 1] {
                return (scale, self.share(note, &fixed, &natural, &least, room));
            }
        }
        unreachable!("the last scale always fits")
    }

    /// For every column: the width of its longest line, of its longest word.
    fn needs(&self, note: &mut NotebookLayout<'_>, scale: f64) -> (Vec<f64>, Vec<f64>) {
        let pad = 2.0 * PAD * note.xh() * scale;
        let mut natural = vec![3.0 * note.xh() * scale; self.count];
        let mut least = vec![pad + note.xh() * scale; self.count];
        let mut wide = Vec::new();
        for row in &self.rows {
            for (c, cell) in row.iter().enumerate() {
                let Some(cell) = cell else { continue };
                let lines = Self::words(note, cell, scale);
                let line = largest(lines.iter().map(|ln| note.line_width(ln))).unwrap_or(0.0) + pad;
                let word = largest(lines.iter().flatten().map(|w| note.width(w))).unwrap_or(0.0) + pad;
                if cell.across > 1 {
                    wide.push((c, cell.across, line, word));
                } else if c < self.count {
                    (natural[c], least[c]) = (max(natural[c], line), max(least[c], word));
                }
            }
        }
        // what a merged cell needs beyond its columns
        for (c, n, line, word) in wide {
            for (needs, need) in [(&mut natural, line), (&mut least, word)] {
                let end = (c + n).min(needs.len());
                let start = c.min(end);
                let lack = need - sum(needs[start..end].iter().copied());
                if lack > 0.0 {
                    for w in &mut needs[start..end] {
                        *w += lack / n as f64;
                    }
                }
            }
        }
        (natural.iter().zip(&least).map(|(&n, &m)| max(n, m)).collect(), least)
    }

    fn share(&self, note: &NotebookLayout<'_>, fixed: &[Option<f64>], natural: &[f64], least: &[f64], mut room: f64) -> Vec<f64> {
        let free: Vec<usize> = (0..self.count).filter(|&i| asked(fixed[i]).is_none()).collect();
        room -= sum(fixed.iter().filter_map(|&w| asked(w)));
        let mut out: Vec<f64> = fixed.iter().map(|&f| asked(f).unwrap_or(0.0)).collect();
        let want = sum(free.iter().map(|&i| natural[i]));
        let need = sum(free.iter().map(|&i| least[i]));
        for &i in &free {
            out[i] = if want <= room {
                natural[i]
            } else if need >= room {
                room * natural[i] / want
            } else {
                least[i] + (natural[i] - least[i]) * (room - need) / max(want - need, 1e-9)
            };
        }
        let unit = note.sheet.cell;
        if unit != 0.0 && want <= room {
            // on the squares, if there is room
            let rounded: Vec<f64> = free.iter().map(|&i| ceil(out[i] / unit - 1e-6) * unit).collect();
            if sum(rounded.iter().copied()) <= room {
                for (&i, w) in free.iter().zip(rounded) {
                    out[i] = w;
                }
            }
        }
        out
    }

    // -- rows -------------------------------------------------------------------- //
    fn step_of(&self, note: &NotebookLayout<'_>) -> f64 {
        let sheet = &note.sheet;
        let need = TALL * note.xh() * self.scale;
        if self.scale == 1.0 {
            return sheet.line_step;
        }
        if sheet.cell != 0.0 {
            return min(sheet.line_step, ceil(need / sheet.cell - 1e-6) * sheet.cell);
        }
        min(sheet.line_step, max(need, sheet.line_step * self.scale))
    }

    fn across(&self, c: usize, cell: &Cell) -> f64 {
        sum(self.widths[c.min(self.count)..(c + cell.across).min(self.count)].iter().copied())
    }

    fn measure(&mut self, note: &mut NotebookLayout<'_>) {
        self.lines = HashMap::new();
        self.heights = vec![1; self.rows.len()];
        let mut tall = Vec::new();
        for r in 0..self.rows.len() {
            for c in 0..self.rows[r].len() {
                let Some(cell) = self.rows[r][c].clone() else { continue };
                let width = self.across(c, &cell) - 2.0 * self.pad;
                let mut lines: Vec<Line> = Vec::new();
                for words in Self::words(note, &cell, self.scale) {
                    lines.extend(note.wrap(words, width));
                }
                while lines.last().is_some_and(Vec::is_empty) {
                    lines.pop();
                }
                let lines = self.spread(note, lines);
                let count = lines.len();
                self.lines.insert((r, c), lines);
                if cell.down > 1 {
                    tall.push((r, cell.down, count));
                } else {
                    self.heights[r] = self.heights[r].max(count);
                }
            }
        }
        for (r, n, need) in tall {
            let end = (r + n).min(self.heights.len());
            let lack = need as i64 - self.heights[r..end].iter().sum::<usize>() as i64;
            if lack > 0 && end > 0 {
                self.heights[end - 1] += lack as usize;
            }
        }
    }

    /// Empty lines around those that hold a high formula.
    fn spread(&self, note: &NotebookLayout<'_>, lines: Vec<Line>) -> Vec<Line> {
        let mut out = Vec::new();
        for line in lines {
            let (above, below) = note.overhang(&line, self.step);
            if above + below != 0.0 && above + below - self.slack(note, &line) > 1e-6 {
                let before = ceil(above / self.step - 1e-6).max(0.0) as usize;
                let after = ceil(below / self.step - 1e-6).max(0.0) as usize;
                out.extend(std::iter::repeat_with(Vec::new).take(before));
                out.push(line);
                out.extend(std::iter::repeat_with(Vec::new).take(after));
            } else {
                out.push(line);
            }
        }
        out
    }

    /// How far a line with a formula may be moved up or down within its height, mm.
    fn slack(&self, note: &NotebookLayout<'_>, line: &[Word]) -> f64 {
        let (up, down) = note.reach(line);
        max(0.0, self.step - up - down)
    }

    /// A fraction that hangs a little too low stands higher instead of taking another line.
    fn lift(&self, note: &NotebookLayout<'_>, line: &[Word]) -> f64 {
        let (above, below) = note.overhang(line, self.step);
        if below != 0.0 && above == 0.0 && below <= self.slack(note, line) { below } else { 0.0 }
    }

    /// Rows that merged cells tie together.
    fn bands(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut r = 0;
        while r < self.rows.len() {
            let mut end = r + 1;
            let mut k = r;
            while k < end {
                let reach = self.rows.get(k).into_iter().flatten().flatten().map(|cell| k + cell.down);
                end = reach.fold(end, usize::max);
                k += 1;
            }
            let end = end.min(self.rows.len()).max(r + 1);
            out.push((r, end));
            r = end;
        }
        out
    }

    /// Rows tied together that are higher than a sheet cannot stay together.
    fn undo_tall_merges(&mut self, note: &mut NotebookLayout<'_>) {
        for (a, b) in self.bands() {
            let height: usize = self.heights[a..b.min(self.heights.len())].iter().sum();
            if b - a > 1 && height as i64 > self.page_lines(note) {
                for r in a..b.min(self.rows.len()) {
                    let tall: Vec<(usize, Cell)> = self.rows[r]
                        .iter()
                        .enumerate()
                        .filter_map(|(c, cell)| cell.clone().filter(|cell| cell.down > 1).map(|cell| (c, cell)))
                        .collect();
                    for (c, cell) in tall {
                        for i in 0..cell.down {
                            for j in 0..cell.across {
                                let Some(place) = self.rows.get_mut(r + i).and_then(|row| row.get_mut(c + j)) else {
                                    continue;
                                };
                                *place = if i > 0 {
                                    Some(Cell::default())
                                } else if j > 0 {
                                    None
                                } else {
                                    Some(Cell { down: 1, ..cell.clone() })
                                };
                            }
                        }
                    }
                }
            }
        }
        self.measure(note);
    }

    fn page_lines(&self, note: &NotebookLayout<'_>) -> i64 {
        whole((note.bottom() - note.snap(note.sheet.top_edge()) + 1e-6) / self.step).max(1)
    }

    // -- drawing --------------------------------------------------------------------- //
    pub(crate) fn draw(mut self, note: &mut NotebookLayout<'_>) {
        self.top = self.start(note);
        self.done = Vec::new();
        let header = self.header_height(note);
        let bands = self.bands();
        if note.has_free() {
            self.pass_whole(note);
        }
        for (n, &(a, b)) in bands.iter().enumerate() {
            let height: usize = self.heights[a..b].iter().sum();
            let fits = height as i64 <= self.page_lines(note) - if a >= self.header { header as i64 } else { 0 };
            if b - a == 1 && !fits {
                self.draw_in_pieces(note, a);
                continue;
            }
            if height as i64 > self.room(note) && self.started(note) {
                self.turn(note, a >= self.header && fits, height);
            }
            if note.has_free() {
                // the names of the columns are not left alone above a picture
                let next = bands.get(n + 1).filter(|_| b <= self.header);
                let with = next.map_or(0, |&(a, b)| self.heights[a..b].iter().sum());
                self.pass(note, a >= self.header && fits, height + with);
            }
            for r in a..b {
                self.draw_row(note, r, 0, self.heights[r]);
            }
            // cells that reach over several rows, once all of them have a place
            self.draw_tall(note, a, b);
        }
        self.rules(note);
        note.y = note.snap(self.top + 0.7 * note.sheet.line_step) - note.sheet.line_step;
        note.hang = 0.0;
    }

    // -- a table with a place of its own ------------------------------------------------ //
    /// Measured and cut into pieces, one for a sheet and the ones after it.
    pub(crate) fn free(note: &mut NotebookLayout<'_>, table: &Table, place: FreePlace) -> (Self, Vec<Piece>) {
        let (left, _, right, _) = note.edges();
        // as wide as it is in the text, unless its columns are to be wider than that
        let column = note.right() - note.left();
        let said = sum(table.widths.iter().filter_map(|&w| asked(w)));
        let others = (table.widths.iter().filter(|&&w| asked(w).is_none()).count() * 4) as f64 * note.xh();
        let room = if said != 0.0 && said + others > column { max(column, right - left) } else { column };
        let mut layout = Self::new(note, table, Align::Left, room);
        let x = max(left, min(place.x, right - sum(layout.widths.iter().copied())));
        layout.left = Some(x);
        let pieces = layout.pieces(note, x, place.y);
        (layout, pieces)
    }

    /// All of it on one sheet if it is not higher than that; else it goes down to the margin and on from the top of the
    /// next sheet, under the names of its columns.
    fn pieces(&self, note: &NotebookLayout<'_>, x: f64, y: f64) -> Vec<Piece> {
        let (_, top, _, bottom) = note.edges();
        let width = sum(self.widths.iter().copied());
        let whole_row = |r: usize| (r, 0, self.heights[r]);
        let height = |rows: &[(usize, usize, usize)]| rows.iter().map(|row| row.2).sum::<usize>() as f64 * self.step;
        let piece = |y: f64, rows: Vec<(usize, usize, usize)>| Piece {
            frame: Frame { x, y, width, height: height(&rows) },
            rows,
            began: false,
            goes_on: false,
        };
        let all: Vec<_> = (0..self.rows.len()).map(whole_row).collect();
        let whole = height(&all);
        if top + whole <= bottom + 1e-6 {
            return vec![piece(max(top, min(y, bottom - whole)), all)];
        }
        let (page, header) = (self.page_lines(note).unsigned_abs() as usize, self.header_height(note));
        let bands = self.bands();
        let lines = |&(a, b): &(usize, usize)| self.heights[a..b].iter().sum::<usize>();
        // its first row does not leave the names of the columns alone at the bottom of the sheet
        let names: usize = self.heights[..self.header.min(self.heights.len())].iter().sum();
        let first = bands.iter().find(|band| band.0 >= self.header).map_or(0, |band| {
            let high = lines(band);
            if high + header > page { high.min(2) } else { high }
        });
        let y = max(top, min(y, note.bottom() - (names + first).min(page) as f64 * self.step));
        let mut left = ((note.bottom() - y + 1e-6) / self.step).max(1.0) as usize;
        let mut tops = vec![y];
        let mut sheets: Vec<Vec<(usize, usize, usize)>> = vec![Vec::new()];
        let next = note.snap(note.sheet.top_edge());
        let mut turn = |sheets: &mut Vec<Vec<_>>, names: bool| {
            tops.push(next);
            sheets.push(if names && header > 0 { (0..self.header).map(whole_row).collect() } else { Vec::new() });
            page - if names { header } else { 0 }
        };
        let started = |sheets: &[Vec<_>]| sheets.last().is_some_and(|rows| !rows.is_empty());
        for band in &bands {
            let (high, body) = (lines(band), band.0 >= self.header);
            let fits = high + if body { header } else { 0 } <= page;
            if band.1 - band.0 > 1 || fits {
                if high > left && started(&sheets) {
                    left = turn(&mut sheets, body && fits);
                }
                sheets.last_mut().expect("there is a first sheet").extend((band.0..band.1).map(whole_row));
                left = left.saturating_sub(high);
                continue;
            }
            // one row higher than a sheet
            let mut begun = 0;
            while begun < high {
                if left < 2.min(high - begun) && started(&sheets) {
                    left = turn(&mut sheets, body);
                }
                let n = left.min(high - begun).max(1);
                sheets.last_mut().expect("there is a first sheet").push((band.0, begun, n));
                begun += n;
                left = left.saturating_sub(n);
            }
        }
        let last = sheets.len() - 1;
        let numbered = tops.into_iter().zip(sheets).enumerate();
        numbered.map(|(n, (y, rows))| Piece { began: n > 0, goes_on: n < last, ..piece(y, rows) }).collect()
    }

    /// Draws one of its pieces on the last sheet.
    pub(crate) fn draw_piece(mut self, note: &mut NotebookLayout<'_>, piece: &Piece) {
        self.top = piece.frame.y;
        for &(r, begun, n) in &piece.rows {
            self.draw_row(note, r, begun, n);
        }
        self.draw_tall(note, 0, self.rows.len());
        self.rules(note);
        note.mark_piece(piece.began, piece.goes_on);
    }

    // -- sheet after sheet ---------------------------------------------------------------- //
    fn started(&self, note: &NotebookLayout<'_>) -> bool {
        !self.done.is_empty() || !note.page_is_fresh() || note.top_edge() > note.sheet.top_edge()
    }

    fn start(&self, note: &NotebookLayout<'_>) -> f64 {
        let fresh = note.page_is_fresh();
        note.snap(if fresh { note.top_edge() } else { note.y + 0.45 * note.sheet.line_step })
    }

    /// Lines left on this sheet.
    fn room(&self, note: &NotebookLayout<'_>) -> i64 {
        whole((note.bottom() - self.top + 1e-6) / self.step).max(0)
    }

    /// Repeated on the next sheets unless it takes too much of them.
    fn header_height(&self, note: &NotebookLayout<'_>) -> usize {
        let height: usize = self.heights[..self.header.min(self.heights.len())].iter().sum();
        if height as f64 <= self.page_lines(note) as f64 / 3.0 { height } else { 0 }
    }

    /// To the next sheet, where `lines` are to follow.
    fn turn(&mut self, note: &mut NotebookLayout<'_>, header: bool, lines: usize) {
        self.rules(note);
        note.new_page();
        self.top = self.start(note);
        let all = lines + if header { self.header_height(note) } else { 0 };
        while note.has_free() && !note.too_long {
            self.skip_free(note, all);
            if all as i64 <= self.room(note) {
                break;
            }
            note.new_page();
            self.top = self.start(note);
        }
        if header && self.header_height(note) != 0 {
            for r in 0..self.header {
                self.draw_row(note, r, 0, self.heights[r]);
            }
            self.draw_tall(note, 0, self.header);
        }
    }

    // -- free pictures: the table stands above and below them --------------------------- //
    /// Down to where so many lines are clear of them.
    fn skip_free(&mut self, note: &NotebookLayout<'_>, lines: usize) {
        let (x, width) = (self.x(note), sum(self.widths.iter().copied()));
        loop {
            let top = note.below_free(x, width, self.top, lines as f64 * self.step);
            if top <= self.top {
                return;
            }
            self.top = note.snap(top);
        }
    }

    /// A table one of them would part goes below it if there is room for all of it.
    fn pass_whole(&mut self, note: &NotebookLayout<'_>) {
        let (begun, all) = (self.top, self.heights.iter().sum::<usize>());
        self.skip_free(note, all);
        if all as i64 > self.room(note) {
            self.top = begun;
        }
    }

    /// Goes on below those in the way of the next lines, or on the next sheet.
    fn pass(&mut self, note: &mut NotebookLayout<'_>, header: bool, lines: usize) {
        let written = self.top;
        self.skip_free(note, lines);
        if self.top == written {
            return;
        }
        let below = std::mem::replace(&mut self.top, written);
        self.rules(note);
        self.top = below;
        if lines as i64 > self.room(note) {
            self.turn(note, header, lines);
        }
    }

    /// One row higher than a sheet.
    fn draw_in_pieces(&mut self, note: &mut NotebookLayout<'_>, r: usize) {
        let mut begun = 0;
        while begun < self.heights[r] {
            let least = 2.min(self.heights[r] - begun);
            if self.room(note) < least as i64 && self.started(note) {
                self.turn(note, r >= self.header, least);
            }
            if note.has_free() {
                self.pass(note, r >= self.header, least);
            }
            let n = (self.room(note).min((self.heights[r] - begun) as i64)).max(1) as usize;
            let n = self.clear_lines(note, n);
            self.draw_row(note, r, begun, n);
            begun += n;
            if begun < self.heights[r] && self.room(note) < 1 {
                self.turn(note, r >= self.header, 1);
            }
        }
    }

    /// How many of the next `n` lines are above the next free picture.
    fn clear_lines(&self, note: &NotebookLayout<'_>, n: usize) -> usize {
        let (x, width) = (self.x(note), sum(self.widths.iter().copied()));
        let clear = |lines: &usize| note.below_free(x, width, self.top, *lines as f64 * self.step) <= self.top;
        if note.has_free() { (1..=n).rev().find(clear).unwrap_or(1) } else { n }
    }

    /// n lines of row r, from line `begun` on.
    fn draw_row(&mut self, note: &mut NotebookLayout<'_>, r: usize, begun: usize, n: usize) {
        for c in 0..self.rows[r].len() {
            if let Some(cell) = &self.rows[r][c]
                && cell.down == 1
            {
                let lines = self.lines.get(&(r, c)).map_or(&[][..], Vec::as_slice);
                let part = &lines[begun.min(lines.len())..(begun + n).min(lines.len())];
                self.write(note, part, c, cell, self.top);
            }
        }
        let bottom = self.top + n as f64 * self.step;
        self.done.push((r, self.top, bottom));
        self.top = bottom;
    }

    fn draw_tall(&self, note: &mut NotebookLayout<'_>, a: usize, b: usize) {
        let places: HashMap<usize, (f64, f64)> = self.done.iter().map(|&(r, top, bottom)| (r, (top, bottom))).collect();
        for r in a..b {
            for (c, cell) in self.rows[r].iter().enumerate() {
                let Some(cell) = cell.as_ref().filter(|cell| cell.down > 1) else { continue };
                let (Some(first), Some(last)) = (places.get(&r), places.get(&(r + cell.down - 1))) else { continue };
                let lines = self.lines.get(&(r, c)).map_or(&[][..], Vec::as_slice);
                let height = last.1 - first.0;
                let mut above = (height - lines.len() as f64 * self.step) / 2.0;
                let unit = note.sheet.cell;
                if unit != 0.0 {
                    // still on a printed line
                    above = (above / unit + 1e-6).floor() * unit;
                }
                self.write(note, lines, c, cell, first.0 + max(0.0, above));
            }
        }
    }

    /// The left edge; the margins may be others on the next sheet.
    fn x(&self, note: &NotebookLayout<'_>) -> f64 {
        if let Some(left) = self.left {
            return left;
        }
        let slack = max(0.0, note.right() - note.left() - sum(self.widths.iter().copied()));
        note.left() + aligned(self.align, slack)
    }

    fn write(&self, note: &mut NotebookLayout<'_>, lines: &[Line], c: usize, cell: &Cell, top: f64) {
        let x0 = self.x(note) + sum(self.widths[..c.min(self.count)].iter().copied()) + self.pad;
        let room = self.across(c, cell) - 2.0 * self.pad;
        for (n, line) in lines.iter().enumerate() {
            let slack = max(0.0, room - note.line_width(line));
            let x = x0 + aligned(cell.align, slack);
            note.y = top + (n as f64 + BASELINE) * self.step - self.lift(note, line);
            note.write_line(line, x);
        }
    }

    // -- ruled lines ---------------------------------------------------------------------- //
    /// Every line once, as long as it goes.
    fn rules(&mut self, note: &mut NotebookLayout<'_>) {
        if self.done.is_empty() {
            return;
        }
        let owner = self.owners();
        let mut xs = vec![self.x(note)];
        for w in &self.widths {
            xs.push(xs[xs.len() - 1] + w);
        }
        let ys: Vec<f64> = std::iter::once(self.done[0].1).chain(self.done.iter().map(|d| d.2)).collect();
        let numbers: Vec<usize> = self.done.iter().map(|d| d.0).collect();
        for (k, &y) in ys.iter().enumerate() {
            let above = k.checked_sub(1).map(|i| numbers[i]);
            let below = numbers.get(k).copied();
            let drawn: Vec<bool> = match (above, below) {
                (Some(above), Some(below)) if above == below => vec![false; self.count],
                (Some(above), Some(below)) => (0..self.count).map(|c| owner.get(&(above, c)) != owner.get(&(below, c))).collect(),
                _ => vec![true; self.count],
            };
            for (i, j) in runs(&drawn) {
                note.line_of(&[Point::new(xs[i], y), Point::new(xs[j], y)], Part::Table);
            }
        }
        let (width, height) = (xs[xs.len() - 1] - xs[0], ys[ys.len() - 1] - ys[0]);
        let frame = Frame { x: xs[0], y: ys[0], width, height };
        let least = min(LEAST_COLUMN * self.count as f64, width);
        if self.left.is_some() {
            note.free_element(ElementKind::Table, frame, least, height, self.widths.clone());
        } else {
            note.element(ElementKind::Table, frame, self.align, least, height, self.widths.clone(), None, 1.0);
            if std::mem::replace(&mut self.begun, true) {
                note.mark_next_part();
            }
        }
        for (c, &x) in xs.iter().enumerate() {
            let drawn: Vec<bool> =
                numbers.iter().map(|&r| c == 0 || c == self.count || owner.get(&(r, c - 1)) != owner.get(&(r, c))).collect();
            for (i, j) in runs(&drawn) {
                note.line_of(&[Point::new(x, ys[i]), Point::new(x, ys[j])], Part::Table);
            }
        }
        self.done = Vec::new();
    }

    fn owners(&self) -> HashMap<(usize, usize), (usize, usize)> {
        let mut out = HashMap::new();
        for (r, row) in self.rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                if let Some(cell) = cell {
                    for i in 0..cell.down {
                        for j in 0..cell.across {
                            out.insert((r + i, c + j), (r, c));
                        }
                    }
                }
            }
        }
        out
    }
}

fn runs(flags: &[bool]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, &flag) in flags.iter().chain(std::iter::once(&false)).enumerate() {
        match (flag, start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                out.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    out
}
