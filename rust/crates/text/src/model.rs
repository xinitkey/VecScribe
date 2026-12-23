//! What a note is made of, independent of where it came from.

use crate::formula::Formula;
use crate::picture::FreePlace;

/// Where something stands on its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Align {
    /// At the left.
    #[default]
    Left,
    /// In the middle.
    Center,
    /// At the right.
    Right,
}

impl Align {
    /// The word a text says it with.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }

    pub(crate) fn named(word: &str) -> Option<Self> {
        [Self::Left, Self::Center, Self::Right].into_iter().find(|align| align.as_str() == word)
    }
}

/// How high a run of text stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Shift {
    /// On the line.
    #[default]
    None,
    /// Above it: a superscript.
    Up,
    /// Below it: a subscript.
    Down,
}

/// A run of text with one style.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Span {
    /// What is written.
    pub text: String,
    /// Bold in the source.
    pub underline: bool,
    /// Italic in the source.
    pub wavy: bool,
    /// Struck out.
    pub strike: bool,
    /// Superscript or subscript.
    pub shift: Shift,
    /// Drawn instead of the text, which says the same in one line.
    pub math: Option<Formula>,
}

impl Span {
    /// A run of text without any style.
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), ..Self::default() }
    }

    pub(crate) fn is_plain(&self) -> bool {
        !self.underline && !self.wavy && !self.strike && self.shift == Shift::None && self.math.is_none()
    }
}

/// The text of several runs.
pub(crate) fn text_of(spans: &[Span]) -> String {
    spans.iter().map(|span| span.text.as_str()).collect()
}

/// A cell of a table; a line feed in its text begins a new line.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// What is written in it.
    pub spans: Vec<Span>,
    /// Where it stands in its column.
    pub align: Align,
    /// Columns it takes.
    pub across: usize,
    /// Rows it takes.
    pub down: usize,
}

impl Cell {
    /// The text without its styles.
    pub fn text(&self) -> String {
        text_of(&self.spans)
    }
}

impl Default for Cell {
    fn default() -> Self {
        Self { spans: Vec::new(), align: Align::Left, across: 1, down: 1 }
    }
}

/// A grid of cells.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Table {
    /// All rows are equally long; `None` where another cell reaches over.
    pub rows: Vec<Vec<Option<Cell>>>,
    /// How many rows are repeated on the next sheet.
    pub header: usize,
    /// Of the columns, in mm; `None` is as wide as what stands in it.
    pub widths: Vec<Option<f64>>,
    /// Of its own on a sheet; `None` is where the text puts it.
    pub place: Option<FreePlace>,
}

/// A photo or a drawing standing in the text.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Picture {
    /// Of its file; the ending tells what it is.
    pub name: String,
    /// The file, or what is written in a fenced block.  Empty for a file that is looked up by its name.
    pub data: Vec<u8>,
    /// In mm; `None` is as in the source, or what there is room for.
    pub width: Option<f64>,
    /// How it is drawn: `("mode", "waves")` and so on.
    pub options: Vec<(String, String)>,
}

/// What stands where a picture is.
#[derive(Debug, Clone, PartialEq)]
pub enum Figure {
    /// A picture that can be drawn.
    Picture(Picture),
    /// A picture of a kind nobody here reads.
    LostPicture,
    /// A formula of an old editor.
    LostEquation,
}

/// Whether the box of a task has a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Task {
    /// The box is empty.
    Open,
    /// The box has a tick.
    Done,
}

/// What a block is, with what only such blocks have.
#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    /// A paragraph, or a formula on a line of its own.
    Paragraph {
        /// The first line begins further to the right.
        indent: bool,
        /// Size of a formula on a line of its own; 1 is usual.
        scale: f64,
    },
    /// A heading.
    Heading {
        /// 1 to 6.
        level: usize,
    },
    /// A line of a list.
    ListItem {
        /// 0 for a list that is in no other.
        level: usize,
        /// `1.` or `1)`; empty in a list that is not numbered.
        marker: String,
        /// The box of a task, if it has one.
        task: Option<Task>,
    },
    /// A quotation.
    Quote {
        /// 1 for a quotation that is in no other.
        level: usize,
    },
    /// A line of code.
    Code,
    /// A line across the sheet.
    Rule,
    /// A table.
    Table(Table),
    /// A picture; the spans are its caption.
    Picture(Figure),
    /// An empty line.
    Blank,
    /// The next block begins a new sheet.
    PageBreak,
}

/// A part of a note.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// What it is.
    pub kind: Kind,
    /// What is written.
    pub spans: Vec<Span>,
    /// Where it stands on its line.
    pub align: Align,
}

impl Block {
    /// A block at the left.
    pub fn new(kind: Kind, spans: Vec<Span>) -> Self {
        Self { kind, spans, align: Align::Left }
    }

    /// A paragraph of one run of text, without indent.
    pub fn paragraph(text: impl Into<String>) -> Self {
        Self::new(Kind::Paragraph { indent: false, scale: 1.0 }, vec![Span::new(text)])
    }

    /// The text without its styles.
    pub fn text(&self) -> String {
        text_of(&self.spans)
    }
}
