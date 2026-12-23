//! Note blocks laid out on notebook sheets.
//!
//! Baselines sit on the printed grid, words wrap (with hyphenation), and every letter or line becomes one mark: a list
//! of strokes in page millimetres.

use std::collections::{BTreeMap, VecDeque};
use std::f64::consts::PI;
use std::fmt;
use std::rc::Rc;

use serde_json::{Map, Value};
use vecscribe_fonts::{Typeface, kern, subscript, superscript, written_out};
use vecscribe_geometry::{Point, Stroke};
use vecscribe_parts::hyphenation::break_points;
use vecscribe_parts::random::PythonRandom;
use vecscribe_text::formula::{Formula, Place};
use vecscribe_text::model::{Align, Block, Figure, Kind, Picture, Shift, Span, Task};
use vecscribe_text::{is_alnum, is_alpha, is_space};

use crate::alive::Alive;
use crate::face::{Face, Shape};
use crate::formula::{FormulaBox, FormulaStyle, FormulaWriter};
use crate::hand::{Bend, join};
use crate::pens::Part;
use crate::python::{ceil, cos_sin, expand_tabs, largest, max, min, smallest, sum, whole};
use crate::table::TableLayout;
use crate::{HandStyle, SheetSpec};

mod free;

use free::{Free, in_flow};

const SCRIPT_SCALE: f64 = 0.6;
const DASHES: [char; 4] = ['—', '–', '-', '―'];
const BREAK_AFTER: [char; 4] = ['-', '/', '—', '–'];
const POINTS: [char; 4] = ['.', ',', ':', ';'];
/// Part of a formula, after which a line may end.
const PIECE: char = '\u{e000}';
const LAST_PIECE: char = '\u{e001}';
/// Of a line's height, that its letters may use above the line.
const ABOVE: f64 = 0.7;
/// And below it.
const BELOW: f64 = 0.3;
/// A note is never longer.
pub const MAX_PAGES: usize = 200;
/// A formula on a line of its own is made no smaller.
const SMALLEST: f64 = 0.5;
/// Nor larger.
const LARGEST: f64 = 4.0;

/// The strokes of one letter, or one ruled line.
pub type Mark = Vec<Stroke>;

/// One sheet of a note.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NotePage {
    /// In the order they are written.
    pub marks: Vec<Mark>,
    /// What each of the marks belongs to.
    pub parts: Vec<Part>,
}

impl NotePage {
    /// All strokes of the sheet.
    #[must_use]
    pub fn strokes(&self) -> Vec<Stroke> {
        self.marks.iter().flatten().cloned().collect()
    }

    /// The same of a sheet nobody needs any more.
    #[must_use]
    pub fn into_strokes(self) -> Vec<Stroke> {
        self.marks.into_iter().flatten().collect()
    }

    /// [`NotePage::into_strokes`], and what each of the strokes belongs to.
    #[must_use]
    pub fn into_strokes_and_parts(self) -> (Vec<Stroke>, Vec<Part>) {
        let of_mark = |(mark, &part): (&Mark, &Part)| std::iter::repeat_n(part, mark.len());
        let parts = self.marks.iter().zip(&self.parts).flat_map(of_mark).collect();
        (self.into_strokes(), parts)
    }
}

/// Why a picture in the text is not drawn; code and values are for translations.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    /// The word the page finds its translation by.
    pub code: String,
    /// What the translation fills in.
    pub values: Map<String, Value>,
    /// In English.
    pub message: String,
}

/// A picture made ready to be placed.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureStrokes {
    /// Mm from its top left corner.
    pub strokes: Vec<Stroke>,
    /// Mm.
    pub width: f64,
    /// Mm.
    pub height: f64,
    /// Letters it could not write.
    pub missing: Vec<String>,
    /// Mm, the width it cannot go below.
    pub least: f64,
}

/// Draws a picture within a width and a height, in mm.
pub type DrawPicture<'d> = dyn FnMut(&Picture, f64, f64) -> Result<PictureStrokes, Problem> + 'd;

/// What stands in a frame of its own, so that it can be made larger or smaller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ElementKind {
    /// A drawing or a photo in a text.
    Picture,
    /// A photo on a sheet of its own.
    Photo,
    /// A drawing on a sheet of its own.
    Drawing,
    /// A QR code.
    Qr,
    /// A graph.
    Graph,
    /// A table.
    Table,
    /// A formula on a line of its own.
    Formula,
}

impl ElementKind {
    /// The word the page knows it by.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Picture => "picture",
            Self::Photo => "photo",
            Self::Drawing => "drawing",
            Self::Qr => "qr",
            Self::Graph => "graph",
            Self::Table => "table",
            Self::Formula => "formula",
        }
    }
}

/// A frame on a sheet; lengths in mm.
#[derive(Debug, Clone, PartialEq)]
pub struct Element {
    /// What is in it.
    pub kind: ElementKind,
    /// Counted from 0.
    pub sheet: usize,
    /// Its number among the blocks.
    pub block: usize,
    /// Left edge.
    pub x: f64,
    /// Top edge.
    pub y: f64,
    /// Width.
    pub width: f64,
    /// Height.
    pub height: f64,
    /// Where it stands.
    pub align: Align,
    /// The narrowest it may be made.
    pub least: f64,
    /// The widest.
    pub most: f64,
    /// The highest.
    pub tallest: f64,
    /// Of a table.
    pub columns: Vec<f64>,
    /// Of a formula.
    pub scale: f64,
    /// Whether it stands at a place of its own and not in the text.
    pub free: bool,
    /// Whether another part of the same table stands before it: this one goes on from there.
    pub began: bool,
    /// Whether the table goes on in another frame.
    pub goes_on: bool,
}

/// Where a word was written.
#[derive(Debug, Clone, PartialEq)]
pub struct WrittenWord {
    /// Counted from 0.
    pub sheet: usize,
    /// Its number among the blocks.
    pub block: usize,
    /// Of its left edge, mm.
    pub x: f64,
    /// Of the line it stands on, mm.
    pub y: f64,
    /// Mm.
    pub width: f64,
    /// The word.
    pub text: String,
}

