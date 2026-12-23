//! What stands on a sheet in a frame of its own (`web/stretch.js`): it is stretched, moved to a side, opened and removed
//! there. All of that stands in the text, so it is an edit of the text like any other, and undo takes it back.
//!
//! Places in the text are bytes; lengths on the sheet are millimetres.

use std::ops::Range;

use vecscribe_layout::{Element, ElementKind as Kind};
use vecscribe_text::model::Align;

use crate::figures::{Spot, picture_line};
use crate::i18n::Lang;

/// The part of the sheet the pen gets to: left, top, right, bottom, mm.
pub type Reach = [f64; 4];

/// The narrowest a column is made by moving its border, mm.
const LEAST_COLUMN: f64 = 8.0;
/// So much of a table that goes on over the sheet stays on the one where it begins, mm.
const LEAST_PIECE: f64 = 20.0;

/// A frame on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub kind: Kind,
    /// Counted from 0.
    pub sheet: usize,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub align: Align,
    /// The narrowest, widest and highest it may be made.
    pub least: f64,
    pub most: f64,
    pub tallest: f64,
    /// Of a table.
    pub columns: Vec<f64>,
    /// Of a formula.
    pub scale: f64,
    /// Whether it stands at a place of its own, not where the text or the middle of the sheet puts it.
    pub free: bool,
    /// Of a table on several sheets: whether another piece of it stands before this one, and whether one follows.
    pub began: bool,
    pub goes_on: bool,
    /// The lines of the text it comes from; none for a photo or a drawing that is the whole note.
    pub lines: Option<Range<usize>>,
}

impl Frame {
    /// An element of a layout, with the lines of its block if the layout was of the editor's text.
    pub fn of(e: &Element, places: Option<&[Range<usize>]>) -> Self {
        Self {
            kind: e.kind,
            sheet: e.sheet,
            x: e.x,
            y: e.y,
            width: e.width,
            height: e.height,
            align: e.align,
            least: e.least,
            most: e.most,
            tallest: e.tallest,
            columns: e.columns.clone(),
            scale: e.scale,
            free: e.free,
            began: e.began,
            goes_on: e.goes_on,
            lines: places.and_then(|places| places.get(e.block).cloned()),
        }
    }

    /// Whether its shape stays as it is stretched.
    pub fn keeps_shape(&self) -> bool {
        matches!(self.kind, Kind::Picture | Kind::Qr | Kind::Photo | Kind::Drawing | Kind::Formula)
    }

    /// Whether only its width is chosen.
    pub fn only_wide(&self) -> bool {
        self.kind == Kind::Table
    }

    /// Whether it can be moved, to a side at least.
    pub fn moves(&self) -> bool {
        self.moves_freely() || matches!(self.kind, Kind::Qr | Kind::Graph)
    }

    /// Whether it can be put anywhere on the sheet.
    pub fn moves_freely(&self) -> bool {
        matches!(self.kind, Kind::Picture | Kind::Photo | Kind::Drawing | Kind::Table)
    }

    /// What it is called.
    pub fn name(&self, lang: Lang) -> String {
        match self.kind {
            Kind::Drawing => lang.own("Чертёж", "Drawing").to_owned(),
            kind => lang.t(&format!("stretch.{}", kind.as_str())),
        }
    }

    /// Its grips: the edges they move, then the borders of its columns.
    pub fn grips(&self) -> Vec<Grip> {
        let edges: &[Grip] = match (self.kind, self.align) {
            (Kind::Table, _) if self.free => &[Grip::W, Grip::E],
            (Kind::Table, Align::Left) => &[Grip::E],
            (Kind::Table, Align::Center) => &[Grip::W, Grip::E],
            (Kind::Table, Align::Right) => &[Grip::W],
            (Kind::Drawing, _) => &[], // its scale is chosen from a list
            (Kind::Graph, _) => &[Grip::W, Grip::E, Grip::S, Grip::Sw, Grip::Se],
            _ => &[Grip::Sw, Grip::Se],
        };
        edges.iter().copied().chain((1..self.columns.len()).map(Grip::Column)).collect()
    }
}

/// What is held to stretch a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    /// The left edge.
    W,
    /// The right edge.
    E,
    /// The bottom edge.
    S,
    /// The bottom left corner.
    Sw,
    /// The bottom right corner.
    Se,
    /// The border before column `n`, from 1.
    Column(usize),
}

impl Grip {
    /// Which way it moves the width: -1 left, 1 right; and whether it moves the bottom.
    fn moves(self) -> (f64, bool) {
        match self {
            Self::W => (-1.0, false),
            Self::E => (1.0, false),
            Self::S => (0.0, true),
            Self::Sw => (-1.0, true),
            Self::Se => (1.0, true),
            Self::Column(_) => (0.0, false),
        }
    }
}

/// The size a frame is stretched to, mm, and the place it is put to.
#[derive(Debug, Clone, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
    /// Of a table whose border of two columns was moved.
    pub columns: Option<Vec<f64>>,
    /// Its left edge and its top, when it stands at a place of its own.
    pub place: Option<(f64, f64)>,
}

impl Size {
    pub fn of(frame: &Frame) -> Self {
        let place = frame.free.then_some((frame.x, frame.y));
        Self { width: frame.width, height: frame.height, columns: None, place }
    }

    /// Kept on the part of the sheet the pen gets to, as the layout keeps it.
    pub fn within(mut self, e: &Frame, [left, top, right, bottom]: Reach) -> Self {
        // the caption of a picture stays on the sheet, too
        let caption = if e.free && e.kind == Kind::Picture { (bottom - top - e.tallest).max(0.0) } else { 0.0 };
        // a table that goes on may begin farther down: the rest of it is on the next sheet
        let height = if e.goes_on { self.height.min(LEAST_PIECE) } else { self.height };
        if let Some((x, y)) = &mut self.place {
            *x = x.min(right - self.width).max(left);
            // and where its next piece begins is not chosen
            *y = if e.free && e.began { e.y } else { y.min(bottom - caption - height).max(top) };
        }
        self
    }
}

/// What a frame clings to as it is moved: the edges and the middles of the sheet and of its column of text, mm.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Guides {
    pub edges_across: Vec<f64>,
    pub middles_across: Vec<f64>,
    pub edges_down: Vec<f64>,
    pub middles_down: Vec<f64>,
    /// The printed squares: how large they are, and where one begins across and down. Only tables stand on their lines.
    pub squares: Option<(f64, f64, f64)>,
}

impl Guides {
    pub fn new([left, top, right, bottom]: Reach, column: Option<[f64; 2]>) -> Self {
        let mut guides = Self {
            edges_across: vec![left, right],
            middles_across: vec![(left + right) / 2.0],
            edges_down: vec![top, bottom],
            middles_down: vec![(top + bottom) / 2.0],
            squares: None,
        };
        if let Some([from, to]) = column {
            guides.edges_across.extend([from, to]);
            guides.middles_across.push((from + to) / 2.0);
        }
        guides
    }

