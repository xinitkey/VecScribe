//! The text layout engine of ezdxf (`tools/text_layout.py`): words as boxes in lines, paragraphs and columns, and
//! what it draws of them.

use vecscribe_geometry::python;

use crate::math::{DEG2RAD, Matrix44, Vec3, isclose};

/// `LayoutError`: ezdxf leaves such a text out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutError;

/// What the layout draws, in its order.
#[derive(Debug, Clone, PartialEq)]
pub enum Draw {
    Text { text: String, transform: Matrix44, cap_height: f64 },
    Line(Vec3, Vec3),
    Fill(Vec<Vec3>),
}

/// `ParagraphAlignment`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Right,
    Center,
    Justified,
}

/// `TabStopType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    Left,
    Right,
    Center,
}

/// `TabStop`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabStop {
    pub pos: f64,
    pub kind: TabKind,
}

/// `Stacking` of a fraction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stacking {
    Over,
    Line,
    Slanted,
}

/// `CellAlignment`, as the codes give it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellAlign {
    Bottom,
    Center,
    Top,
}

/// `Stroke.UNDERLINE`.
pub const UNDERLINE: u8 = 1;
/// `Stroke.STRIKE_THROUGH`.
pub const STRIKE_THROUGH: u8 = 2;
/// `Stroke.OVERLINE`.
pub const OVERLINE: u8 = 4;
/// `Stroke.CONTINUE`: to the following word.
pub const CONTINUE: u8 = 8;

/// `Glue`: the room between words.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glue {
    width: f64,
    min_width: f64,
    max_width: Option<f64>,
}

impl Glue {
    /// Glue of a width, which may grow.
    #[must_use]
    pub const fn new(width: f64) -> Self {
        Self { width, min_width: width, max_width: None }
    }

    /// `super_glue`: no room at all, and no line break.
    #[must_use]
    pub const fn none() -> Self {
        Self { width: 0.0, min_width: 0.0, max_width: Some(0.0) }
    }

    fn resize(&mut self, width: f64) {
        let width = self.max_width.map_or(width, |m| python::min(m, width));
        self.width = python::max(width, self.min_width);
    }

    fn can_grow(&self) -> bool {
        self.max_width.is_none_or(|m| self.width < m)
    }
}

/// `Text` with its `TextRenderer`: a word as high as its capitals.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub width: f64,
    pub height: f64,
    pub align: CellAlign,
    pub stroke: u8,
    pub width_factor: f64,
    /// In degrees.
    pub oblique: f64,
}

impl Word {
    /// `TextRenderer.render` at its upper left corner.
    fn render(&self, left: f64, top: f64, m: &Matrix44, out: &mut Vec<Draw>) {
        let bottom = top - self.height;
        let sx = if isclose(self.width_factor, 1.0, 1e-6, 0.0) { 1.0 } else { self.width_factor };
        let tx = if self.oblique.abs() > 1e-3 { (self.oblique * DEG2RAD).tan() } else { 0.0 };
        let t = Matrix44 { m: [sx, 0.0, 0.0, 0.0, tx, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, left, bottom, 0.0, 1.0] };
        out.push(Draw::Text { text: self.text.clone(), transform: t.then(m), cap_height: self.height });
    }

    /// `render_stroke`: the lines under, through and over the word.
    fn render_stroke(&self, left: f64, top: f64, extend: f64, m: &Matrix44, out: &mut Vec<Draw>) {
        let bottom = top - self.height;
        let right = left + self.width + extend;
        let spacing = self.height / 5.0;
        for (bit, y) in [(UNDERLINE, bottom - spacing), (STRIKE_THROUGH, (top + bottom) / 2.0), (OVERLINE, top + spacing)] {
            if self.stroke & bit != 0 {
                out.push(line((left, y), (right, y), m));
            }
        }
    }
}