/// A note on its sheets.
#[derive(Debug, Clone, PartialEq)]
pub struct NoteResult {
    /// The sheets, at least one.
    pub pages: Vec<NotePage>,
    /// Letters and signs that could not be drawn, in order.
    pub missing: Vec<String>,
    /// "picture", "equation", "file": how many are left out.
    pub left_out: BTreeMap<String, usize>,
    /// Why fenced pictures are not drawn.
    pub problems: Vec<Problem>,
    /// What can be stretched.
    pub elements: Vec<Element>,
    /// Every word.
    pub words: Vec<WrittenWord>,
}

/// Why there is no note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LayoutError {
    /// It would take more than [`MAX_PAGES`] sheets.
    TooLong,
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the note is longer than {MAX_PAGES} pages"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// How a letter is decorated, and whether it stands high or low.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Style {
    underline: bool,
    wavy: bool,
    strike: bool,
    shift: Shift,
}

impl Style {
    fn of(span: &Span) -> Self {
        Self { underline: span.underline, wavy: span.wavy, strike: span.strike, shift: span.shift }
    }

    fn has(self, decoration: Decoration) -> bool {
        match decoration {
            Decoration::Underline => self.underline,
            Decoration::Wavy => self.wavy,
            Decoration::Strike => self.strike,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Decoration {
    Underline,
    Wavy,
    Strike,
}

const DECORATIONS: [Decoration; 3] = [Decoration::Underline, Decoration::Wavy, Decoration::Strike];

/// What a letter looks like.
#[derive(Debug, Clone)]
pub(crate) enum Look {
    /// A space inside a word that is never broken.
    Space,
    Glyph(Rc<Shape>),
    /// Part of a formula: drawn as it is.
    Piece(Rc<FormulaBox>),
}

#[derive(Debug, Clone)]
pub(crate) struct Letter {
    ch: char,
    style: Style,
    look: Look,
    /// Relative to the height of small letters.
    pub(crate) scale: f64,
    /// Up, in heights of small letters.
    raise_by: f64,
}

impl Letter {
    fn space(ch: char, style: Style, scale: f64) -> Self {
        Self { ch, style, look: Look::Space, scale, raise_by: 0.0 }
    }

    fn is_space(&self) -> bool {
        matches!(self.look, Look::Space)
    }

    pub(crate) fn piece(&self) -> Option<&FormulaBox> {
        match &self.look {
            Look::Piece(b) => Some(b),
            _ => None,
        }
    }

    fn shape_width(&self) -> Option<f64> {
        match &self.look {
            Look::Space => None,
            Look::Glyph(shape) => Some(shape.width),
            Look::Piece(b) => Some(b.width),
        }
    }
}

pub(crate) type Word = Vec<Letter>;

/// How many of the words that are still to be written fit into a line; nothing is taken from them yet.
struct Fitting {
    whole: usize,
    /// The part of the next word that fits, too, and what is left of it.
    cut: Option<(Word, Word)>,
}

impl Fitting {
    /// What the line will hold.
    fn line<'w>(&'w self, words: &'w VecDeque<Word>) -> impl Iterator<Item = &'w Word> {
        words.iter().take(self.whole).chain(self.cut.iter().map(|(head, _)| head))
    }

    fn take(self, words: &mut VecDeque<Word>) -> Vec<Word> {
        let mut line: Vec<Word> = words.drain(..self.whole).collect();
        if let Some((head, tail)) = self.cut {
            line.push(head);
            words.pop_front();
            // a letter or a formula wider than the line is all of its word: nothing of it is left
            if !tail.is_empty() {
                words.push_front(tail);
            }
        }
        line
    }
}

/// Lays blocks out on sheets.
pub(crate) struct NotebookLayout<'d> {
    pub(crate) sheet: SheetSpec,
    style: HandStyle,
    draw_picture: Option<&'d mut DrawPicture<'d>>,
    left_out: BTreeMap<String, usize>,
    problems: Vec<Problem>,
    elements: Vec<Element>,
    words: Vec<WrittenWord>,
    /// Of the block that is laid out.
    number: usize,
    /// What the letters and lines written now belong to.
    part: Part,
    face: Face,
    random: PythonRandom,
    alive: Alive,
    tan: f64,
    formulas: FormulaStyle,
    /// How far the last line reaches down more than usual, mm.
    pub(crate) hang: f64,
    pub(crate) pages: Vec<NotePage>,
    /// Baseline of the last written line.
    pub(crate) y: f64,
    pub(crate) too_long: bool,
    /// The pictures and tables with a place of their own, until they are drawn.
    free: Vec<Free>,
    /// The lines of the last paragraph: the left edge each was written from, and its baseline.
    lines: Vec<(f64, f64)>,
}

/// Lays a note out.
///
/// # Errors
///
/// [`LayoutError::TooLong`] for a note of more than [`MAX_PAGES`] sheets.
pub fn layout_note<'d>(
    blocks: &[Block],
    sheet: &SheetSpec,
    typeface: Typeface,
    style: &HandStyle,
    draw: Option<&'d mut DrawPicture<'d>>,
) -> Result<NoteResult, LayoutError> {
    NotebookLayout::new(sheet.clone(), typeface, style.clone(), draw).layout(blocks)
}

impl<'d> NotebookLayout<'d> {
    fn new(sheet: SheetSpec, typeface: Typeface, style: HandStyle, draw: Option<&'d mut DrawPicture<'d>>) -> Self {
        let tan = style.slant.to_radians().tan();
        let formulas = FormulaStyle {
            letter_gap: style.letter_gap,
            word_gap: style.word_gap,
            jitter: style.jitter,
            lean: tan,
            variety: style.bending(),
        };
        let mut layout = Self {
            random: PythonRandom::new(style.seed.unsigned_abs()),
            alive: Alive::new(style.seed.unsigned_abs(), style.living()),
            sheet,
            style,
            draw_picture: draw,
            left_out: BTreeMap::new(),
            problems: Vec::new(),
            elements: Vec::new(),
            words: Vec::new(),
            number: 0,
            part: Part::Text,
            face: Face::new(typeface),
            tan,
            formulas,
            hang: 0.0,
            pages: Vec::new(),
            y: 0.0,
            too_long: false,
            free: Vec::new(),
            lines: Vec::new(),
        };
        layout.new_page();
        layout
    }