    /// On paper with squares of this size, one of which begins there.
    pub fn on_squares(self, (cell, x, y): (f64, f64, f64)) -> Self {
        Self { squares: (cell > 0.0).then_some((cell, x, y)), ..self }
    }
}

/// The start of a length moved near a guide, and that guide; else it stands on whole millimetres.
fn cling(at: f64, length: f64, edges: &[f64], middles: &[f64], near: f64) -> (f64, Option<f64>) {
    let starts = edges.iter().flat_map(|&g| [(g, g), (g - length, g)]);
    let all = starts.chain(middles.iter().map(|&g| (g - length / 2.0, g)));
    let nearest = all.min_by(|a, b| (a.0 - at).abs().total_cmp(&(b.0 - at).abs()));
    match nearest.filter(|(start, _)| (start - at).abs() <= near) {
        Some((start, guide)) => (start, Some(guide)),
        None => (round(at), None),
    }
}

/// The line of the squares that is close to a place; they begin at `from`.
fn on_line(at: f64, cell: f64, from: f64, near: f64) -> Option<f64> {
    let line = tenth(from + round((at - from) / cell) * cell);
    ((line - at).abs() <= near.min(0.3 * cell)).then_some(line)
}

/// Where a frame is put that was moved by so many millimetres, and the guides it clings to: one across, one down.
pub fn moved_place(e: &Frame, (dx, dy): (f64, f64), reach: Reach, guides: &Guides, near: f64) -> (Size, [Option<f64>; 2]) {
    let (mut x, across) = cling(e.x + dx, e.width, &guides.edges_across, &guides.middles_across, near);
    let (mut y, down) = cling(e.y + dy, e.height, &guides.edges_down, &guides.middles_down, near);
    if let (Kind::Table, Some((cell, left, top))) = (e.kind, guides.squares) {
        if across.is_none() {
            x = on_line(e.x + dx, cell, left, near).unwrap_or(x);
        }
        if down.is_none() {
            y = on_line(e.y + dy, cell, top, near).unwrap_or(y);
        }
    }
    let size = Size { place: Some((x, y)), ..Size::of(e) }.within(e, reach);
    let stays = |guide: Option<f64>, wanted: f64, got: Option<f64>| guide.filter(|_| got == Some(wanted));
    let place = size.place;
    (size, [stays(across, x, place.map(|p| p.0)), stays(down, y, place.map(|p| p.1))])
}

/// `Math.round` of the page: halves up.
fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn tenth(v: f64) -> f64 {
    round(v * 10.0) / 10.0
}

/// Whole millimetres, within the limits.
fn within(v: f64, least: f64, most: f64) -> f64 {
    (most + 1e-6).floor().min((least - 1e-6).ceil().max(round(v)))
}

/// `stretchedSize`: the size of a frame whose grip was moved by so many millimetres.
pub fn stretched_size(e: &Frame, grip: Grip, dx: f64, dy: f64) -> Size {
    if let Grip::Column(n) = grip {
        // the border of two columns: what one gets the other loses
        let (a, b) = (e.columns[n - 1], e.columns[n]);
        let least = LEAST_COLUMN.min(a).min(b);
        let by = (b - least).min((least - a).max(dx));
        let mut columns = e.columns.clone();
        columns[n - 1] = tenth(a + by);
        columns[n] = tenth(a + b - tenth(a + by));
        return Size { columns: Some(columns), ..Size::of(e) };
    }
    let (side, down) = grip.moves();
    let shape = e.height / e.width;
    let twice = if e.align == Align::Center && !e.free { 2.0 } else { 1.0 }; // it grows to both sides
    let mut width = e.width + side * twice * dx;
    let grows = if e.kind == Kind::Photo { twice } else { 1.0 }; // a photo in the middle grows up and down too
    let height = if down { e.height + grows * dy } else { e.height };
    if e.keeps_shape() {
        if side == 0.0 || down && (height / shape - e.width).abs() > (width - e.width).abs() {
            width = height / shape;
        }
        width = if e.kind == Kind::Formula {
            tenth(e.most.min(e.least.max(width)))
        } else {
            within(width, e.least, e.most.min(e.tallest / shape))
        };
        // the edge that is not held stays where it is
        let place = e.free.then_some((if side < 0.0 { e.x + e.width - width } else { e.x }, e.y));
        return Size { width, height: tenth(width * shape), columns: None, place };
    }
    let width = if side == 0.0 { e.width } else { within(width, e.least, e.most) };
    let height = if e.only_wide() || !down { e.height } else { within(height, e.least, e.tallest) };
    // the edge that is not held stays where it is
    let place = e.free.then_some((if side < 0.0 { e.x + e.width - width } else { e.x }, e.y));
    Size { width, height, columns: None, place }
}

/// `stretchedPlace`: where its frame is then: the top stays, and the edge it stands at.
pub fn stretched_place(e: &Frame, size: &Size) -> (f64, f64) {
    if let Some(place) = size.place {
        return place;
    }
    let rest = size.width - e.width;
    let x = e.x
        - match e.align {
            Align::Left => 0.0,
            Align::Center => rest / 2.0,
            Align::Right => rest,
        };
    let y = if e.kind == Kind::Photo && e.align == Align::Center { e.y - (size.height - e.height) / 2.0 } else { e.y };
    (x, y)
}

/// `movedSide`: the side a frame is nearer to when it was moved by so many millimetres.
pub fn moved_side(e: &Frame, dx: f64) -> Align {
    let free = e.most - e.width;
    let left = e.x
        - match e.align {
            Align::Left => 0.0,
            Align::Center => free / 2.0,
            Align::Right => free,
        };
    let at = if free > 1.0 { (e.x + dx - left) / free } else { 0.5 };
    if at < 0.25 {
        Align::Left
    } else if at > 0.75 {
        Align::Right
    } else {
        Align::Center
    }
}

/// The run of backticks or tildes a fence opens with: up to three spaces, then three or more.
fn fence_mark(line: &str) -> Option<&str> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let c = rest.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = rest.len() - rest.trim_start_matches(c).len();
    (run >= 3).then(|| &rest[..run])
}

fn fence_end(lines: &[String], a: usize) -> usize {
    let Some(mark) = fence_mark(&lines[a]) else { return lines.len() };
    (a + 1..lines.len()).find(|&n| lines[n].trim().starts_with(mark)).unwrap_or(lines.len())
}

/// `^\s*key\s*=`, case aside.
fn says(line: &str, key: &str) -> bool {
    let line = line.trim_start();
    line.get(..key.len()).is_some_and(|start| start.eq_ignore_ascii_case(key)) && line[key.len()..].trim_start().starts_with('=')
}

/// `^\s*((width|level)\s*=|align\s*=\s*(left|center|right)\s*$)`: a setting of a QR code, not its content.
fn is_setting(line: &str) -> bool {
    let value = |key: &str| {
        let line = line.trim_start();
        line.get(..key.len())
            .filter(|start| start.eq_ignore_ascii_case(key))
            .and_then(|_| line[key.len()..].trim_start().strip_prefix('='))
            .map(str::trim)
    };
    says(line, "width")
        || says(line, "level")
        || value("align").is_some_and(|v| ["left", "center", "right"].iter().any(|side| v.eq_ignore_ascii_case(side)))
}