fn line(a: (f64, f64), b: (f64, f64), m: &Matrix44) -> Draw {
    Draw::Line(m.transform(Vec3::new(a.0, a.1, 0.0)), m.transform(Vec3::new(b.0, b.1, 0.0)))
}

/// `Fraction`: one word over another.
#[derive(Debug, Clone, PartialEq)]
pub struct Fraction {
    top: Word,
    bottom: Word,
    stacking: Stacking,
    width: f64,
    height: f64,
}

impl Fraction {
    #[must_use]
    pub fn new(top: Word, bottom: Word, stacking: Stacking) -> Self {
        let (width, height) = if stacking == Stacking::Slanted {
            (top.width + bottom.width, top.height + bottom.height)
        } else {
            (python::max(top.width, bottom.width), 1.2 * (top.height + bottom.height))
        };
        Self { top, bottom, stacking, width, height }
    }

    fn render(&self, x: f64, y: f64, m: &Matrix44, out: &mut Vec<Draw>) {
        let (top, bottom) = (&self.top, &self.bottom);
        let (w, h) = (self.width, self.height);
        let low = y - (h - bottom.height);
        if self.stacking == Stacking::Slanted {
            top.render(x, y, m, out);
            bottom.render(x + (w - bottom.width), low, m, out);
        } else {
            let center = x + w / 2.0;
            top.render(center - top.width / 2.0, y, m, out);
            bottom.render(center - bottom.width / 2.0, low, m, out);
        }
        match self.stacking {
            Stacking::Over => {}
            Stacking::Line => {
                let middle = y - h / 2.0;
                out.push(line((x, middle), (x + w, middle), m));
            }
            Stacking::Slanted => {
                let delta = python::min(w, h) / 2.0;
                let (cx, cy) = (x + top.width, y - top.height);
                out.push(line((cx - delta, cy - delta), (cx + delta, cy + delta), m));
            }
        }
    }
}

/// `Cell`: what a line is made of.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Space(Glue),
    /// `NonBreakingSpace`.
    NoBreak(Glue),
    /// `Tabulator`.
    Tab(Glue),
    Word(Box<Word>),
    Fraction(Box<Fraction>),
    /// `RigidConnection`: words no line breaks between.
    Rigid(Vec<Self>),
}

impl Cell {
    /// A word or a fraction, as `isinstance(cell, (Text, Fraction))`.
    #[must_use]
    pub const fn is_content(&self) -> bool {
        matches!(self, Self::Word(_) | Self::Fraction(_))
    }

    const fn glue(&self) -> Option<&Glue> {
        match self {
            Self::Space(g) | Self::NoBreak(g) | Self::Tab(g) => Some(g),
            _ => None,
        }
    }

    const fn glue_mut(&mut self) -> Option<&mut Glue> {
        match self {
            Self::Space(g) | Self::NoBreak(g) | Self::Tab(g) => Some(g),
            _ => None,
        }
    }

    /// `isinstance(cell, (Text, NonBreakingSpace))`.
    const fn holds(&self) -> bool {
        matches!(self, Self::Word(_) | Self::NoBreak(_))
    }

    /// `total_width`.
    fn width(&self) -> f64 {
        match self {
            Self::Space(g) | Self::NoBreak(g) | Self::Tab(g) => g.width,
            Self::Word(w) => w.width,
            Self::Fraction(f) => f.width,
            Self::Rigid(cells) => python::sum(cells.iter().map(Self::width)),
        }
    }

    /// `total_height`.
    fn height(&self) -> f64 {
        match self {
            Self::Space(_) | Self::NoBreak(_) | Self::Tab(_) => 0.0,
            Self::Word(w) => w.height,
            Self::Fraction(f) => f.height,
            Self::Rigid(cells) => python::largest(cells.iter().map(Self::height)).unwrap_or(0.0),
        }
    }

    /// `to_space`.
    fn to_space(&self) -> Self {
        self.glue().map_or_else(|| self.clone(), |g| Self::Space(*g))
    }