    // -- public ------------------------------------------------------------- //
    fn layout(mut self, blocks: &[Block]) -> Result<NoteResult, LayoutError> {
        self.make_free(blocks);
        let flow = in_flow(blocks);
        // starting from zero, the first line starts at zero too
        let said = |&i: &usize| blocks[i].kind != Kind::Blank;
        let unindented = if self.sheet.from_zero { flow.iter().copied().find(said) } else { None };
        let last = flow.iter().copied().rfind(said);
        for (n, &i) in flow.iter().enumerate() {
            if self.too_long {
                break;
            }
            self.number = i;
            if blocks[i].kind == Kind::Blank && n > 0 && matches!(blocks[flow[n - 1]].kind, Kind::Heading { level } if level > 1)
            {
                continue; // a sub-heading stays with its text
            }
            self.block(&blocks[i], last > Some(i), unindented == Some(i));
        }
        if self.too_long {
            return Err(LayoutError::TooLong);
        }
        self.drop_empty();
        self.put_free();
        Ok(NoteResult {
            missing: self.face.missing(),
            pages: self.pages,
            left_out: self.left_out,
            problems: self.problems,
            elements: self.elements,
            words: self.words,
        })
    }

    /// Takes the last sheets away if there is nothing on them.
    fn drop_empty(&mut self) {
        while let sheet @ 1.. = self.pages.len() - 1
            && self.pages[sheet].marks.is_empty()
            && !self.free.iter().any(|f| f.sheet == sheet)
        {
            self.pages.pop();
        }
    }

    // -- page geometry ------------------------------------------------------- //
    pub(crate) fn xh(&self) -> f64 {
        self.style.x_height
    }

    /// Slanted letters lean over the right margin and descenders hang below the last line; where the plotter's reach
    /// ends there, leave room for them.
    pub(crate) fn left(&self) -> f64 {
        let lean = if self.sheet.from_zero { 0.15 * self.xh() } else { 0.0 };
        self.sheet.margins(self.pages.len() - 1).0 + lean
    }

    pub(crate) fn right(&self) -> f64 {
        let lean = if self.sheet.min_right != 0.0 { 0.6 * self.xh() } else { 0.0 };
        let margin = max(self.sheet.margins(self.pages.len() - 1).1, self.sheet.min_right + lean);
        self.sheet.width - margin
    }

    pub(crate) fn bottom(&self) -> f64 {
        let hang = if self.sheet.min_bottom != 0.0 { 1.1 * self.xh() } else { 0.0 };
        self.sheet.height - max(self.sheet.bottom, self.sheet.min_bottom + hang)
    }

    /// The first printed line at or below y.
    pub(crate) fn snap(&self, y: f64) -> f64 {
        let cell = self.sheet.cell;
        if cell <= 0.0 {
            return y;
        }
        self.sheet.grid_y + ceil((y - self.sheet.grid_y) / cell - 1e-6) * cell
    }

    pub(crate) fn new_page(&mut self) {
        if self.pages.len() >= MAX_PAGES {
            self.too_long = true;
        } else {
            self.pages.push(NotePage::default());
        }
        let first_line = |me: &Self| me.snap(me.top_edge() + min(me.sheet.line_step, 1.8 * me.xh()));
        let mut first = first_line(self);
        if first > self.bottom() && self.pages.len() == 1 {
            // nothing fits below the lines that are skipped
            self.pages.push(NotePage::default());
            first = first_line(self);
        }
        self.y = first - self.sheet.line_step;
        self.hang = 0.0;
    }

    /// Where this sheet begins; on the first one some lines may be written already.
    pub(crate) fn top_edge(&self) -> f64 {
        let skipped = if self.pages.len() == 1 { self.sheet.skip as f64 * self.sheet.line_step } else { 0.0 };
        self.sheet.top_edge() + skipped
    }

    pub(crate) fn page_is_fresh(&self) -> bool {
        self.pages.last().is_none_or(|p| p.marks.is_empty())
    }

    /// To the baseline of the next line, which may hold something high.
    fn advance<'w>(&mut self, line: impl IntoIterator<Item = &'w Word>) {
        let (above, below) = self.overhang(line, self.sheet.line_step);
        self.y = self.snap(self.y + self.sheet.line_step + self.hang + above);
        if self.y + below > self.bottom() + 1e-6 && !(self.page_is_fresh() && self.y <= self.bottom()) {
            self.new_page();
            self.y = self.snap(self.y + self.sheet.line_step);
        }
        self.hang = below;
    }