/// `setInFence`: a setting of a ```qr or ```graph. A QR code has settings only at its ends, what is between them is its
/// content.
fn set_in_fence(lines: &mut Vec<String>, a: usize, key: &str, value: Option<&str>, at_the_ends: bool) {
    let end = fence_end(lines, a);
    let mut places = Vec::new();
    if at_the_ends {
        let free = |line: &String| line.trim().is_empty() || is_setting(line);
        let mut n = a + 1;
        while n < end && free(&lines[n]) {
            places.push(n);
            n += 1;
        }
        let mut n = end - 1;
        while n > a && free(&lines[n]) {
            places.push(n);
            n -= 1;
        }
    } else {
        places.extend(a + 1..end);
    }
    let mut found: Vec<usize> = places.into_iter().filter(|&n| says(&lines[n], key)).collect();
    let Some(value) = value else {
        found.sort_unstable();
        found.dedup();
        for n in found.into_iter().rev() {
            lines.remove(n);
        }
        return;
    };
    for &n in &found {
        lines[n] = format!("{key} = {value}");
    }
    if found.is_empty() {
        lines.insert(a + 1, format!("{key} = {value}"));
    }
}

/// `^\s*<!--\s*table:\s*(.*?)\s*-->\s*$`: what the line of settings of a table says.
fn table_options(line: &str) -> Option<&str> {
    let inner = line.trim().strip_prefix("<!--")?.strip_suffix("-->")?.trim_start();
    Some(inner.strip_prefix("table:")?.trim())
}

/// A width of a column as a table says it: `*` or a number of up to three digits, with a fraction perhaps.
fn is_width(word: &str) -> bool {
    if word == "*" {
        return true;
    }
    let (whole, part) = word.split_once('.').map_or((word, None), |(w, p)| (w, Some(p)));
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits(whole) && whole.len() <= 3 && part.is_none_or(digits)
}

/// What a word of the settings of a table says of its place on the sheet: `x=20`, `y=40`, `sheet=2`.
pub fn says_place(word: &str) -> bool {
    word.split_once('=').is_some_and(|(key, _)| ["x", "y", "sheet"].iter().any(|k| key.eq_ignore_ascii_case(k)))
}

/// `writeTableOptions`: the line of settings above a table: widths, where it stands, the rest it said; none if it says
/// nothing.
fn write_table_options(lines: &mut Vec<String>, a: usize, had: bool, words: &[String], widths: &[String], stands: &[String]) {
    let is_side = |w: &str| ["center", "right", "left"].contains(&w);
    let kept = words.iter().filter(|w| !is_width(w) && !is_side(w) && !says_place(w));
    let all: Vec<String> = widths.iter().chain(stands).chain(kept).cloned().collect();
    let line = (!all.is_empty()).then(|| format!("<!-- table: {} -->", all.join(" ")));
    match (had, line) {
        (true, Some(line)) => lines[a] = line,
        (true, None) => {
            lines.remove(a);
        }
        (false, Some(line)) => lines.insert(a, line),
        (false, None) => {}
    }
}

/// The word for the side a table stands at.
fn side_of(align: Align) -> Vec<String> {
    (align != Align::Left).then(|| align.as_str().to_owned()).into_iter().collect()
}

/// The words for the place a table was put to. The next piece of one only goes to the side.
fn place_words(e: &Frame, (x, y): (f64, f64), words: &[String]) -> Vec<String> {
    let mut all = vec![format!("x={}", number(tenth(x)))];
    if e.free && e.began {
        let said = |w: &&String| says_place(w) && !w.to_ascii_lowercase().starts_with("x=");
        all.extend(words.iter().filter(said).cloned());
    } else {
        all.push(format!("y={}", number(tenth(y))));
        all.extend((e.sheet > 0).then(|| format!("sheet={}", e.sheet + 1)));
    }
    all
}

/// A number as the page writes one: 35, 35.5.
fn number(v: f64) -> String {
    format!("{v}")
}

/// The first line of a frame in `lines`, if it is still there.
fn first_line(e: &Frame, lines: &[String]) -> Option<usize> {
    e.lines.as_ref().map(|lines| lines.start).filter(|&a| a < lines.len())
}

/// The words of the line of settings of a table at `a`, whether there is one, and whether a table follows.
fn table_at(lines: &[String], a: usize) -> Option<(bool, Vec<String>)> {
    let options = table_options(&lines[a]);
    let row = lines.get(if options.is_some() { a + 1 } else { a })?;
    row.contains('|')
        .then(|| (options.is_some(), options.map(|o| o.split_whitespace().map(str::to_owned).collect()).unwrap_or_default()))
}

fn split(text: &str) -> Vec<String> {
    text.split('\n').map(str::to_owned).collect()
}

/// `stretchText`: the text with the frame in its new size; none if it is not there any more.
pub fn stretch_text(text: &str, e: &Frame, size: &Size) -> Option<String> {
    let mut lines = split(text);
    let a = first_line(e, &lines)?;
    match e.kind {
        Kind::Picture => {
            let mut picture = picture_line(&lines[a])?;
            let said: Option<f64> = picture.get("width").parse().ok();
            if size.width != e.width {
                picture.set("width", &number(size.width));
            } else if size.place.is_some() && said.is_none_or(|said| (said - e.width).abs() > 0.05) {
                // out of the text there is more room: it stays as large as it is
                picture.set("width", &number(tenth(e.width)));
            }
            if let Some((x, y)) = size.place {
                picture.put(Some(Spot { sheet: e.sheet + 1, x: tenth(x), y: tenth(y) }));
            }
            lines[a] = picture.write();
        }
        Kind::Table => {
            let (had, words) = table_at(&lines, a)?;
            let widths: Vec<String> = match &size.columns {
                Some(columns) => columns.iter().map(|w| number(*w)).collect(),
                // one that is only moved says of its columns what it said
                None if size.place.is_some() && size.width == e.width => words.iter().filter(|w| is_width(w)).cloned().collect(),
                None => e.columns.iter().map(|w| number(tenth(w * size.width / e.width))).collect(),
            };
            let stands = size.place.map_or_else(|| side_of(e.align), |place| place_words(e, place, &words));
            write_table_options(&mut lines, a, had, &words, &widths, &stands);
        }
        Kind::Formula => {
            let lasting = e.lines.as_ref().map_or(a + 1, |l| l.end).min(lines.len());
            let last = lasting.checked_sub(1)?;
            let end = lines[last].rfind("$$")?;
            if !lines[a].trim_start().starts_with("$$") {
                return None;
            }
            let percent = round(100.0 * e.scale * size.width / e.width);
            let size = if percent == 100.0 { String::new() } else { format!("{{size={percent}}}") };
            lines[last] = format!("{}{size}", &lines[last][..end + 2]);
        }
        _ => {
            fence_mark(&lines[a])?;
            if e.kind == Kind::Graph {
                // or it follows the width
                set_in_fence(&mut lines, a, "height", Some(&number(round(size.height))), false);
            }
            set_in_fence(&mut lines, a, "width", Some(&number(size.width)), e.kind == Kind::Qr);
        }
    }
    Some(lines.join("\n"))
}