    /// `vertical_cell_shift` in a line of a height.
    fn shift(&self, line_height: f64) -> f64 {
        let align = match self {
            Self::Space(_) | Self::NoBreak(_) | Self::Tab(_) => return 0.0,
            Self::Word(w) => w.align,
            Self::Fraction(_) | Self::Rigid(_) => CellAlign::Bottom,
        };
        match align {
            CellAlign::Top => 0.0,
            CellAlign::Bottom => self.height() - line_height,
            CellAlign::Center => (self.height() - line_height) / 2.0,
        }
    }

    /// `growable_cells` of one cell: the glue in it that can grow.
    fn growable(&mut self) -> Vec<&mut Glue> {
        match self {
            Self::Rigid(cells) => cells.iter_mut().filter_map(Self::glue_mut).filter(|g| g.can_grow()).collect(),
            cell => cell.glue_mut().filter(|g| g.can_grow()).into_iter().collect(),
        }
    }
}

/// `render_cells`, then `render_text_strokes`, of cells at their places.
fn render_cells(cells: &[(&Cell, f64, f64)], m: &Matrix44, out: &mut Vec<Draw>) {
    for (cell, x, y) in cells {
        match cell {
            Cell::Space(_) | Cell::NoBreak(_) | Cell::Tab(_) => {}
            Cell::Word(w) => w.render(*x, *y, m, out),
            Cell::Fraction(f) => f.render(*x, *y, m, out),
            Cell::Rigid(inner) => {
                let mut x = *x;
                let mut placed = Vec::with_capacity(inner.len());
                for cell in inner {
                    placed.push((cell, x, *y));
                    x += cell.width();
                }
                render_cells(&placed, m, out);
            }
        }
    }
    for (i, (cell, x, y)) in cells.iter().enumerate() {
        if let Cell::Word(w) = cell
            && w.stroke != 0
        {
            let mut extend = 0.0;
            if w.stroke & CONTINUE != 0 {
                for glue in cells[i + 1..].iter().map_while(|(c, _, _)| c.glue()) {
                    extend += glue.width;
                }
            }
            w.render_stroke(*x, *y, extend, m, out);
        }
    }
}

/// `normalize_cells`: useless spaces without line break are plain spaces, and the glue at the end is gone.
fn normalize_cells(cells: &[Cell]) -> Result<Vec<Cell>, LayoutError> {
    let mut content: Vec<Cell> = Vec::with_capacity(cells.len());
    for (i, cell) in cells.iter().enumerate() {
        let prev = content.last();
        if cell.is_content() && prev.is_some_and(Cell::is_content) {
            return Err(LayoutError);
        }
        if matches!(cell, Cell::NoBreak(_)) && !(prev.is_some_and(Cell::holds) && cells.get(i + 1).is_some_and(Cell::holds)) {
            for pending in content.iter_mut().rev() {
                if !matches!(pending, Cell::NoBreak(_)) {
                    break;
                }
                *pending = pending.to_space();
            }
            content.push(cell.to_space());
        } else {
            content.push(cell.clone());
        }
    }
    while content.last().is_some_and(|c| c.glue().is_some()) {
        content.pop();
    }
    Ok(content)
}

/// `group_non_breakable_cells`.
fn group_cells(cells: Vec<Cell>) -> Vec<Cell> {
    let mut groups = Vec::with_capacity(cells.len());
    let mut held: Vec<Cell> = Vec::new();
    let close = |held: &mut Vec<Cell>, groups: &mut Vec<Cell>| {
        if held.len() > 1 {
            groups.push(Cell::Rigid(std::mem::take(held)));
        } else {
            groups.append(held);
        }
    };
    for cell in cells {
        if cell.holds() {
            held.push(cell);
        } else {
            close(&mut held, &mut groups);
            groups.push(cell);
        }
    }
    close(&mut held, &mut groups);
    groups
}

/// `AppendType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Append {
    Fail,
    Success,
    Forced,
}