    /// How much more than a line of letters its formulas need above and below, mm.
    pub(crate) fn overhang<'w>(&self, line: impl IntoIterator<Item = &'w Word>, step: f64) -> (f64, f64) {
        let (up, down) = self.reach(line);
        (max(0.0, up - ABOVE * step), max(0.0, down - BELOW * step))
    }

    /// What the formulas of a line take above and below the baseline, with some air, mm.
    pub(crate) fn reach<'w>(&self, line: impl IntoIterator<Item = &'w Word>) -> (f64, f64) {
        let boxes: Vec<(&FormulaBox, f64)> = line.into_iter().flatten().filter_map(|c| c.piece().map(|b| (b, c.scale))).collect();
        if boxes.is_empty() {
            return (0.0, 0.0);
        }
        let air = 0.2 * self.xh();
        let up = largest(boxes.iter().map(|(b, k)| b.up * k)).unwrap_or(0.0);
        let down = largest(boxes.iter().map(|(b, k)| b.down * k)).unwrap_or(0.0);
        (up * self.xh() + air, down * self.xh() + air)
    }

    /// How far the page's first line must go down so its tall letters fit.
    ///
    /// Usually a fraction of a millimetre (a heading, "Й"): that one line then sits just below the printed line and the
    /// next ones are on the grid.
    fn first_line_drop(&self, words: &[Word]) -> f64 {
        if !self.page_is_fresh() {
            return 0.0;
        }
        let ascents = words.iter().flatten().filter(|c| !c.is_space()).map(|c| self.ascent(c));
        let mut ascent = largest(ascents).unwrap_or(0.0);
        ascent *= 1.0 + 0.08 * self.style.jitter + 0.07 * self.style.bending(); // taller, tilted or raised by chance
        ascent += 0.05 * self.style.living() * self.xh();
        max(0.0, self.sheet.min_top + ascent - self.y)
    }

    fn ascent(&self, letter: &Letter) -> f64 {
        match &letter.look {
            Look::Piece(b) => b.up * letter.scale * self.xh(),
            Look::Glyph(shape) => {
                let top = -smallest(shape.strokes.iter().flatten().map(|p| p.y)).unwrap_or(0.0);
                (top * letter.scale + letter.raise_by) * self.xh()
            }
            Look::Space => 0.0,
        }
    }

    fn lines_left(&self) -> i64 {
        whole((self.bottom() - self.y + 1e-6) / self.sheet.line_step)
    }

    // -- blocks --------------------------------------------------------------- //
    fn block(&mut self, b: &Block, following: bool, unindented: bool) {
        match &b.kind {
            Kind::PageBreak => {
                if !self.page_is_fresh() || self.has_free() {
                    self.new_page();
                }
            }
            Kind::Blank => {
                if !self.page_is_fresh() && self.lines_left() > 1 {
                    self.y = self.snap(self.y + self.hang + self.sheet.line_step);
                    self.hang = 0.0;
                }
            }
            Kind::Heading { level } => self.heading(b, *level, following),
            Kind::ListItem { level, marker, task } => self.list_item(b, *level, marker, *task),
            Kind::Quote { level } => self.quote(b, *level),
            Kind::Code => self.code(b),
            Kind::Rule => {
                self.advance(&[]);
                let (from, to) = if self.has_free() {
                    self.make_way(self.line_reach(&[], 1.0), self.least_beside(None))
                } else {
                    (self.left(), self.right())
                };
                let y = self.y - self.xh() / 2.0;
                self.line(&[Point::new(from, y), Point::new(to, y)]);
            }
            Kind::Table(table) => {
                if table.rows.first().is_some_and(|row| !row.is_empty()) {
                    let room = self.right() - self.left();
                    TableLayout::new(self, table, b.align, room).draw(self);
                }
            }
            Kind::Picture(figure) => self.picture(b, figure),
            Kind::Paragraph { indent, scale } => {
                if let [span] = &b.spans[..]
                    && let Some(math) = &span.math
                    && math.place == Place::Display
                {
                    self.display(b, *scale);
                } else {
                    let indent = if *indent && !unindented { self.style.indent } else { 0.0 };
                    self.paragraph(&b.spans, b.align, indent, 0.0, 1.0, None);
                }
            }
        }
    }

    /// A formula on a line of its own, framed by its ink.
    fn display(&mut self, b: &Block, scale: f64) {
        let (page, known) = (self.pages.len(), self.pages.last().map_or(0, |p| p.marks.len()));
        self.paragraph(&b.spans, b.align, 0.0, 0.0, scale, None);
        let Some(last) = self.pages.last() else { return };
        let marks = &last.marks[if self.pages.len() == page { known } else { 0 }..];
        let points: Vec<Point> = marks.iter().flatten().flatten().copied().collect();
        let (Some(x0), Some(y0)) = (smallest(points.iter().map(|p| p.x)), smallest(points.iter().map(|p| p.y))) else {
            return;
        };
        let width = largest(points.iter().map(|p| p.x)).unwrap_or(x0) - x0;
        let height = largest(points.iter().map(|p| p.y)).unwrap_or(y0) - y0;
        let one = width / scale;
        let most = min(LARGEST * one, self.right() - self.left());
        let frame = Frame { x: x0, y: y0, width, height };
        self.element(
            ElementKind::Formula,
            frame,
            b.align,
            min(width, SMALLEST * one),
            height * LARGEST / scale,
            Vec::new(),
            Some(most),
            scale,
        );
    }

    /// The strokes of a picture within a width and a height; one that cannot be drawn is told, and its kind is counted.
    fn drawn(&mut self, figure: &Figure, width: f64, height: f64) -> Result<PictureStrokes, Untold> {
        let picture = match figure {
            Figure::Picture(picture) => Some(picture),
            Figure::LostPicture | Figure::LostEquation => None,
        };
        let fenced = picture.is_some_and(|p| is_fenced(&p.name));
        let mut drawn = None;
        if let Some(picture) = picture
            && (!picture.data.is_empty() || fenced)
            && let Some(draw) = self.draw_picture.as_mut()
        {
            match draw(picture, width, height) {
                Ok(found) => drawn = Some(found),
                Err(problem) if fenced => {
                    self.problems.push(problem);
                    return Err(Untold);
                }
                Err(_) => {}
            }
        }
        let Some(drawn) = drawn else {
            let why = match figure {
                Figure::LostEquation => "equation",
                Figure::Picture(p) if p.data.is_empty() => "file",
                _ => "picture",
            };
            *self.left_out.entry(why.to_owned()).or_insert(0) += 1;
            return Err(Untold);
        };
        for name in &drawn.missing {
            self.face.lose(name);
        }
        Ok(drawn)
    }

    fn picture(&mut self, b: &Block, figure: &Figure) {
        let step = self.sheet.line_step;
        let caption = if b.text().chars().any(|c| !is_space(c)) { 1.2 * step } else { 0.0 };
        let (width, height) = (self.right() - self.left(), self.bottom() - self.sheet.top_edge() - caption);
        let Ok(drawn) = self.drawn(figure, width, height) else { return };
        let left = |me: &Self| me.left() + aligned(b.align, max(0.0, me.right() - me.left() - drawn.width));
        let below_free = |me: &Self, top: f64| me.below_free(left(me), drawn.width, top, drawn.height + caption);
        let mut top = if self.page_is_fresh() { self.top_edge() } else { self.y + self.hang + 0.5 * step };
        top = below_free(self, top);
        while top + drawn.height + caption > self.bottom() + 1e-6 && top > self.sheet.top_edge() + 1e-6 {
            self.new_page();
            top = below_free(self, self.top_edge());
            if self.too_long || !self.has_free() {
                break;
            }
        }
        let x = left(self);
        for stroke in &drawn.strokes {
            let moved: Vec<Point> = stroke.iter().map(|p| Point::new(x + p.x, top + p.y)).collect();
            self.line_of(&moved, Part::Picture);
        }
        let kind = match figure {
            Figure::Picture(p) if p.name.ends_with(".qr") => ElementKind::Qr,
            Figure::Picture(p) if p.name.ends_with(".graph") => ElementKind::Graph,
            _ => ElementKind::Picture,
        };
        let tallest = self.bottom() - self.sheet.top_edge() - caption;
        let frame = Frame { x, y: top, width: drawn.width, height: drawn.height };
        self.element(kind, frame, b.align, drawn.least, tallest, Vec::new(), None, 1.0);
        self.hang = 0.0;
        self.y = self.snap(top + drawn.height + 0.85 * step) - step;
        if caption != 0.0 {
            self.paragraph(&b.spans, b.align, 0.0, 0.0, 0.9, None);
        }
    }

    #[expect(clippy::too_many_arguments, reason = "as the frames of Python, by name")]
    pub(crate) fn element(
        &mut self,
        kind: ElementKind,
        frame: Frame,
        align: Align,
        least: f64,
        tallest: f64,
        columns: Vec<f64>,
        most: Option<f64>,
        scale: f64,
    ) {
        let most = most.filter(|&m| m != 0.0).unwrap_or_else(|| self.right() - self.left());
        self.elements.push(Element {
            kind,
            sheet: self.pages.len() - 1,
            block: self.number,
            x: frame.x,
            y: frame.y,
            width: frame.width,
            height: frame.height,
            align,
            least,
            most,
            tallest,
            columns,
            scale,
            free: false,
            began: false,
            goes_on: false,
        });
    }

    /// The last element is the next part of the table the one before it is of.
    pub(crate) fn mark_next_part(&mut self) {
        if let [.., before, this] = &mut self.elements[..] {
            (before.goes_on, this.began) = (true, true);
        }
    }

    fn heading(&mut self, b: &Block, level: usize, following: bool) {
        if following && self.lines_left() < 2 && !self.page_is_fresh() {
            self.new_page(); // never leave a heading alone at the bottom
        }
        let spans: Vec<Span> =
            if level == 1 { b.spans.clone() } else { b.spans.iter().map(|s| Span { underline: true, ..s.clone() }).collect() };
        let scale = match level {
            1 => 1.2,
            2 => 1.1,
            _ => 1.0,
        };
        self.part = Part::Heading;
        self.paragraph(&spans, b.align, 0.0, 0.0, scale, None);
        self.part = Part::Text;
    }

    fn list_item(&mut self, b: &Block, level: usize, marker: &str, task: Option<Task>) {
        let unit = if self.sheet.cell != 0.0 { self.sheet.cell } else { 5.0 };
        let sign = match task {
            Some(Task::Done) => "☑",
            Some(Task::Open) => "☐",
            None if !marker.is_empty() => marker,
            None if level.is_multiple_of(2) => "•",
            None => "-",
        };
        let letters = self.letters(sign, Style::default(), 1.0);
        let need = self.width(&letters) + self.xh() * 0.9;
        let offset = unit * (2 * level) as f64;
        let hang = max(if marker.is_empty() { unit } else { 2.0 * unit }, ceil(need / unit) * unit);
        self.paragraph(&b.spans, Align::Left, 0.0, offset + hang, 1.0, Some((letters, offset)));
    }

    fn quote(&mut self, b: &Block, level: usize) {
        let unit = if self.sheet.cell != 0.0 { self.sheet.cell } else { 5.0 };
        let bar = self.left() + unit * (level as f64 - 0.5);
        let (page, top) = (self.pages.len() - 1, self.y + self.sheet.line_step - 1.5 * self.xh());
        self.paragraph(&b.spans, Align::Left, 0.0, unit * (level as f64 + 0.4), 1.0, None);
        if self.pages.len() - 1 != page {
            return;
        }
        if !self.has_free() {
            return self.line(&[Point::new(bar, top), Point::new(bar, self.y + 0.4 * self.xh())]);
        }
        // beside a picture and below it the bar stands by its lines
        let mut bars: Vec<(f64, f64, f64)> = Vec::new();
        for (from, y) in std::mem::take(&mut self.lines) {
            let x = from + bar - self.left();
            match bars.last_mut() {
                Some((at, _, last)) if *at == x && self.below_free(x, 0.0, *last, y - *last) == *last => *last = y,
                _ => bars.push((x, y, y)),
            }
        }
        for (x, first, last) in bars {
            self.line(&[Point::new(x, first - 1.5 * self.xh()), Point::new(x, last + 0.4 * self.xh())]);
        }
    }

    /// Keep the author's spacing: every character gets the same room.
    fn code(&mut self, b: &Block) {
        let pitch = self.xh() * 1.25;
        let room = whole((self.right() - self.left()) / pitch).max(1) as usize;
        let text: Vec<char> = expand_tabs(&b.text()).chars().collect();
        let mut start = 0;
        while start < text.len().max(1) {
            self.advance(&[]);
            let (mut x, mut end) = (self.left(), (start + room).min(text.len()));
            if self.has_free() {
                // a line of code is not broken to stand beside a picture
                let (from, to) = self.make_way(self.line_reach(&[], 1.0), (end - start) as f64 * pitch);
                (x, end) = (from, text.len().min(start + whole((to - from) / pitch + 1e-6).max(1) as usize));
            }
            let begun = start;
            start = end.max(start + 1);
            for &ch in &text[begun..end] {
                let letters = if ch == ' ' { Vec::new() } else { self.letters(&ch.to_string(), Style::default(), 1.0) };
                for mut letter in letters {
                    if let Some(width) = letter.shape_width() {
                        let k = if width != 0.0 { min(1.0, 1.1 / width) } else { 1.0 };
                        letter.scale *= k;
                        let y = self.y;
                        self.draw(&letter, x, y, 0.0);
                    }
                }
                x += pitch;
            }
        }
    }

    // -- paragraphs ------------------------------------------------------------ //
    pub(crate) fn paragraph(
        &mut self,
        spans: &[Span],
        align: Align,
        indent: f64,
        left: f64,
        scale: f64,
        marker: Option<(Word, f64)>,
    ) {
        let mut words = VecDeque::from(self.words_of(spans, scale));
        let mut first = true;
        self.lines.clear();
        while !self.too_long && (!words.is_empty() || (first && marker.is_some())) {
            let begin = |me: &Self, first: bool| me.left() + left + if first { indent } else { 0.0 };
            let mut x0 = begin(self, first);
            let mut fitting = self.fill(&words, self.right() - x0);
            let page = self.pages.len();
            self.advance(fitting.line(&words));
            if self.pages.len() != page {
                // other margins there
                x0 = begin(self, first);
                fitting = self.fill(&words, self.right() - x0);
            }
            let (mut from, mut to) = (self.left(), self.right());
            if self.has_free() {
                let before = left + if first { indent } else { 0.0 };
                let reach = self.line_reach(fitting.line(&words), scale);
                (from, to) = self.make_way(reach, before + self.least_beside(words.front()));
                x0 = from + before;
                fitting = self.fill(&words, to - x0);
            }
            let line = fitting.take(&mut words);
            let drop = self.first_line_drop(&line);
            self.y += drop;
            if first && let Some((sign, offset)) = &marker {
                self.write_line(std::slice::from_ref(sign), from + offset);
            }
            let width = self.line_width(&line);
            let slack = to - x0 - width;
            match align {
                Align::Center => {
                    x0 = from + left + max(0.0, (to - from - left - width) / 2.0);
                }
                Align::Right => x0 += max(0.0, slack),
                Align::Left => {}
            }
            self.write_line(&line, x0);
            self.lines.push((from, self.y));
            if drop < 0.3 * self.sheet.line_step {
                self.y -= drop; // the next line is back on the grid
            }
            first = false;
        }
    }

    pub(crate) fn words_of(&mut self, spans: &[Span], scale: f64) -> Vec<Word> {
        let mut words: Vec<Word> = Vec::new();
        let mut current: Word = Vec::new();
        for span in spans {
            let style = Style::of(span);
            if let Some(math) = &span.math {
                current.extend(self.formula(math, style, scale));
                continue;
            }
            for ch in span.text.chars() {
                if [' ', '\n', '\u{2009}', '\u{3000}'].contains(&ch) {
                    if !current.is_empty() {
                        words.push(std::mem::take(&mut current));
                    }
                } else if ch == '\u{a0}' || ch == '\u{202f}' {
                    // never breaks a line; the narrow one parts digits
                    current.push(Letter::space(if ch == '\u{a0}' { ' ' } else { ch }, style, scale));
                } else {
                    self.spell(&mut current, ch, style, scale);
                }
            }
        }
        if !current.is_empty() {
            words.push(current);
        }
        bind_dashes(words)
    }

    fn formula(&mut self, math: &Formula, style: Style, scale: f64) -> Word {
        let (left, right) = self.sheet.margins(0);
        let room = (self.sheet.width - (left + right)) / (self.xh() * scale);
        let mut writer =
            FormulaWriter { face: &mut self.face, random: &mut self.random, alive: &mut self.alive, style: self.formulas };
        let pieces = writer.pieces(&math.tree, math.place == Place::Display, room);
        let count = pieces.len();
        pieces
            .into_iter()
            .enumerate()
            .map(|(n, piece)| Letter {
                ch: if n + 1 < count { PIECE } else { LAST_PIECE },
                style,
                look: Look::Piece(Rc::new(piece)),
                scale,
                raise_by: 0.0,
            })
            .collect()
    }

    fn letters(&mut self, text: &str, style: Style, scale: f64) -> Word {
        let mut out = Vec::new();
        for ch in text.chars() {
            self.spell(&mut out, ch, style, scale);
        }
        out
    }

    /// Adds what a character is written with, if there is anything.
    fn spell(&mut self, out: &mut Word, ch: char, style: Style, scale: f64) {
        match written_out(ch) {
            Some(text) => text.chars().for_each(|ch| self.letter(out, ch, style, scale)),
            None => self.letter(out, ch, style, scale),
        }
    }

    fn letter(&mut self, out: &mut Word, ch: char, style: Style, scale: f64) {
        let (ch, shift) = if let Some(up) = superscript(ch) {
            (up, Shift::Up)
        } else if let Some(down) = subscript(ch) {
            (down, Shift::Down)
        } else {
            (ch, style.shift)
        };
        if ch == ' ' {
            out.push(Letter::space(' ', style, scale));
        } else if let Some(shape) = self.face.glyph(ch) {
            // chosen before the word is measured: the ways differ in width
            let shape = Rc::clone(shape.way(self.alive.way(ch, shape.ways())));
            let (k, raise_by) = match shift {
                Shift::None => (1.0, 0.0),
                Shift::Up => (SCRIPT_SCALE, 0.75),
                Shift::Down => (SCRIPT_SCALE, -0.35),
            };
            out.push(Letter { ch, style, look: Look::Glyph(shape), scale: scale * k, raise_by });
        }
    }

    // -- measuring ---------------------------------------------------------------- //
    fn letter_width(&self, letter: &Letter) -> f64 {
        match letter.shape_width() {
            None => self.style.word_gap * (if letter.ch == ' ' { 0.8 } else { 0.25 }) * letter.scale * self.xh(),
            Some(width) => width * letter.scale * self.xh(),
        }
    }

    /// Space between two neighbouring letters of a word.
    fn gap(&self, a: &Letter, b: &Letter) -> f64 {
        let (a_piece, b_piece) = (a.piece().is_some(), b.piece().is_some());
        if a_piece && b_piece {
            return 0.0;
        }
        let mut gap = self.style.letter_gap;
        if a_piece || b_piece {
            // a comma after a formula, a bracket before it
            return gap * min(a.scale, b.scale) * self.xh();
        }
        if let (Look::Glyph(sa), Look::Glyph(sb)) = (&a.look, &b.look)
            && a.scale == b.scale
            && a.raise_by == b.raise_by
        {
            // a figure has no ink to face over a point: it would come to stand above it
            let near_point = POINTS.contains(&a.ch) || POINTS.contains(&b.ch);
            gap -= kern(sa, sb) * if near_point { 0.35 } else { 1.0 };
        }
        gap * a.scale * self.xh()
    }

    pub(crate) fn width(&self, word: &[Letter]) -> f64 {
        sum(word.iter().map(|c| self.letter_width(c))) + sum(word.windows(2).map(|pair| self.gap(&pair[0], &pair[1])))
    }

    fn word_gap(&self, word: &[Letter]) -> f64 {
        self.style.word_gap * self.xh() * word.first().map_or(1.0, |c| c.scale)
    }

    pub(crate) fn line_width(&self, line: &[Word]) -> f64 {
        sum(line.iter().map(|w| self.width(w))) + sum(line.iter().skip(1).map(|w| self.word_gap(w)))
    }

    // -- breaking ------------------------------------------------------------------ //
    /// Finds how many words fit.
    fn fill(&mut self, words: &VecDeque<Word>, room: f64) -> Fitting {
        let mut used = 0.0;
        for (i, word) in words.iter().enumerate() {
            let gap = if i == 0 { 0.0 } else { self.word_gap(word) };
            let width = self.width(word);
            if used + gap + width <= room + 1e-6 {
                used += gap + width;
                continue;
            }
            let cut = self.split(word, width, room - used - gap, i == 0);
            return Fitting { whole: i, cut };
        }
        Fitting { whole: words.len(), cut: None }
    }

    /// Longest part of the word that fits, and the rest of it; force: split anywhere if needed.
    fn split(&mut self, word: &[Letter], width: f64, room: f64, force: bool) -> Option<(Word, Word)> {
        let text: String = word.iter().map(|c| c.ch).collect();
        // a formula is broken when it would not fit into half a line
        let long = force || width > 0.5 * (self.right() - self.left());
        let mut points: Vec<(usize, bool)> = word
            .iter()
            .enumerate()
            .take(word.len().saturating_sub(1))
            .filter(|(_, c)| BREAK_AFTER.contains(&c.ch) || c.is_space() || (c.ch == PIECE && long))
            .map(|(i, _)| (i + 1, false))
            .collect();
        if self.style.hyphenate {
            points.extend(break_points(&text).into_iter().map(|i| (i, true)));
        }
        points.sort_by(|a, b| b.cmp(a));
        for (i, hyphen) in points {
            if i == 0 || i > word.len() {
                continue;
            }
            let head = if hyphen { self.with_hyphen(&word[..i]) } else { word[..i].to_vec() };
            if !head.is_empty() && self.width(&head) <= room + 1e-6 {
                return Some((head, word[i..].to_vec()));
            }
        }
        if force {
            let first = &word[0];
            if let Some(piece) = first.piece() {
                let alone = self.width(&word[..1]);
                if alone > room && room > 0.0 {
                    // a formula in a list or a narrow column
                    let piece = piece.scaled(room / alone);
                    let letter = Letter { look: Look::Piece(Rc::new(piece)), ..first.clone() };
                    return Some((vec![letter], word[1..].to_vec()));
                }
            }
            for i in (1..word.len()).rev() {
                if self.width(&word[..i]) <= room {
                    return Some((word[..i].to_vec(), word[i..].to_vec()));
                }
            }
            return Some((word[..1].to_vec(), word[1..].to_vec())); // a letter wider than the sheet: overflow once
        }
        None
    }

    fn with_hyphen(&mut self, head: &[Letter]) -> Word {
        let Some(last) = head.last() else { return Vec::new() };
        let style = Style { shift: Shift::None, ..last.style };
        let scale = last.scale;
        let mut out = head.to_vec();
        out.extend(self.letters("-", style, scale));
        out
    }

    // -- drawing --------------------------------------------------------------------- //
    pub(crate) fn write_line(&mut self, words: &[Word], mut x: f64) {
        let j = self.style.jitter;
        let drift = self.random.uniform(-0.0025, 0.0025) * j;
        let x_start = x;
        let mut runs: Vec<(Decoration, f64, f64)> = Vec::new();
        let wider = self.alive.line(words.len());
        for (n, word) in words.iter().enumerate() {
            self.alive.word();
            if n > 0 {
                let gap = self.word_gap(word) * (1.0 + self.random.uniform(-0.12, 0.0) * j + wider[n - 1]);
                extend_run(&mut runs, &words[n - 1], word, x, x + gap);
                x += gap;
            }
            let mut last: Option<Joining> = None;
            let begins = x;
            for (k, letter) in word.iter().enumerate() {
                let width = self.letter_width(letter);
                let y = self.y + (x - x_start) * drift;
                if letter.is_space() {
                    last = None;
                } else {
                    self.draw(letter, x, y, x - begins);
                    last = self.join(last, letter, y);
                }
                for decoration in DECORATIONS {
                    if letter.style.has(decoration) {
                        add_run(&mut runs, decoration, x, x + width, 0.6 * self.xh() * letter.scale);
                    }
                }
                x += width + if k + 1 < word.len() { self.gap(letter, &word[k + 1]) } else { 0.0 };
            }
            let text: String = word.iter().filter(|c| c.piece().is_none()).map(|c| c.ch).collect();
            if text.chars().any(|c| !is_space(c)) {
                self.words.push(WrittenWord {
                    sheet: self.pages.len() - 1,
                    block: self.number,
                    x: begins,
                    y: self.y,
                    width: x - begins,
                    text,
                });
            }
        }
        for (decoration, a, b) in runs {
            self.decorate(decoration, a, b);
        }
    }

    fn decorate(&mut self, decoration: Decoration, a: f64, b: f64) {
        if decoration == Decoration::Strike {
            let y = self.y - 0.45 * self.xh();
            return self.line_by_hand(a, b, y);
        }
        let y = self.y + 0.38 * self.xh();
        if decoration == Decoration::Underline {
            return self.line_by_hand(a, b, y);
        }
        let period = 1.1 * self.xh();
        let n = whole((b - a) / period * 8.0).max(4);
        let amp = 0.14 * self.xh();
        let points: Vec<Point> = (0..=n)
            .map(|i| {
                let i = i as f64;
                let n = n as f64;
                Point::new(a + (b - a) * i / n, y + amp * (2.0 * PI * (b - a) * i / n / period).sin())
            })
            .collect();
        self.line(&points);
    }

    /// Goes on from the letter before to the one that was just drawn.
    fn join(&mut self, last: Option<Joining>, letter: &Letter, line: f64) -> Option<Joining> {
        if !self.style.joined || letter.piece().is_some() || !is_alpha(letter.ch) {
            return None;
        }
        let xh = self.xh();
        let page = self.pages.last_mut()?;
        let mark = page.marks.len().checked_sub(1)?;
        if let Some(before) = last
            && before.scale == letter.scale
            && before.raise_by == letter.raise_by
            && let Some(joined) = join(&page.marks[before.mark], &page.marks[mark], xh * letter.scale, line)
        {
            page.marks[before.mark][joined.index] = joined.stroke;
        }
        Some(Joining { scale: letter.scale, raise_by: letter.raise_by, mark })
    }

    /// `along`: how far the letter is from the beginning of its word.
    fn draw(&mut self, letter: &Letter, x: f64, y: f64, along: f64) {
        let shape = match &letter.look {
            Look::Space => return,
            Look::Piece(piece) => {
                let k = letter.scale * self.xh();
                let marks: Vec<Mark> = piece
                    .marks
                    .iter()
                    .map(|mark| {
                        mark.iter()
                            .map(|s| s.iter().map(|p| self.on_sheet(Point::new(x + p.x * k, y + p.y * k))).collect())
                            .collect()
                    })
                    .collect();
                marks.into_iter().for_each(|mark| self.put(mark, Part::Formula));
                return;
            }
            Look::Glyph(shape) => shape,
        };
        let j = self.style.jitter;
        let size = letter.scale * self.xh() * (1.0 + self.random.uniform(-0.035, 0.035) * j);
        let angle = (self.random.uniform(-1.6, 1.6) * j).to_radians();
        let (cos_a, sin_a) = cos_sin(angle);
        let dy = self.random.uniform(-0.04, 0.04) * j * self.xh() - letter.raise_by * self.xh();
        let small = shape.width < 0.35 || !is_alnum(letter.ch);
        let bent = Bend::new(&mut self.random, shape.width, self.style.bending() * if small { 0.3 } else { 1.0 });
        let stand = self.alive.letter(along / self.xh());
        let moves = self.alive.within(shape.build(), if small { 0.5 } else { 1.0 });
        let (size, tan) = (size * stand.size, self.tan + stand.lean);
        let (x, dy) = (x + stand.dx * self.xh(), dy + stand.dy * letter.scale * self.xh());
        let mut waves = shape.waves().iter();
        let mark: Mark = shape
            .strokes
            .iter()
            .enumerate()
            .map(|(n, stroke)| {
                stroke
                    .iter()
                    .zip(&mut waves)
                    .enumerate()
                    .map(|(k, (&p, &wave))| {
                        let p = moves.at(shape.build(), n, k, bent.at_wave(p, wave));
                        let (sx, sy) = ((p.x - p.y * tan) * size, p.y * size);
                        self.on_sheet(Point::new(x + sx * cos_a - sy * sin_a, y + dy + sx * sin_a + sy * cos_a))
                    })
                    .collect()
            })
            .collect();
        self.put(mark, self.part);
    }

    /// Adds a mark to the sheet that is written.
    fn put(&mut self, mark: Mark, part: Part) {
        if let Some(page) = self.pages.last_mut() {
            page.marks.push(mark);
            page.parts.push(part);
        }
    }

    /// Jitter and slant may push a margin letter over the very edge.
    fn on_sheet(&self, p: Point) -> Point {
        let s = &self.sheet;
        Point::new(min(max(p.x, s.min_left), s.width - s.min_right), min(max(p.y, s.min_top), s.height - s.min_bottom))
    }

    /// A level line as a hand draws it.
    fn line_by_hand(&mut self, a: f64, b: f64, y: f64) {
        let points = self.alive.drawn(a, b, y, self.xh());
        self.line(&points);
    }

    fn line(&mut self, points: &[Point]) {
        self.line_of(points, self.part);
    }

    pub(crate) fn line_of(&mut self, points: &[Point], part: Part) {
        let stroke: Stroke = points.iter().map(|&p| self.on_sheet(p)).collect();
        self.put(vec![stroke], part);
    }

    pub(crate) fn wrap(&mut self, words: Vec<Word>, room: f64) -> Vec<Vec<Word>> {
        let mut words = VecDeque::from(words);
        let mut out = Vec::new();
        while !words.is_empty() {
            let fitting = self.fill(&words, max(room, self.xh()));
            out.push(fitting.take(&mut words));
        }
        if out.is_empty() {
            out.push(Vec::new());
        }
        out
    }
}