/// `alignText`: the text with the frame at the left, in the middle or at the right.
pub fn align_text(text: &str, e: &Frame, align: Align) -> Option<String> {
    let mut lines = split(text);
    let a = first_line(e, &lines)?;
    match e.kind {
        Kind::Picture => {
            let mut picture = picture_line(&lines[a])?;
            picture.set("align", align.as_str());
            lines[a] = picture.write();
        }
        Kind::Table => {
            let (had, words) = table_at(&lines, a)?;
            let widths: Vec<String> = words.iter().filter(|w| is_width(w)).cloned().collect();
            write_table_options(&mut lines, a, had, &words, &widths, &side_of(align));
        }
        _ => {
            fence_mark(&lines[a])?;
            let side = (align != Align::Center).then(|| align.as_str());
            set_in_fence(&mut lines, a, "align", side, e.kind == Kind::Qr);
        }
    }
    Some(lines.join("\n"))
}

/// The place in the text where line `n` starts.
fn line_start(lines: &[String], n: usize) -> usize {
    lines[..n].iter().map(|line| line.len() + 1).sum()
}

/// `removeText`: the text without the frame, and where the cursor is then.
pub fn remove_text(text: &str, e: &Frame) -> Option<(String, usize)> {
    let mut lines = split(text);
    let Range { start: a, end: b } = e.lines.clone()?;
    if a >= lines.len() {
        return None;
    }
    let mut last = b.min(lines.len());
    // one blank line is enough
    if last < lines.len() && lines[last].trim().is_empty() && (a == 0 || lines[a - 1].trim().is_empty()) {
        last += 1;
    }
    let start = line_start(&lines, a);
    lines.drain(a..last);
    let after = lines.join("\n");
    let at = start.min(after.len());
    Some((after, at))
}

/// `selectText`: where the lines of the frame are in the text.
pub fn select_text(text: &str, e: &Frame) -> Option<Range<usize>> {
    let lines = split(text);
    let Range { start: a, end: b } = e.lines.clone()?;
    let (a, b) = (a.min(lines.len()), b.min(lines.len()));
    let start = line_start(&lines, a);
    Some(start..start + lines[a..b].join("\n").len())
}

/// A word written on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub sheet: usize,
    pub block: usize,
    /// Of its left edge and of the line it stands on, mm.
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub text: String,
}

fn is_letter(c: char) -> bool {
    c.is_alphanumeric()
}

/// A word without the signs around it.
fn bare_word(text: &str) -> &str {
    text.trim_matches(|c: char| !is_letter(c))
}