#[derive(Debug, Clone, PartialEq)]
struct LineCell {
    cell: Cell,
    offset: f64,
    /// Placed at a tab stop.
    locked: bool,
}

/// `AbstractLine` and its kinds.
#[derive(Debug, Clone, PartialEq)]
struct Line {
    align: Align,
    width: f64,
    tab_stops: Vec<TabStop>,
    cells: Vec<LineCell>,
    /// `_current_offset`: where the next cell begins.
    end: f64,
}

impl Line {
    const fn has_tab_support(&self) -> bool {
        matches!(self.align, Align::Left | Align::Justified)
    }

    fn push(&mut self, cell: Cell, offset: f64, locked: bool) {
        self.cells.push(LineCell { cell, offset, locked });
    }

    fn append(&mut self, cell: &Cell) -> Append {
        let width = cell.width();
        let (fits, cell) = if self.has_tab_support() {
            (self.end + width <= self.width, cell.clone())
        } else {
            (self.end + width < self.width, if matches!(cell, Cell::Tab(_)) { cell.to_space() } else { cell.clone() })
        };
        if fits {
            self.push(cell, self.end, false);
            self.end += width;
            return Append::Success;
        }
        if self.cells.is_empty() {
            // too wide for any line
            self.push(cell, 0.0, false);
            return Append::Forced;
        }
        Append::Fail
    }

    fn append_with_tab(&mut self, cell: &Cell, tab: &Cell) -> Append {
        let width = cell.width();
        let pos = self.end;
        if pos + width > self.width {
            return Append::Fail;
        }
        let stop = self.tab_stops.iter().find(|t| {
            t.pos
                > match t.kind {
                    TabKind::Left => pos,
                    TabKind::Center => pos + width / 2.0,
                    TabKind::Right => pos + width,
                }
        });
        let Some(&TabStop { pos: stop, kind }) = stop else {
            let space = tab.to_space();
            let start = pos + space.width();
            if start + width <= self.width {
                self.push(space, pos, false);
                self.push(cell.clone(), start, false);
                self.end = start + width;
                return Append::Success;
            }
            return Append::Fail;
        };
        match kind {
            TabKind::Left => {
                if stop + width <= self.width {
                    self.push(cell.clone(), stop, true);
                    self.end = stop + width;
                    return Append::Success;
                }
                Append::Fail
            }
            TabKind::Center => {
                let half = width / 2.0;
                if self.end + half > stop {
                    self.append(cell)
                } else if stop + half <= self.width {
                    self.push(cell.clone(), stop - half, true);
                    self.end = stop + half;
                    Append::Success
                } else {
                    Append::Fail
                }
            }
            TabKind::Right => {
                let end = self.end + width;
                if end > self.width {
                    Append::Fail
                } else if end > stop {
                    self.append(cell)
                } else {
                    self.push(cell.clone(), stop - width, true);
                    self.end = stop;
                    Append::Success
                }
            }
        }
    }

    fn height(&self) -> f64 {
        python::largest(self.cells.iter().map(|c| c.cell.height())).unwrap_or(0.0)
    }

    /// `JustifiedLine.distribute`: the spaces after the last tab stop fill the line.
    fn distribute(&mut self) {
        let Some(last) = self.cells.len().checked_sub(1) else { return };
        let fixed = (1..=last).rev().find(|&i| self.cells[i].locked).unwrap_or(0);
        let available = self.width - (self.cells[fixed].offset + self.cells[fixed].cell.width());
        let (head, rest) = self.cells.split_at_mut(fixed + 1);
        let mut modified = false;
        // a width beyond the resolution of numbers would never be used up: Python goes on for ever
        for _ in 0..10_000 {
            let growable: usize = rest.iter_mut().map(|c| c.cell.growable().len()).sum();
            if growable == 0 {
                break;
            }
            let space = available - python::sum(rest.iter().map(|c| c.cell.width()));
            if space <= 1e-9 {
                break;
            }
            let delta = space / growable as f64;
            for glue in rest.iter_mut().flat_map(|c| c.cell.growable()) {
                glue.resize(glue.width + delta);
            }
            modified = true;
        }
        if modified && let Some(before) = head.last() {
            let mut offset = before.offset + before.cell.width();
            for c in rest {
                c.offset = offset;
                c.locked = false;
                offset += c.cell.width();
            }
        }
    }