/// The letter a joining line may come from.
#[derive(Debug, Clone, Copy)]
struct Joining {
    scale: f64,
    raise_by: f64,
    /// On the page that is written.
    mark: usize,
}

/// A picture that is not drawn; why is told or counted already.
#[derive(Debug)]
struct Untold;

/// A frame on a sheet.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Frame {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) width: f64,
    pub(crate) height: f64,
}

/// Room before something of this alignment.
pub(crate) fn aligned(align: Align, slack: f64) -> f64 {
    match align {
        Align::Center => slack / 2.0,
        Align::Right => slack,
        Align::Left => 0.0,
    }
}

/// Not the name of a file: nothing is looked up by it.
#[must_use]
pub fn is_fenced(name: &str) -> bool {
    name.ends_with(".qr") || name.ends_with(".graph")
}

/// A dash never starts a line: glue it to the word before it.
fn bind_dashes(words: Vec<Word>) -> Vec<Word> {
    let mut out: Vec<Word> = Vec::new();
    for w in words {
        if let (Some(before), [dash]) = (out.last_mut(), &w[..])
            && DASHES.contains(&dash.ch)
        {
            before.push(Letter::space(' ', dash.style, dash.scale));
            before.push(dash.clone());
        } else {
            out.push(w);
        }
    }
    out
}

fn add_run(runs: &mut Vec<(Decoration, f64, f64)>, decoration: Decoration, a: f64, b: f64, tolerance: f64) {
    if let Some(run) = runs.iter_mut().rev().find(|run| run.0 == decoration)
        && a - run.2 <= tolerance + 1e-6
    {
        run.2 = b;
        return;
    }
    runs.push((decoration, a, b));
}

/// Carries a decoration across the space between two decorated words.
fn extend_run(runs: &mut Vec<(Decoration, f64, f64)>, before: &[Letter], word: &[Letter], a: f64, b: f64) {
    let (Some(last), Some(first)) = (before.last(), word.first()) else { return };
    for decoration in DECORATIONS {
        if last.style.has(decoration) && first.style.has(decoration) {
            add_run(runs, decoration, a, b, 1e-3);
        }
    }
}