/// Where `bare` is in `part`: with no letter before it if asked, and none after it if asked; as a search from the
/// left finds them, one after another.
fn found(part: &str, bare: &str, alone_before: bool, alone_after: bool) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = part[at..].find(bare).map(|i| at + i) {
        let before = part[..i].chars().next_back().is_none_or(|c| !is_letter(c));
        let after = part[i + bare.len()..].chars().next().is_none_or(|c| !is_letter(c));
        if (!alone_before || before) && (!alone_after || after) {
            out.push(i);
            at = i + bare.len();
        } else {
            at = i + part[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    out
}

/// `wordInText`: where the word at a place of the sheet is in the text: the same one of the same words.
pub fn word_in_text(text: &str, words: &[Word], places: &[Range<usize>], sheet: usize, x: f64, y: f64) -> Option<Range<usize>> {
    let far = |w: &Word| (0f64.max(w.x - x).max(x - w.x - w.width)).hypot(0f64.max(y - w.y - 1.0).max(w.y - 4.5 - y));
    let mut nearest: Option<(f64, usize)> = None;
    for (n, w) in words.iter().enumerate() {
        if w.sheet == sheet && !bare_word(&w.text).is_empty() && nearest.is_none_or(|(d, _)| far(w) < d) {
            nearest = Some((far(w), n));
        }
    }
    let (distance, n) = nearest?;
    if distance > 4.0 {
        return None;
    }
    let word = &words[n];
    let bare = bare_word(&word.text);
    let place = places.get(word.block);
    let lines = split(text);
    let at = |line: usize| line_start(&lines, line.min(lines.len())).min(text.len());
    let (from, to) = place.map_or((0, text.len()), |p| (at(p.start), at(p.end)));
    let to = to.max(from);
    let same = words[..n].iter().filter(|w| (place.is_none() || w.block == word.block) && bare_word(&w.text) == bare).count();
    let part = &text[from..to];
    for (before, after) in [(true, true), (true, false), (false, true), (false, false)] {
        let hits = found(part, bare, before, after);
        if let Some(&hit) = hits.get(same.min(hits.len().saturating_sub(1))) {
            return Some(from + hit..from + hit + bare.len());
        }
    }
    place.map(|_| from..from) // a word written otherwise than typed
}

#[cfg(test)]
mod tests {
    use super::*;
    use vecscribe_fonts::FontLibrary;
    use vecscribe_layout::{HandStyle, HandStyleData, SheetSpec, SheetSpecData};
    use vecscribe_notes::{Note, NoteOptions, note_from_text};
    use vecscribe_text::Format;
    use vecscribe_text::markdown::parse_markdown;
    use vecscribe_text::model::Block;

    const QR: &str = "```qr\nhttps://example.com\n```";
    const GRAPH: &str = "```graph\ny = x^2\n```";
    const TABLE: &str = "| а | б |\n|---|---|\n| 1 | 2 |";

    fn options() -> NoteOptions {
        let library = FontLibrary::new(std::env::temp_dir().join("vecscribe-frames-no-fonts"));
        NoteOptions {
            sheet: SheetSpec::new(SheetSpecData::default()).expect("a sheet"),
            style: HandStyle::new(HandStyleData::default()).expect("a hand"),
            fonts: library.chain(None).expect("fonts"),
            technical: library.chain(Some(vecscribe_fonts::TECHNICAL_FONT)).expect("fonts"),
        }
    }

    /// A small picture the layout draws.
    fn picture(_: &str) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        {
            let mut png = png::Encoder::new(&mut out, 30, 20);
            png.set_color(png::ColorType::Grayscale);
            let pixels: Vec<u8> = (0..600).map(|i| if (i % 30) < 15 { 0 } else { 255 }).collect();
            png.write_header().expect("a header").write_image_data(&pixels).expect("pixels");
        }
        Some(out)
    }

    fn laid(text: &str) -> Note {
        note_from_text(text, Format::Markdown, &options(), &picture).expect("laid out")
    }

    fn frames(text: &str) -> Vec<Frame> {
        let note = laid(text);
        note.elements.iter().map(|e| Frame::of(e, Some(&note.places))).collect()
    }

    fn one(text: &str) -> Frame {
        let mut all = frames(text);
        assert_eq!(all.len(), 1, "{text}: {all:?}");
        all.remove(0)
    }

    fn stretched(text: &str, e: &Frame, width: f64, height: Option<f64>) -> Option<String> {
        stretch_text(text, e, &Size { width, height: height.unwrap_or(e.height), ..Size::of(e) })
    }

    fn element(kind: Kind, align: Align, width: f64, height: f64) -> Frame {
        Frame {
            kind,
            sheet: 0,
            x: 50.0,
            y: 50.0,
            width,
            height,
            align,
            least: 20.0,
            most: 100.0,
            tallest: 180.0,
            columns: Vec::new(),
            scale: 1.0,
            free: false,
            began: false,
            goes_on: false,
            lines: None,
        }
    }

    fn qr() -> Frame {
        element(Kind::Qr, Align::Left, 40.0, 40.0)
    }

    #[test]
    fn every_element_is_framed_and_comes_from_its_lines() {
        let text = format!(
            "# Тема\n\nСлова.\n\n{QR}\n\nЕщё слова\nи ещё.\n\n![подпись](a.png){{width=50}}\n\n{GRAPH}\n\n{TABLE}\n\nКонец."
        );
        let found = frames(&text);
        let kinds: Vec<Kind> = found.iter().map(|f| f.kind).collect();
        assert_eq!(kinds, [Kind::Qr, Kind::Picture, Kind::Graph, Kind::Table]);
        let lines: Vec<&str> = text.split('\n').collect();
        for (e, start) in found.iter().zip(["```qr", "![подпись]", "```graph", "| а"]) {
            let Range { start: a, end: b } = e.lines.clone().expect("its lines");
            assert!(lines[a].starts_with(start) && (b == lines.len() || lines[b].trim().is_empty()), "{e:?}");
            assert!(e.least <= e.width && e.width <= e.most + 0.01 && e.height <= e.tallest + 0.01, "{e:?}");
        }
    }

    #[test]
    fn the_text_says_the_new_size_and_the_sheet_has_it() {
        let cases: [(&str, f64, Option<f64>); 12] = [
            (QR, 44.0, None),
            ("```qr\nhttps://example.com\nwidth = 25\n```", 44.0, None),
            ("```qr\nwidth=40\nlevel = H\nhttps://example.com\n```", 44.0, None),
            ("```qr\nhttps://a.b\nwidth = 9\nhttps://c.d\n```", 50.0, None),
            (GRAPH, 70.0, Some(70.0)),
            ("```graph\ny = x^2\nwidth = 60\nheight = 40\n```", 70.0, Some(55.0)),
            ("![](a.png){width=60 mode=lines}", 35.0, None),
            (TABLE, 60.0, None),
            (r"$$\frac{a}{b}=x$$", 40.0, None),
            (r"$$\frac{a}{b}=x$${size=150}", 40.0, None),
            ("$$\n\\frac{a}{b}=x\n$$", 40.0, None),
            ("<!-- table: 20 * noheader -->\n| а | б |\n|---|---|\n| 1 | 2 |", 60.0, None),
        ];
        for (block, width, height) in cases {
            let text = format!("Слова перед ним.\n\n{block}\n\nСлова после.");
            let before = one(&text);
            let after_text = stretched(&text, &before, width, height).unwrap_or_else(|| panic!("{block}"));
            let after = one(&after_text);
            assert_eq!(after.kind, before.kind);
            assert!((after.width - width).abs() <= 0.2, "{block}: {} for {width}\n{after_text}", after.width);
            if let Some(height) = height {
                assert!((after.height - height).abs() <= 0.2, "{block}: {} for {height}", after.height);
            }
            let blocks = parse_markdown(&after_text).expect("read");
            assert_eq!(blocks.first().map(Block::text).as_deref(), Some("Слова перед ним."));
            assert_eq!(blocks.last().map(Block::text).as_deref(), Some("Слова после."));
        }
    }

    #[test]
    fn what_was_chosen_before_stays() {
        let text = "![подпись](a.png){width=60 mode=waves align=right}";
        let after = stretched(text, &one(text), 40.0, None).expect("stretched");
        assert!(after.contains("width=40 ") || after.contains("width=40}"), "{after}");
        assert!(after.contains("mode=waves") && after.contains("align=right") && after.contains("подпись"), "{after}");
        let table = format!("<!-- table: 20 * noheader -->\n{TABLE}");
        assert!(stretched(&table, &one(&table), 50.0, None).expect("stretched").contains("noheader"));
    }

    #[test]
    fn a_qr_code_that_says_it_twice_is_changed_once_and_again() {
        let mut text = "```qr\nhello\nwidth = 30\n```".to_owned();
        for width in [35.0, 41.0, 52.0] {
            text = stretched(&text, &one(&text), width, None).expect("stretched");
        }
        assert_eq!(text.matches("width").count(), 1);
        assert!(text.contains("width = 52"), "{text}");
    }

    #[test]
    fn the_content_of_a_qr_code_is_never_touched() {
        let content = "https://a.b/?x=1\nwidth = 9 is content\nlevel = not\nhttps://c.d";
        let text = format!("```qr\n{content}\n```");
        let e = one(&text);
        assert!(e.width > 9.0);
        let after = stretched(&text, &e, 60.0, None).expect("stretched");
        assert_eq!(after, format!("```qr\nwidth = 60\n{content}\n```"));
        assert!((one(&after).width - 60.0).abs() < 1e-9);
    }

    #[test]
    fn text_that_changed_meanwhile_is_left_alone() {
        let e = one(QR);
        for text in ["", "просто слова", "# заголовок\n\nслова"] {
            assert_eq!(stretched(text, &e, 50.0, None), None, "{text}");
        }
        assert_eq!(stretched("слова", &one("![](a.png)"), 50.0, None), None);
    }

    fn size(e: &Frame, grip: Grip, dx: f64, dy: f64) -> (f64, f64) {
        let s = stretched_size(e, grip, dx, dy);
        (s.width, s.height)
    }

    #[test]
    fn a_grip_moves_the_edge_it_is_on() {
        assert_eq!(size(&qr(), Grip::Se, 10.0, 10.0).0, 50.0);
        assert_eq!(size(&qr(), Grip::Sw, -10.0, 10.0).0, 50.0);
        assert_eq!(size(&element(Kind::Qr, Align::Center, 40.0, 40.0), Grip::Se, 10.0, 0.0).0, 60.0, "it grows to both sides");
        assert_eq!(size(&element(Kind::Qr, Align::Right, 40.0, 40.0), Grip::Sw, -10.0, 0.0).0, 50.0);
    }

    #[test]
    fn the_shape_stays_and_the_limits_hold() {
        let e = Frame { tallest: 90.0, ..element(Kind::Qr, Align::Left, 40.0, 60.0) };
        assert_eq!(size(&e, Grip::Se, 1000.0, 0.0), (60.0, 90.0), "no higher than the sheet");
        assert_eq!(size(&qr(), Grip::Se, -1000.0, 0.0).0, 20.0);
        assert_eq!(size(&Frame { most: 70.0, ..qr() }, Grip::Se, 1000.0, 0.0).0, 70.0);
    }

    #[test]
    fn a_graph_has_a_width_and_a_height_and_a_table_a_width() {
        let g = element(Kind::Graph, Align::Left, 60.0, 40.0);
        assert_eq!(size(&g, Grip::E, 15.0, 0.0), (75.0, 40.0));
        assert_eq!(size(&g, Grip::S, 0.0, 15.0), (60.0, 55.0));
        assert_eq!(size(&g, Grip::Se, 15.0, 5.0), (75.0, 45.0));
        let t = element(Kind::Table, Align::Left, 60.0, 30.0);
        assert_eq!(size(&t, Grip::E, 20.0, 50.0), (80.0, 30.0));
    }

    #[test]
    fn a_corner_is_pulled_by_its_larger_move() {
        assert_eq!(size(&qr(), Grip::Se, 0.0, 20.0).0, 60.0);
        assert_eq!(size(&qr(), Grip::Se, 5.0, 20.0).0, 60.0);
    }

    #[test]
    fn a_move_is_drawn_where_the_layout_puts_it() {
        for align in ["left", "center", "right"] {
            let text = format!("![](a.png){{width=50 align={align}}}");
            let e = one(&text);
            let after = one(&stretched(&text, &e, 70.0, None).expect("stretched"));
            let (x, y) = stretched_place(&e, &Size { width: 70.0, height: after.height, ..Size::of(&e) });
            assert!((x - after.x).abs() <= 0.1 && (y - after.y).abs() <= 0.1, "{align}: {x},{y} for {},{}", after.x, after.y);
        }
    }

    #[test]
    fn a_formula_at_its_usual_size_says_nothing() {
        let text = r"$$\frac{a}{b}$${size=200}";
        let e = one(text);
        assert_eq!(e.scale, 2.0);
        assert_eq!(stretched(text, &e, e.width / 2.0, None).as_deref(), Some(r"$$\frac{a}{b}$$"));
    }

    #[test]
    fn an_element_is_moved_to_a_side_and_back() {
        for start in [QR.to_owned(), "```graph\ny = x\nwidth = 50\n```".to_owned(), "![](a.png){width=40}".to_owned()] {
            let (mut text, mut e) = (start.clone(), one(&start));
            let middle = e.x;
            let mut xs = Vec::new();
            for side in [Align::Left, Align::Right, Align::Center] {
                let changed = align_text(&text, &e, side).expect("moved");
                let moved = one(&changed);
                assert!(moved.align == side && (moved.width - e.width).abs() < 1e-9, "{changed}");
                xs.push(moved.x);
                (text, e) = (changed, moved);
            }
            assert!(xs[0] < xs[2] && xs[2] < xs[1] && (xs[2] - middle).abs() < 0.01, "{start}: {xs:?}");
            assert!(!text.contains("align"), "{text}");
        }
    }

    #[test]
    fn an_element_is_moved_to_the_side_it_is_nearer_to() {
        let e = Frame { most: 140.0, x: 65.0, ..element(Kind::Qr, Align::Center, 40.0, 40.0) };
        let sides: Vec<Align> = [-60.0, -10.0, 0.0, 10.0, 60.0].iter().map(|&dx| moved_side(&e, dx)).collect();
        assert_eq!(sides, [Align::Left, Align::Center, Align::Center, Align::Center, Align::Right]);
        let wide = Frame { most: 140.0, x: 15.0, ..element(Kind::Qr, Align::Center, 140.0, 40.0) };
        assert_eq!(moved_side(&wide, 50.0), Align::Center, "nowhere to go");
    }

    const REACH: Reach = [0.0, 0.0, 165.0, 205.0];

    #[test]
    fn a_picture_is_put_anywhere_and_stays_there() {
        let text = "Слова перед ним.\n\n![подпись](a.png){width=50 mode=waves align=right}\n\nСлова после.";
        let e = one(text);
        assert!(!e.free && e.moves_freely());
        let (size, _) = moved_place(&e, (31.0 - e.x, 97.3 - e.y), REACH, &Guides::default(), 2.0);
        assert_eq!(size.place, Some((31.0, 97.0)));
        let put = stretch_text(text, &e, &size).expect("put");
        assert!(put.contains("![подпись](a.png){width=50 mode=waves x=31 y=97 sheet=1}"), "{put}");
        let there = one(&put);
        assert!(there.free && (there.x, there.y, there.sheet) == (31.0, 97.0, 0), "{there:?}");
        assert!((there.width - e.width).abs() < 1e-9 && there.lines == e.lines);
        // again from there, and to the left its right edge stays
        let size = stretched_size(&there, Grip::Sw, -10.0, 0.0);
        assert_eq!((size.width, size.place), (60.0, Some((21.0, 97.0))));
        let wider = one(&stretch_text(&put, &there, &size).expect("stretched"));
        assert_eq!((wider.x, wider.y, wider.width), (21.0, 97.0, 60.0));
        assert_eq!(stretched_size(&there, Grip::Se, 10.0, 0.0).place, Some((31.0, 97.0)));
        // one that did not say how wide it is stays as wide, though there is more room now
        let text = "![](a.png)";
        let e = one(text);
        let put = stretch_text(text, &e, &Size { place: Some((3.0, 4.0)), ..Size::of(&e) }).expect("put");
        assert!((one(&put).width - e.width).abs() < 0.06, "{put}");
    }

    #[test]
    fn what_is_drawn_while_it_is_moved_is_what_the_layout_makes_of_it() {
        for text in ["![](a.png){width=50}", "![подпись под ним](a.png){width=50 x=20 y=20}"] {
            let e = one(text);
            for (dx, dy) in [(-500.0, -500.0), (500.0, 500.0), (500.0, -500.0), (12.4, 60.2)] {
                let (size, _) = moved_place(&e, (dx, dy), REACH, &Guides::default(), 2.0);
                let after = one(&stretch_text(text, &e, &size).expect("put"));
                let (x, y) = size.place.expect("a place");
                assert!((x - after.x).abs() < 0.11 && (y - after.y).abs() < 0.11, "{text} by {dx}, {dy}: {x}, {y}, {after:?}");
            }
            let wide = one(&stretch_text(text, &e, &Size { place: Some((100.0, 20.0)), ..Size::of(&e) }).expect("put"));
            let size = stretched_size(&wide, Grip::Se, 40.0, 0.0).within(&wide, REACH);
            assert_eq!((size.width, size.place), (90.0, Some((75.0, 20.0))), "pushed back from the edge");
        }
    }

    #[test]
    fn a_frame_clings_to_the_edges_and_the_middles() {
        let e = Frame { x: 50.0, y: 50.0, ..element(Kind::Picture, Align::Left, 40.0, 30.0) };
        let guides = Guides::new(REACH, Some([25.0, 160.0]));
        let to = |x: f64, y: f64| moved_place(&e, (x - 50.0, y - 50.0), REACH, &guides, 2.0);
        assert_eq!((to(26.5, 71.2).0.place, to(26.5, 71.2).1), (Some((25.0, 71.0)), [Some(25.0), None]));
        assert_eq!((to(118.7, 71.2).0.place, to(118.7, 71.2).1[0]), (Some((120.0, 71.0)), Some(160.0)), "its right edge");
        assert_eq!((to(64.0, 86.0).0.place, to(64.0, 86.0).1), (Some((62.5, 87.5)), [Some(82.5), Some(102.5)]));
        assert_eq!(to(-9.0, 400.0).0.place, Some((0.0, 175.0)));
        assert_eq!(to(100.4, 60.6), (Size { place: Some((100.0, 61.0)), ..Size::of(&e) }, [None, None]));
    }

    #[test]
    fn a_table_is_put_anywhere_and_stays_there() {
        let text = format!("Слова перед ней.\n\n<!-- table: 20 * noheader right -->\n{TABLE}\n\nСлова после.");
        let e = one(&text);
        assert!(!e.free && e.moves_freely() && e.align == Align::Right);
        let (size, _) = moved_place(&e, (31.0 - e.x, 97.3 - e.y), REACH, &Guides::default(), 2.0);
        let put = stretch_text(&text, &e, &size).expect("put");
        assert!(put.contains("\n<!-- table: 20 * x=31 y=97 noheader -->\n"), "{put}");
        let there = one(&put);
        assert!(there.free && (there.x, there.y, there.sheet) == (31.0, 97.0, 0), "{there:?}");
        assert!((there.width - e.width).abs() < 1e-9 && there.lines == e.lines && there.columns == e.columns);
        // moved again; the side it once stood at is forgotten, and nothing is said twice
        let (size, _) = moved_place(&there, (10.0, -7.0), REACH, &Guides::default(), 2.0);
        let again = stretch_text(&put, &there, &size).expect("moved");
        assert!(again.contains("<!-- table: 20 * x=41 y=90 noheader -->"), "{again}");
        // a side puts it back into the text
        let back = align_text(&put, &there, Align::Center).expect("back");
        assert!(back.contains("<!-- table: 20 * center noheader -->") && !one(&back).free, "{back}");
        // one that said nothing says only its place
        let e = one(TABLE);
        let put = stretch_text(TABLE, &e, &Size { place: Some((3.5, 4.0)), ..Size::of(&e) }).expect("put");
        assert_eq!(put, format!("<!-- table: x=3.5 y=4 -->\n{TABLE}"));
        assert!((one(&put).width - e.width).abs() < 1e-9);
    }

    #[test]
    fn a_table_at_its_own_place_is_made_wider_at_either_edge() {
        let text = format!("<!-- table: 20 30 x=50 y=60 -->\n{TABLE}");
        let e = one(&text);
        assert_eq!(e.grips(), [Grip::W, Grip::E, Grip::Column(1)]);
        let grown = |grip, dx| {
            let size = stretched_size(&e, grip, dx, 0.0).within(&e, REACH);
            let after = one(&stretch_text(&text, &e, &size).expect("stretched"));
            assert!(size.place == Some((after.x, after.y)) && (size.width - after.width).abs() < 0.11, "{size:?}, {after:?}");
            (after.x, after.y, after.x + after.width)
        };
        assert_eq!(grown(Grip::E, 10.0), (50.0, 60.0, 110.0));
        assert_eq!(grown(Grip::W, -10.0), (40.0, 60.0, 100.0));
        assert_eq!(grown(Grip::Column(1), 5.0), (50.0, 60.0, 100.0));
    }

    #[test]
    fn a_table_on_several_sheets_is_moved_by_its_first_piece() {
        let rows: String = (0..60).map(|n| format!("\n| {n} | строка |")).collect();
        // a sheet with nothing on it is left out, so there is some text on the first one
        let text = format!("Текст\n\n<!-- table: 20 30 x=50 y=60 sheet=2 -->\n| № | что |\n|---|---|{rows}");
        let pieces = frames(&text);
        let [first, .., last] = &pieces[..] else { panic!("one piece: {pieces:?}") };
        assert!(first.goes_on && !first.began && last.began && !last.goes_on && first.sheet == 1, "{pieces:?}");
        // it may begin so low that only a little of it stays on its sheet
        let (size, _) = moved_place(first, (0.0, 80.0), REACH, &Guides::default(), 2.0);
        assert_eq!(size.place, Some((50.0, 140.0)));
        let after = stretch_text(&text, first, &size).expect("moved");
        assert!(after.contains("<!-- table: 20 30 x=50 y=140 sheet=2 -->"), "{after}");
        // the rest goes on from the top of the next sheet: it only goes to the side, and all of it does
        let (size, _) = moved_place(last, (12.0, 30.0), REACH, &Guides::default(), 2.0);
        assert_eq!(size.place, Some((62.0, last.y)));
        let after = stretch_text(&text, last, &size).expect("moved");
        assert!(after.contains("<!-- table: 20 30 x=62 y=60 sheet=2 -->"), "{after}");
        assert!(frames(&after).iter().all(|e| e.x == 62.0));
    }

    #[test]
    fn a_table_clings_to_the_squares_of_the_paper() {
        let e = Frame { x: 50.0, y: 50.0, ..element(Kind::Table, Align::Left, 40.0, 30.0) };
        let guides = Guides::new(REACH, Some([25.0, 160.0])).on_squares((5.0, 2.5, 0.0));
        let to = |e: &Frame, x: f64, y: f64, near: f64| moved_place(e, (x - 50.0, y - 50.0), REACH, &guides, near);
        assert_eq!(to(&e, 58.4, 71.2, 2.0), (Size { place: Some((57.5, 70.0)), ..Size::of(&e) }, [None, None]));
        assert_eq!(to(&e, 60.1, 72.4, 2.0).0.place, Some((60.0, 72.0)), "too far from any of them");
        assert_eq!(to(&e, 58.4, 71.2, -1.0).0.place, Some((58.0, 71.0)), "it is let go by the key");
        assert_eq!(to(&e, 26.0, 71.2, 2.0).1, [Some(25.0), None], "the edge of the text comes first");
        let picture = Frame { kind: Kind::Picture, ..e };
        assert_eq!(to(&picture, 58.4, 71.2, 2.0).0.place, Some((58.0, 71.0)), "a picture stands where it is put");
    }

    #[test]
    fn a_line_of_a_qr_code_that_looks_like_an_alignment_is_content() {
        let text = "```qr\nhttps://a.b\nalign = somewhere\n```";
        let e = one(text);
        assert_eq!(e.align, Align::Center);
        assert!(align_text(text, &e, Align::Left).expect("moved").split('\n').any(|line| line == "align = somewhere"));
    }

    #[test]
    fn the_border_of_two_columns_moves() {
        let text = "<!-- table: 20 30 40 noheader -->\n| а | б | в |\n|---|---|---|\n| 1 | 2 | 3 |";
        let e = one(text);
        assert_eq!(e.columns, [20.0, 30.0, 40.0]);
        assert_eq!(e.grips(), [Grip::E, Grip::Column(1), Grip::Column(2)]);
        let s = stretched_size(&e, Grip::Column(1), 7.0, 0.0);
        assert_eq!((s.columns.clone(), s.width), (Some(vec![27.0, 23.0, 40.0]), e.width));
        let after = stretch_text(text, &e, &s).expect("stretched");
        assert!(after.starts_with("<!-- table: 27 23 40 noheader -->"), "{after}");
        assert_eq!(one(&after).columns, [27.0, 23.0, 40.0]);
        assert_eq!(stretched_size(&e, Grip::Column(2), -1000.0, 0.0).columns, Some(vec![20.0, 8.0, 62.0]));
        assert_eq!(stretched_size(&e, Grip::Column(2), 1000.0, 0.0).columns, Some(vec![20.0, 62.0, 8.0]));
    }

    #[test]
    fn an_element_is_removed_and_nothing_else() {
        let blocks = [
            (QR.to_owned(), Kind::Qr),
            (GRAPH.to_owned(), Kind::Graph),
            (TABLE.to_owned(), Kind::Table),
            (format!("<!-- table: 20 30 -->\n{TABLE}"), Kind::Table),
            (r"$$\frac{a}{b}$${size=150}".to_owned(), Kind::Formula),
            ("$$\na\n$$".to_owned(), Kind::Formula),
            ("```qr\nhttps://a.b".to_owned(), Kind::Qr),
        ];
        for (block, kind) in &blocks {
            for around in ["Слова.\n\n{}\n\nЕщё.", "{}", "Слова.\n{}\nЕщё.", "{}\n\nЕщё."] {
                if *kind == Kind::Qr && !block.ends_with("```") && !(around.ends_with("{}") || around == "{}") {
                    continue;
                }
                let text = around.replace("{}", block);
                let Some(e) = frames(&text).into_iter().find(|e| e.kind == *kind) else { continue };
                let (after, at) = remove_text(&text, &e).expect("removed");
                assert!(frames(&after).is_empty(), "{text:?} → {after:?}");
                assert!(at <= after.len());
                for words in ["Слова.", "Ещё."] {
                    assert_eq!(text.contains(words), after.contains(words), "{text:?} → {after:?}");
                }
                assert!(!after.contains("\n\n\n"), "{after:?}");
            }
        }
    }

    #[test]
    fn the_lines_of_an_element_are_selected() {
        let text = format!("Слова.\n\n{QR}\n\nЕщё.");
        let chosen = select_text(&text, &one(&text)).expect("its lines");
        assert_eq!(&text[chosen], QR);
    }

    #[test]
    fn a_table_is_moved_to_the_right_and_back() {
        let mut text = TABLE.to_owned();
        for side in [Align::Right, Align::Center, Align::Left] {
            text = align_text(&text, &one(&text), side).expect("moved");
            assert_eq!(one(&text).align, side, "{text}");
        }
        assert!(!text.contains("table:"), "{text}");
        let start = format!("<!-- table: 20 30 noheader -->\n{TABLE}");
        let moved = align_text(&start, &one(&start), Align::Center).expect("moved");
        assert!(moved.starts_with("<!-- table: 20 30 center noheader -->"), "{moved}");
        assert_eq!(one(&moved).columns, [20.0, 30.0]);
        let right = format!("<!-- table: 20 30 right -->\n{TABLE}");
        assert_eq!(one(&stretched(&right, &one(&right), 60.0, None).expect("stretched")).align, Align::Right);
    }

    fn words(note: &Note) -> Vec<Word> {
        note.words
            .iter()
            .map(|w| Word { sheet: w.sheet, block: w.block, x: w.x, y: w.y, width: w.width, text: w.text.clone() })
            .collect()
    }

    /// The place of the `n`th word with `word` in it, as a click on its middle.
    fn on(note: &Note, word: &str, n: usize) -> (usize, f64, f64) {
        let w = note.words.iter().filter(|w| w.text.contains(word)).nth(n).expect("the word");
        (w.sheet, w.x + w.width / 2.0, w.y - 1.0)
    }

    fn word_place(text: &str, note: &Note, (sheet, x, y): (usize, f64, f64)) -> Option<Range<usize>> {
        word_in_text(text, &words(note), &note.places, sheet, x, y)
    }

    #[test]
    fn the_second_of_two_same_words_is_the_second() {
        let text = "Кот спит. Кот ест. Кот поёт.";
        let note = laid(text);
        let starts: Vec<usize> = (0..3).filter_map(|n| word_place(text, &note, on(&note, "Кот", n)).map(|r| r.start)).collect();
        assert_eq!(starts, text.match_indices("Кот").map(|(i, _)| i).collect::<Vec<_>>());
    }

    #[test]
    fn bold_and_lists_are_found_in_the_marked_text() {
        let text = "* один **важное** слово\n* второе слово";
        let note = laid(text);
        let place = word_place(text, &note, on(&note, "важное", 0)).expect("found");
        assert_eq!(&text[place], "важное");
        let place = word_place(text, &note, on(&note, "слово", 1)).expect("found");
        assert_eq!(place.start, text.rfind("слово").expect("there"));
        assert_eq!(word_place("Слово.", &laid("Слово."), (0, 100.0, 150.0)), None, "a place without words leads nowhere");
    }

    #[test]
    fn every_word_of_the_sheet_leads_to_itself() {
        let text = "# Первый заголовок\n\nАбзац в две\nстроки подряд.\n-> посередине <-\nЕщё абзац.\n\n* пункт один\n  продолжение \
                    пункта\n* пункт два\n    1. вложенный\n\n> цитата\n> в две строки\n\n| имя | число |\n|---|---|\n| альфа | 1 |\n\n## \
                    Второй заголовок\nПоследний абзац.";
        let note = laid(text);
        for w in &note.words {
            let bare: String = w.text.chars().filter(|c| c.is_alphanumeric()).collect();
            if bare.chars().count() < 3 || bare.chars().any(|c| c.is_ascii_digit()) {
                continue;
            }
            let place = word_place(text, &note, (w.sheet, w.x + w.width / 2.0, w.y - 1.0)).expect("found");
            let head: String = bare.to_lowercase().chars().take(3).collect();
            assert!(text[place.clone()].to_lowercase().contains(&head), "{w:?} → {:?}", &text[place]);
        }
    }

    #[test]
    fn found_words_stand_alone_first() {
        assert_eq!(found("ааа а", "а", true, true), [7]);
        assert_eq!(found("кот котик кот", "кот", true, true), [0, 18], "in bytes");
        assert_eq!(found("кот котик", "кот", true, false), [0, 7]);
        assert_eq!(bare_word("«слово»,"), "слово");
        assert_eq!(
            (fence_mark("   ```qr"), fence_mark("    ```"), fence_mark("~~~~ x"), fence_mark("``")),
            (Some("```"), None, Some("~~~~"), None)
        );
    }
}