    fn render(&self, x: f64, y: f64, m: &Matrix44, out: &mut Vec<Draw>) {
        let real_width = || python::sum(self.cells.iter().map(|c| c.cell.width()));
        let x = match self.align {
            Align::Left | Align::Justified => x,
            Align::Center => x + (self.width - real_width()) / 2.0,
            Align::Right => x + (self.width - real_width()),
        };
        let height = self.height();
        let placed: Vec<(&Cell, f64, f64)> =
            self.cells.iter().map(|c| (&c.cell, x + c.offset, y + c.cell.shift(height))).collect();
        render_cells(&placed, m, out);
    }
}

/// `leading`: from the base line of a line to the one of the next.
#[must_use]
pub fn leading(cap_height: f64, line_spacing: f64) -> f64 {
    cap_height * 1.667 * line_spacing
}

/// `Paragraph`, and `EmptyParagraph`.
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Empty { height: f64, line_spacing: f64 },
    Paragraph(Paragraph),
}

impl Block {
    /// `total_height`.
    fn height(&self) -> f64 {
        match self {
            Self::Empty { height, .. } => *height,
            Self::Paragraph(p) => p.height,
        }
    }

    /// `distance_to_next_paragraph`.
    fn distance(&self) -> f64 {
        match self {
            Self::Empty { height, line_spacing } => leading(*height, *line_spacing) - height,
            Self::Paragraph(p) => p.last_line_spacing,
        }
    }
}

/// `Paragraph`.
#[derive(Debug, Clone, PartialEq)]
pub struct Paragraph {
    align: Align,
    /// Of the first line, of the others and at the right.
    indent: (f64, f64, f64),
    line_spacing: f64,
    tab_stops: Vec<TabStop>,
    cells: Vec<Cell>,
    width: f64,
    lines: Vec<Line>,
    height: f64,
    last_line_spacing: f64,
}

impl Paragraph {
    #[must_use]
    pub const fn new(
        cells: Vec<Cell>,
        align: Align,
        indent: (f64, f64, f64),
        line_spacing: f64,
        tab_stops: Vec<TabStop>,
    ) -> Self {
        let (width, height, last_line_spacing) = (0.0, 0.0, 0.0);
        Self { align, indent, line_spacing, tab_stops, cells, width, lines: Vec::new(), height, last_line_spacing }
    }

    const fn left(&self, first: bool) -> f64 {
        if first { self.indent.0 } else { self.indent.1 }
    }

    fn new_line(&self, first: bool) -> Line {
        let width = self.width - (self.indent.2 + self.left(first));
        let tab_stops = if matches!(self.align, Align::Left | Align::Justified) {
            // `shift_tab_stops`: from the start of the line
            let offset = -self.left(first);
            self.tab_stops
                .iter()
                .map(|t| TabStop { pos: t.pos + offset, kind: t.kind })
                .filter(|t| 0.0 < t.pos && t.pos <= width)
                .collect()
        } else {
            Vec::new()
        };
        Line { align: self.align, width, tab_stops, cells: Vec::new(), end: 0.0 }
    }

    /// `distribute_content`: the cells in lines, of a height at most; what is left is the paragraph that goes on.
    fn distribute(&mut self, height: Option<f64>) -> Result<Option<Self>, LayoutError> {
        let cells = group_cells(normalize_cells(&std::mem::take(&mut self.cells))?);
        let mut index = 0;
        let mut first = true;
        let mut used = 0.0;
        while index < cells.len() {
            let undo = index;
            let mut line = self.new_line(first);
            while let Some(cell) = cells.get(index) {
                let state = if matches!(cell, Cell::Tab(_)) && line.has_tab_support() {
                    // no tabulator is the last cell
                    let next = cells.get(index + 1).ok_or(LayoutError)?;
                    let state = line.append_with_tab(next, cell);
                    if state == Append::Success || line.cells.is_empty() {
                        index += 1;
                    }
                    state
                } else {
                    line.append(cell)
                };
                match state {
                    Append::Success => index += 1,
                    Append::Fail => break,
                    Append::Forced => {
                        index += 1;
                        break;
                    }
                }
            }
            if line.cells.is_empty() {
                continue;
            }
            // `remove_line_breaking_space`
            if matches!(line.cells.last(), Some(LineCell { cell: Cell::Space(_), .. })) {
                line.cells.pop();
            }
            if matches!(cells.get(index), Some(Cell::Space(_))) {
                index += 1;
            }
            let line_height = line.height();
            if height.is_some_and(|h| used + line_height > h) {
                index = undo;
                break;
            }
            first = false;
            self.lines.push(line);
            used += leading(line_height, self.line_spacing);
        }
        let rest = &cells[index..];
        if self.align == Align::Justified {
            let end = if rest.is_empty() { self.lines.len().saturating_sub(1) } else { self.lines.len() };
            self.lines[..end].iter_mut().for_each(Line::distribute);
        }
        self.height = self.content_height();
        if rest.is_empty() {
            return Ok(None);
        }
        let indent = (self.left(first), self.indent.1, self.indent.2);
        Ok(Some(Self::new(rest.to_vec(), self.align, indent, self.line_spacing, self.tab_stops.clone())))
    }

    /// `_calculate_content_height`.
    fn content_height(&mut self) -> f64 {
        let Some((last, lines)) = self.lines.split_last() else { return 0.0 };
        let height = python::sum(lines.iter().map(|l| leading(l.height(), self.line_spacing)));
        let last = last.height();
        self.last_line_spacing = leading(last, self.line_spacing) - last;
        height + last
    }

    fn render(&self, x: f64, mut y: f64, m: &Matrix44, out: &mut Vec<Draw>) {
        for (i, line) in self.lines.iter().enumerate() {
            line.render(x + self.left(i == 0), y, m, out);
            y -= leading(line.height(), self.line_spacing);
        }
    }
}

/// `Column`.
#[derive(Debug, Clone, PartialEq)]
struct Column {
    width: f64,
    height: Option<f64>,
    gutter: f64,
    blocks: Vec<Block>,
}

impl Column {
    /// `used_content_height`.
    fn used_height(&self) -> f64 {
        let Some((last, blocks)) = self.blocks.split_last() else { return 0.0 };
        python::sum(blocks.iter().map(|p| p.height() + p.distance())) + last.height()
    }

    /// `content_height`.
    fn content_height(&self) -> f64 {
        self.height.unwrap_or_else(|| self.used_height())
    }

    /// `append_paragraphs`: what does not fit is given back.
    fn append(&mut self, blocks: Vec<Block>) -> Result<Vec<Block>, LayoutError> {
        let mut rest = Vec::new();
        for mut block in blocks {
            if !rest.is_empty() {
                rest.push(block);
                continue;
            }
            if let Block::Paragraph(p) = &mut block {
                p.width = self.width;
                if p.width < 1e-6 {
                    return Err(LayoutError);
                }
                let height = self.height.map(|h| h - self.used_height());
                rest.extend(p.distribute(height)?.map(Block::Paragraph));
            }
            self.blocks.push(block);
        }
        Ok(rest)
    }
}

/// `ColumnBackgroundRenderer`: what is drawn behind the columns.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Background {
    /// How far it goes over the column.
    pub offset: f64,
    pub fill: bool,
    pub frame: bool,
}

/// `Layout`.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    width: f64,
    columns: Vec<Column>,
    current: usize,
    background: Background,
}

impl Layout {
    #[must_use]
    pub const fn new(width: f64, background: Background) -> Self {
        Self { width, columns: Vec::new(), current: 0, background }
    }

    /// `append_column`: a width of 0 is the width of the layout, no height grows with the text.
    pub fn append_column(&mut self, width: f64, height: Option<f64>, gutter: f64) {
        let width = if width == 0.0 { self.width } else { width };
        self.columns.push(Column { width, height, gutter, blocks: Vec::new() });
    }

    /// `_new_column`: like the last one.
    fn new_column(&mut self) -> Result<(), LayoutError> {
        let last = self.columns.last().ok_or(LayoutError)?;
        let column = Column { width: last.width, height: Some(last.content_height()), gutter: last.gutter, blocks: Vec::new() };
        self.columns.push(column);
        Ok(())
    }

    /// `next_column`.
    ///
    /// # Errors
    /// Without a column.
    pub fn next_column(&mut self) -> Result<(), LayoutError> {
        self.current += 1;
        if self.current >= self.columns.len() { self.new_column() } else { Ok(()) }
    }

    /// `append_paragraphs` of one paragraph, through as many columns as it needs.
    ///
    /// # Errors
    /// Without a column, for one without width, and where a hundred columns are not enough.
    pub fn append(&mut self, block: Block) -> Result<(), LayoutError> {
        let mut rest = vec![block];
        while let Some(column) = self.columns.get_mut(self.current) {
            rest = column.append(rest)?;
            if rest.is_empty() {
                return Ok(());
            }
            self.current += 1;
        }
        while !rest.is_empty() {
            self.new_column()?;
            self.current = self.columns.len() - 1;
            rest = self.columns[self.current].append(rest)?;
            if self.current > 100 {
                return Err(LayoutError);
            }
        }
        Ok(())
    }

    /// `place` with an alignment (`LayoutAlignment`, 1 to 9) and `render`.
    #[must_use]
    pub fn render(&self, align: i64, m: &Matrix44) -> Vec<Draw> {
        let width = self
            .columns
            .split_last()
            .map_or(self.width, |(last, columns)| python::sum(columns.iter().map(|c| c.width + c.gutter)) + last.width);
        let height = python::largest(self.columns.iter().map(Column::content_height)).unwrap_or(0.0);
        // `insert_location`
        let mut x = 0.0
            + match (align - 1).rem_euclid(3) {
                0 => 0.0,
                1 => -(width / 2.0),
                _ => -width,
            };
        let top = match align {
            1..=3 => 0.0,
            4..=6 => height / 2.0,
            _ => height,
        };
        let mut out = Vec::new();
        for column in &self.columns {
            self.render_background(column, x, top, m, &mut out);
            let mut y = top;
            for block in &column.blocks {
                if let Block::Paragraph(p) = block {
                    p.render(x, y, m, &mut out);
                }
                y -= block.height() + block.distance();
            }
            x += column.width + column.gutter;
        }
        out
    }

    fn render_background(&self, column: &Column, x: f64, y: f64, m: &Matrix44, out: &mut Vec<Draw>) {
        let Background { offset, fill, frame } = self.background;
        if !fill && !frame {
            return;
        }
        let (left, bottom) = (x - offset, y - column.content_height() - offset);
        let (right, top) = (x + column.width + offset, y + offset);
        let corners: Vec<Vec3> = [(left, top), (right, top), (right, bottom), (left, bottom), (left, top)]
            .iter()
            .map(|&(x, y)| m.transform(Vec3::new(x, y, 0.0)))
            .collect();
        let lines: Vec<Draw> = if frame { corners.windows(2).map(|v| Draw::Line(v[0], v[1])).collect() } else { Vec::new() };
        if fill {
            out.push(Draw::Fill(corners));
        }
        out.extend(lines);
    }
}
