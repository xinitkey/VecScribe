//! The sheet on its mat, as the page draws it: paper, its grid, grey where the carriage does not get to, the strokes in
//! ink, or those still to be written in pencil with a red dot where the pen goes on; a part of the sheet in a dashed
//! box, the rest in pencil. Drawn once and kept, so that a slow computer has little to do. Over it a red ring where the
//! pen is now.
//!
//! Rulers along its edges, and what stands on it in a frame of its own (`web/stretch.js`): stretched by its grips,
//! moved to a side, opened with a double click or Enter, taken away with Delete.

use std::cell::Cell;
use std::iter::successors;
use std::time::{Duration, Instant};

use iced::keyboard::{self, key::Named};
use iced::widget::canvas::{self, Action, Cache, Event, Frame, Geometry, Path, Program, Stroke as Pencil, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, Vector, alignment, color, mouse, window};
use vecscribe_layout::Pens;
use vecscribe_text::model::Align;

use crate::frames::{self, Frame as Framed, Grip, Guides, Reach, Size as Stretch};
use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::work::{Mm, Stroke};

/// Room around the sheet, in points of the window.
const ROOM: f32 = 14.0;
const ZOOM: std::ops::RangeInclusive<f32> = 1.0..=12.0;
/// What the buttons under the sheet go through.
pub const STEPS_NEAR: [f32; 8] = [1.0, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0];
/// So many strokes are drawn together and kept: where nothing changes, nothing is drawn again.
const BATCH: usize = 48;
/// The strokes are kept in no more lots than this, each at least so many batches: a lot costs time in every picture of
/// the window, and to draw it anew takes the longer the larger it is.
const LOTS: usize = 8;
const LOT: usize = 16;
/// The paper is put together of bands at least so high, in points: where something changes, a band or two are painted.
const BAND: f32 = 32.0;
/// The ink of the page: 0.4 mm.
const NIB: f32 = 0.4;
/// The red dot: 1.1 mm.
const DOT: f32 = 1.1;
/// The dashes of the box around a part: mm.
const DASHES: [f32; 2] = [1.6, 1.2];
/// The ring where the pen is, in points: of the same size however near the sheet is, and no higher than a small letter.
const RING: f32 = 4.5;
/// The ring gets to a new place in this time: a little longer than the board takes to tell the next one, so that it
/// goes on without stops.
const GLIDE: Duration = Duration::from_millis(600);
/// Time between two pictures of the ring on its way: drawn by the graphics card, and by the processor, which on macOS
/// has the whole window to paint for each.
const STEPS: [Duration; 2] =
    [Duration::from_millis(40), Duration::from_millis(if cfg!(target_os = "macos") { 250 } else { 100 })];

/// The lines of the mat are so far apart, in points: the thin and the bold ones.
const MAT_LINES: [f32; 2] = [24.0, 120.0];
/// The rulers: as high along the top and as wide along the left, in points.
const RULER: (f32, f32) = (22.0, 24.0);
/// A frame as the page draws it: the outline of the chosen one, of one under the pointer, the grips.
const CHOSEN: Color = color!(0x1d46c4);
const HOVERED: Color = color!(0x5b78d8);
/// How far from its middle a grip is taken hold of, in points.
const GRIP_REACH: f32 = 12.0;
/// A press that moves less than this is a click, in points.
const STILL: f32 = 3.0;
/// What stands in the text or in the middle leaves its place only when it is really pulled.
const STILL_IN_TEXT: f32 = 8.0;
/// A frame that is moved clings to an edge or a middle this near, in points, but no farther than in mm.
const CLING: (f32, f32) = (7.0, 3.0);
/// A picture in the hand is drawn with about so many points: it is painted anew at every move.
const RAISED: usize = 6000;

/// What the person does on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub enum Chose {
    /// The box of a part so far: left, top, right, bottom in mm.
    Moved([f32; 4]),
    /// The button was let go.
    Done,
    /// The frame of this number was stretched to a size or put to a place.
    Stretched(usize, Stretch),
    /// The frame was moved to a side.
    Sided(usize, Align),
    /// The same by the keys: the size and the place stand until they rest.
    Keyed(usize, Stretch),
    /// The frame is opened: in its dialog, or its lines in the text.
    Open(usize),
    Remove(usize),
    /// The frame was let go: a size the keys gave it and that is not in the text yet is forgotten.
    Unpicked,
    /// The sheet is seen nearer or farther.
    Zoomed,
    /// A double click away from the frames, in mm of the sheet: the word there is shown in the text.
    Word(f32, f32),
}

/// A frame being stretched or moved.
#[derive(Debug, Clone)]
struct Drag {
    n: usize,
    /// None: the frame is moved.
    grip: Option<Grip>,
    /// Where the button went down, in points of the canvas.
    from: Point,
    size: Stretch,
    side: Align,
    /// How far a frame that only goes to a side was moved, mm, and the side it is nearer to then; none while it was
    /// hardly moved.
    moved: Option<(f32, Align)>,
    /// The guides the frame clings to: one across the sheet, one down.
    clings: [Option<f64>; 2],
}

/// A stroke without the points nearer to its line than so many mm. It is looked at in short parts: the time a whole one
/// takes can grow with the square of its points.
fn smoothed(stroke: &Stroke, tolerance: f64) -> Stroke {
    const PART: usize = 128;
    let points: Vec<_> = stroke.iter().map(|p| vecscribe_geometry::Point { x: p.x.into(), y: p.y.into() }).collect();
    let mut kept: Stroke = stroke.first().copied().into_iter().collect();
    for start in (0..points.len().saturating_sub(1)).step_by(PART) {
        let part = &points[start..points.len().min(start + PART + 1)];
        let rest = vecscribe_machine::geometry::simplify(part, tolerance);
        kept.extend(rest.iter().skip(1).map(|p| Mm { x: p.x as f32, y: p.y as f32 }));
    }
    kept
}

/// The strokes of a frame that is moved or stretched, in mm where they stand on the sheet: they are seen in its new
/// place until the layout has it.
#[derive(Debug, Clone)]
struct Raised {
    n: usize,
    /// The showing of the frames they are of.
    shown: u64,
    strokes: Vec<Stroke>,
}

/// Left, top, right, bottom of two corners.
fn box_of(a: Point, b: Point) -> [f32; 4] {
    [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)]
}

/// The box around strokes, mm.
fn box_around(strokes: &[Stroke]) -> [f32; 4] {
    let none = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    strokes.iter().flatten().fold(none, |[x0, y0, x1, y1], p| [x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)])
}

/// Lots contain whole batches. Their bounds come from the same pass over the points.
fn enclosing(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// Whether the middle of a stroke is in the box, as the page tells it.
pub fn is_inside(stroke: &[Mm], bounds: [f32; 4]) -> bool {
    middle_inside(stroke.iter().copied(), bounds)
}

/// Use the same precision as the preview without allocating a second stroke.
pub fn selected(stroke: &[vecscribe_geometry::Point], bounds: [f32; 4]) -> bool {
    middle_inside(stroke.iter().map(|p| Mm { x: p.x as f32, y: p.y as f32 }), bounds)
}

fn middle_inside(mut stroke: impl Iterator<Item = Mm>, [x0, y0, x1, y1]: [f32; 4]) -> bool {
    let Some(first) = stroke.next() else { return false };
    let (mut lo, mut hi) = (first, first);
    for p in stroke {
        (lo.x, lo.y, hi.x, hi.y) = (lo.x.min(p.x), lo.y.min(p.y), hi.x.max(p.x), hi.y.max(p.y));
    }
    let (x, y) = ((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
    x >= x0 && x <= x1 && y >= y0 && y <= y1
}

/// Where the pen is, in mm of the sheet, on its way from the place told before to the one told last.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pen {
    from: Point,
    to: Point,
    since: Instant,
}

impl Pen {
    /// How much of the way is behind it.
    fn part(&self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.since).as_secs_f32() / GLIDE.as_secs_f32()).min(1.0)
    }

    fn at(&self, now: Instant) -> Point {
        self.from + (self.to - self.from) * self.part(now)
    }

    fn moves(&self, now: Instant) -> bool {
        self.from != self.to && self.part(now) < 1.0
    }
}

/// The cutting mat: its colour and its lines from the top left corner.
fn draw_mat(frame: &mut Frame, look: Look) {
    let (thin, bold) = look.mat_lines();
    let (width, height) = (frame.width(), frame.height());
    frame.fill_rectangle(Point::ORIGIN, frame.size(), look.mat());
    for (every, colour) in [(24.0, thin), (120.0, bold)] {
        let lines = Path::new(|b| {
            let mut x = every;
            while x < width {
                b.move_to(Point::new(x, 0.0));
                b.line_to(Point::new(x, height));
                x += every;
            }
            let mut y = every;
            while y < height {
                b.move_to(Point::new(0.0, y));
                b.line_to(Point::new(width, y));
                y += every;
            }
        });
        frame.stroke(&lines, Pencil::default().with_color(colour).with_width(1.0));
    }
}

/// The mat under the whole window. The sheet draws its own piece: its left edge stands on a bold line of this one.
#[derive(Debug, Clone, Copy)]
pub struct Mat(pub Look);

impl<M> Program<M> for Mat {
    type State = (Cell<Option<Look>>, Cache);

    fn draw(&self, kept: &Self::State, renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        if kept.0.replace(Some(self.0)) != Some(self.0) {
            kept.1.clear();
        }
        vec![kept.1.draw(renderer, bounds.size(), |frame| draw_mat(frame, self.0))]
    }
}

/// What the sheet shows.
#[derive(Debug)]
pub struct Sheet {
    pub look: Look,
    width: f32,
    height: f32,
    reach: [f32; 4],
    grid: (f32, f32, f32),
    strokes: Vec<Stroke>,
    /// The pen of each of them, from 1; empty when the first one writes them all.
    pens: Vec<u8>,
    /// What the pens write in, the first of them is pen 1.
    inks: [Color; Pens::COUNT],
    /// The strokes from this one on are in pencil.
    pencil_from: Option<usize>,
    /// Where the pen goes on.
    dot: Option<Mm>,
    /// Where the pen is now, as the plotter tells it.
    pen: Option<Pen>,
    step: Cell<Duration>,
    /// How near the sheet is seen, and how near the buttons want it.
    near: Cell<f32>,
    wanted: Cell<Option<f32>>,
    /// A part of the sheet: the strokes outside it in pencil.
    part: Option<[f32; 4]>,
    /// A left drag draws the box of a part instead of moving the sheet.
    pub choosing: bool,
    /// What can be stretched on this sheet.
    frames: Vec<Framed>,
    /// What they cling to as they are moved.
    guides: Guides,
    /// So many times frames were shown: a size chosen by the keys holds until the next ones come.
    shown: u64,
    /// For the names on the frames.
    pub lang: Lang,
    under: Cache,
    lots: Vec<Cache>,
    /// Where the strokes of every lot are, mm.
    places: Vec<[f32; 4]>,
    /// Bounds in mm stay the same while the pen moves, even on a long, detailed path.
    batches: Vec<[f32; 4]>,
    /// The batch the pen is in: it changes with every stroke written, its lot does not.
    written: Cache,
    over: Cache,
    rulers: Cache,
}

/// Where the person has moved the sheet to, and what they hold.
#[derive(Debug, Clone)]
pub struct Place {
    zoom: f32,
    pan: Vector,
    held: Option<(Point, Vector)>,
    /// Where the box of a part began, in mm.
    from: Option<Point>,
    seen: Size,
    /// Where the pointer is on the canvas.
    pointer: Option<Point>,
    /// The frame chosen by a click.
    picked: Option<usize>,
    drag: Option<Drag>,
    click: Option<iced::advanced::mouse::Click>,
    /// The size the keys gave a frame, at a showing of the frames.
    keyed: Option<(usize, Stretch, u64)>,
    raised: Option<Raised>,
    /// Alt is held: a frame clings to nothing.
    alt: bool,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: Vector::ZERO,
            held: None,
            from: None,
            seen: Size::ZERO,
            pointer: None,
            picked: None,
            drag: None,
            click: None,
            keyed: None,
            raised: None,
            alt: false,
        }
    }
}

impl Sheet {
    pub fn new(look: Look) -> Self {
        Self {
            look,
            width: 165.0,
            height: 205.0,
            reach: [0.0, 0.0, 165.0, 205.0],
            grid: (5.0, 0.0, 0.0),
            strokes: Vec::new(),
            pens: Vec::new(),
            inks: [look::INK; Pens::COUNT],
            pencil_from: None,
            dot: None,
            pen: None,
            step: Cell::new(STEPS[0]),
            near: Cell::new(1.0),
            wanted: Cell::new(None),
            part: None,
            choosing: false,
            frames: Vec::new(),
            guides: Guides::default(),
            shown: 0,
            lang: Lang::default(),
            under: Cache::new(),
            lots: Vec::new(),
            places: Vec::new(),
            batches: Vec::new(),
            written: Cache::new(),
            over: Cache::new(),
            rulers: Cache::new(),
        }
    }

    /// What can be stretched on the sheet on screen; none while a part is chosen or the pen is followed.
    /// `column` is where the text of the sheet stands: its left and its right edge, mm.
    pub fn set_frames(&mut self, frames: Vec<Framed>, column: Option<[f64; 2]>) {
        self.frames = frames;
        let (cell, x, y) = self.grid;
        self.guides = Guides::new(self.reach_mm(), column).on_squares((cell.into(), x.into(), y.into()));
        self.shown += 1;
    }

    fn reach_mm(&self) -> Reach {
        self.reach.map(f64::from)
    }

    /// A frame of the sheet on screen.
    pub fn frame(&self, n: usize) -> Option<&Framed> {
        self.frames.get(n)
    }

    /// A sheet of this size with these strokes.
    pub fn show(&mut self, (width, height): (f32, f32), reach: [f32; 4], grid: (f32, f32, f32), strokes: Vec<Stroke>) {
        (self.width, self.height, self.reach, self.grid) = (width, height, reach, grid);
        self.strokes = strokes;
        self.pens.clear();
        self.batches = self.strokes.chunks(BATCH).map(box_around).collect();
        self.places = self.batches.chunks(self.lot()).filter_map(|group| group.iter().copied().reduce(enclosing)).collect();
        self.lots.resize_with(self.places.len(), Cache::new);
        (self.pencil_from, self.dot, self.part) = (None, None, None);
        self.set_frames(Vec::new(), None);
        self.redraw();
    }

    /// The pen of every stroke of the sheet shown, from 1; empty when the first one writes them all. And their colours.
    pub fn set_inks(&mut self, of: Vec<u8>, inks: [Color; Pens::COUNT]) {
        if of != self.pens || inks != self.inks {
            (self.pens, self.inks) = (of, inks);
            self.clear_strokes();
        }
    }

    /// The box of a part; none: the whole sheet.
    pub fn set_part(&mut self, part: Option<[f32; 4]>) {
        if part != self.part {
            self.part = part;
            self.clear_strokes();
            self.over.clear();
        }
    }

    /// The strokes from `first` on in pencil, with a red dot at its start if asked; none: all in ink.
    pub fn pencil_from(&mut self, first: Option<usize>, dot: bool) {
        let dot = first.filter(|_| dot).and_then(|n| self.strokes.get(n)).and_then(|s| s.first()).copied();
        if first == self.pencil_from && dot == self.dot {
            return;
        }
        let was = self.batch_written();
        let before = std::mem::replace(&mut self.pencil_from, first);
        match (before, first) {
            // only the strokes between the old border and the new one change: in the batch of the pen, or in their lots
            (Some(_), Some(_)) if self.batch_written() == was => self.written.clear(),
            (Some(a), Some(b)) => {
                let lot = self.lot() * BATCH;
                self.lots.iter().take(a.max(b) / lot + 1).skip(a.min(b) / lot).for_each(Cache::clear);
                self.written.clear();
            }
            _ => self.clear_strokes(),
        }
        self.dot = dot;
        self.over.clear();
    }

    /// So many batches are a lot.
    fn lot(&self) -> usize {
        self.strokes.len().div_ceil(BATCH).div_ceil(LOTS).max(LOT)
    }

    /// The batch the pen is in, while some of the strokes are in pencil.
    fn batch_written(&self) -> Option<usize> {
        self.pencil_from.filter(|first| *first < self.strokes.len()).map(|first| first / BATCH)
    }

    fn clear_strokes(&self) {
        self.lots.iter().for_each(Cache::clear);
        self.written.clear();
    }

    /// Its width and height, mm.
    pub fn size(&self) -> (f32, f32) {
        (self.width, self.height)
    }

    /// Where the pen is, in mm of the sheet; none: it is not known, or the sheet is not the one it writes.
    pub fn set_pen(&mut self, at: Option<Mm>, now: Instant) {
        let Some(to) = at.map(|p| Point::new(p.x, p.y)) else {
            self.pen = None;
            return;
        };
        match &mut self.pen {
            Some(pen) if pen.to == to => {}
            Some(pen) => *pen = Pen { from: pen.at(now), to, since: now },
            None => self.pen = Some(Pen { from: to, to, since: now }),
        }
    }

    /// Where the ring is drawn at a moment, mm.
    #[cfg(test)]
    pub fn pen_at(&self, now: Instant) -> Option<Mm> {
        self.pen.map(|pen| pen.at(now)).map(|p| Mm { x: p.x, y: p.y })
    }

    /// Forgets every picture that was kept.
    pub fn redraw(&self) {
        self.under.clear();
        self.clear_strokes();
        self.over.clear();
        self.rulers.clear();
    }

    /// How near the sheet is seen; 1 is the whole of it.
    pub fn zoom(&self) -> f32 {
        self.wanted.get().unwrap_or_else(|| self.near.get())
    }

    /// One step nearer (1) or farther (-1), or the whole sheet (0).
    pub fn zoom_by(&self, step: i8) {
        let now = self.zoom();
        let next = match step {
            1 => STEPS_NEAR.into_iter().find(|z| *z > now + 1e-3),
            -1 => STEPS_NEAR.into_iter().rev().find(|z| *z < now - 1e-3),
            _ => None,
        };
        self.wanted.set(Some(next.unwrap_or(if step > 0 { now } else { 1.0 })));
    }

    /// So near, with what is at a point of the canvas staying there; the whole sheet stands in the middle.
    fn zoom_to(&self, place: &mut Place, zoom: f32, at: Vector, bounds: Size) {
        let (before, corner) = self.scale(place, bounds);
        place.zoom = zoom.clamp(*ZOOM.start(), *ZOOM.end());
        if place.zoom <= 1.0 {
            place.pan = Vector::ZERO;
        } else {
            let (after, moved) = self.scale(place, bounds);
            place.pan += at - (at - corner) * (after / before) - moved;
        }
        self.near.set(place.zoom);
        self.redraw();
    }

    pub fn is_empty(&self) -> bool {
        self.strokes.is_empty()
    }

    /// Millimetres to points of the window, and the corner of the sheet.
    fn scale(&self, place: &Place, bounds: Size) -> (f32, Vector) {
        // the sheet stands in what the rulers leave
        let (top, left) = RULER;
        let (width, height) = (bounds.width - left, bounds.height - top);
        let fit = ((width - 2.0 * ROOM) / self.width).min((height - 2.0 * ROOM) / self.height);
        let k = fit.max(0.1) * place.zoom;
        let corner = Vector::new(left + (width - self.width * k) / 2.0, top + (height - self.height * k) / 2.0);
        (k, corner + place.pan)
    }

    /// The mat, the paper and its grid. A processor paints every shape that reaches into what has changed, and the whole
    /// of it, so nothing is drawn where the paper hides it, and the paper is put together of bands.
    fn draw_under(&self, frame: &mut Frame, k: f32, corner: Vector) {
        let paper = Rectangle::new(Point::ORIGIN + corner, Size::new(self.width * k, self.height * k));
        // the inside of the paper in whole points and clear of the lines of the mat: what is put together under its edge
        // shows no seam
        let line = |at: f32| (at + 1.0).rem_euclid(MAT_LINES[0]);
        let first = |at: f32| if line(at.ceil()) <= 2.0 { at.ceil() + 3.0 - line(at.ceil()) } else { at.ceil() };
        let last = |at: f32| if line(at.floor()) <= 2.0 { at.floor() - 1.0 - line(at.floor()) } else { at.floor() };
        let (x0, y0) = (first(paper.x + 1.0), first(paper.y + 1.0));
        let (x1, y1) = (last(paper.x + paper.width - 1.0), last(paper.y + paper.height - 1.0));
        let inside = Rectangle::new(Point::new(x0, y0), Size::new((x1 - x0).max(0.0), (y1 - y0).max(0.0)));
        self.draw_mat(frame, inside);
        let rim = |frame: &mut Frame, at: Point, size: Size, round: f32, hole: Rectangle, colour: Color| {
            let path = Path::new(|b| {
                b.rounded_rectangle(at, size, round.into());
                b.rectangle(hole.position(), hole.size());
            });
            frame.fill(&path, canvas::Fill { style: colour.into(), rule: canvas::fill::Rule::EvenOdd });
        };
        for (grow, dark) in [(7.0, 0.03), (4.0, 0.05), (2.0, 0.07)] {
            let at = paper.position() + Vector::new(-grow / 2.0, grow);
            rim(frame, at, paper.size() + Size::new(grow, 0.0), 4.0, inside, iced::color!(0x0a281e, dark));
        }
        rim(frame, paper.position(), paper.size(), 0.0, inside.shrink(1.0), look::PAPER);
        self.draw_paper(frame, paper, inside, k);
        let mm = |x: f32, y: f32| paper.position() + Vector::new(x * k, y * k);
        let [x0, y0, x1, y1] = self.reach;
        if x0 > 0.0 || y0 > 0.0 || x1 < self.width || y1 < self.height {
            // grey where the carriage does not get to
            let grey = look::BEYOND;
            let (x0, y0, x1, y1) = (x0.max(0.0), y0.max(0.0), x1.min(self.width), y1.min(self.height));
            frame.fill_rectangle(mm(0.0, 0.0), Size::new(self.width * k, y0 * k), grey);
            frame.fill_rectangle(mm(0.0, y1), Size::new(self.width * k, (self.height - y1) * k), grey);
            frame.fill_rectangle(mm(0.0, y0), Size::new(x0 * k, (y1 - y0) * k), grey);
            frame.fill_rectangle(mm(x1, y0), Size::new((self.width - x1) * k, (y1 - y0) * k), grey);
        }
    }

    /// The mat and its lines on the four sides of the paper.
    fn draw_mat(&self, frame: &mut Frame, paper: Rectangle) {
        let (thin, bold) = self.look.mat_lines();
        let whole = Rectangle::with_size(frame.size());
        let (right, bottom) = (paper.x + paper.width, paper.y + paper.height);
        let sides = [
            Rectangle { height: paper.y, ..whole },
            Rectangle { y: bottom, height: whole.height - bottom, ..whole },
            Rectangle { y: paper.y, width: paper.x, height: paper.height, ..whole },
            Rectangle { x: right, y: paper.y, width: whole.width - right, height: paper.height },
        ];
        for side in sides.iter().filter_map(|side| side.intersection(&whole)) {
            frame.fill_rectangle(side.position(), side.size(), self.look.mat());
            let (right, bottom) = (side.x + side.width, side.y + side.height);
            for (every, colour) in MAT_LINES.into_iter().zip([thin, bold]) {
                let on = |from: f32, to: f32| {
                    let first = (from / every).ceil().max(1.0) as u32;
                    (first..).map(move |n| n as f32 * every).take_while(move |at| *at < to)
                };
                let lines = Path::new(|b| {
                    for x in on(side.x, right) {
                        b.move_to(Point::new(x, side.y));
                        b.line_to(Point::new(x, bottom));
                    }
                    for y in on(side.y, bottom) {
                        b.move_to(Point::new(side.x, y));
                        b.line_to(Point::new(right, y));
                    }
                });
                frame.stroke(&lines, Pencil::default().with_color(colour).with_width(1.0));
            }
        }
    }

    /// The paper and its grid in bands, parted on the lines of the grid: there a line hides where two of them meet.
    fn draw_paper(&self, frame: &mut Frame, paper: Rectangle, inside: Rectangle, k: f32) {
        let (cell, gx, gy) = self.grid;
        let part = if cell > 0.0 { cell * (BAND / (cell * k)).ceil() } else { BAND / k };
        // where the bands end, mm
        let first = if cell > 0.0 { gy % cell } else { 0.0 };
        let mut ends = vec![0.0];
        ends.extend(successors(Some(first + part), |y| Some(y + part)).take_while(|y| *y < self.height));
        ends.push(self.height);
        let bands = || ends.windows(2).map(|ends| (ends[0], ends[1]));
        let top = |y: f32| paper.y + y * k;
        for (from, to) in bands() {
            let (from, to) = (top(from).max(inside.y), top(to).min(inside.y + inside.height));
            if to > from {
                frame.fill_rectangle(Point::new(inside.x, from), Size::new(inside.width, to - from), look::PAPER);
            }
        }
        if cell <= 0.0 {
            return;
        }
        // as the page: from the first lines of the grid, every cell
        let lines =
            |first: f32, to: f32| successors(Some(first % cell), move |at| Some(at + cell)).take_while(move |at| *at <= to);
        let line = Pencil::default().with_color(look::GRID).with_width((0.15 * k).max(0.6));
        for (from, to) in bands() {
            let cells = Path::new(|b| {
                for x in lines(gx, self.width) {
                    b.move_to(Point::new(paper.x + x * k, top(from)));
                    b.line_to(Point::new(paper.x + x * k, top(to)));
                }
                for y in lines(gy, self.height).filter(|y| (*y > from || from == 0.0) && *y <= to) {
                    b.move_to(Point::new(paper.x, top(y)));
                    b.line_to(Point::new(paper.x + self.width * k, top(y)));
                }
            });
            frame.stroke(&cells, line);
        }
    }

    fn draw_batch(&self, frame: &mut Frame, number: usize, k: f32, corner: Vector) {
        let batch = self.strokes.chunks(BATCH).nth(number).unwrap_or_default();
        let at = |p: &Mm| Point::new(p.x * k, p.y * k) + corner;
        // A fixed batch needs no temporary vectors. Test each stroke against the selection just once. 0 is the pencil.
        let mut inked = [0; BATCH];
        for (n, stroke) in batch.iter().enumerate() {
            let all = number * BATCH + n;
            if self.pencil_from.is_none_or(|first| all < first) && self.part.is_none_or(|b| is_inside(stroke, b)) {
                inked[n] = self.pens.get(all).copied().unwrap_or(1);
            }
        }
        // the pencil under the ink, as the page draws them
        for (ink, colour) in (0..).zip(std::iter::once(look::PENCIL).chain(self.inks)) {
            if !inked[..batch.len()].contains(&ink) {
                continue;
            }
            let path = Path::new(|b| {
                for (n, stroke) in batch.iter().enumerate() {
                    if inked[n] != ink {
                        continue;
                    }
                    let Some(first) = stroke.first() else { continue };
                    b.move_to(at(first));
                    if stroke.len() == 1 {
                        b.line_to(at(&Mm { x: first.x + 0.01, y: first.y })); // a dot
                    }
                    stroke[1..].iter().for_each(|p| b.line_to(at(p)));
                }
            });
            let line = Pencil::default()
                .with_color(colour)
                .with_width((NIB * k).max(0.8))
                .with_line_cap(canvas::LineCap::Round)
                .with_line_join(canvas::LineJoin::Round);
            frame.stroke(&path, line);
        }
    }

    /// The strokes of a lot but those of the batch that is being written, which is drawn over them by itself.
    fn draw_lot(&self, frame: &mut Frame, number: usize, k: f32, corner: Vector, size: Size) {
        let (lot, written) = (self.lot(), self.batch_written());
        for batch in number * lot..((number + 1) * lot).min(self.batches.len()) {
            if Some(batch) != written && self.around(self.batches[batch], k, corner, size).is_some() {
                self.draw_batch(frame, batch, k, corner);
            }
        }
    }

    /// What strokes in this box may touch, as far as the canvas goes: what is kept in it is painted again only there.
    fn around(&self, [x0, y0, x1, y1]: [f32; 4], k: f32, corner: Vector, size: Size) -> Option<Rectangle> {
        if x0 > x1 || y0 > y1 {
            return None; // empty strokes
        }
        let (at, room) = (Point::new(x0 * k, y0 * k) + corner, (NIB * k).max(0.8) + 2.0);
        Rectangle::new(at, Size::new((x1 - x0) * k, (y1 - y0) * k)).expand(room).intersection(&Rectangle::with_size(size))
    }

    fn draw_over(&self, frame: &mut Frame, k: f32, corner: Vector) {
        let at = |x: f32, y: f32| Point::new(x * k, y * k) + corner;
        if let Some(dot) = self.dot {
            frame.fill(&Path::circle(at(dot.x, dot.y), (DOT * k).max(3.0)), look::NEXT);
        }
        if let Some([x0, y0, x1, y1]) = self.part {
            let dashes = DASHES.map(|d| (d * k).max(3.0));
            let line = Pencil {
                line_dash: canvas::LineDash { segments: &dashes, offset: 0 },
                ..Pencil::default().with_color(look::NEXT).with_width((0.35 * k).max(1.0))
            };
            frame.stroke(&Path::rectangle(at(x0, y0), Size::new((x1 - x0) * k, (y1 - y0) * k)), line);
        }
    }

    /// The ring where the pen is: the sheet under it stays as it was drawn.
    fn draw_pen(&self, frame: &mut Frame, now: Instant, k: f32, corner: Vector) {
        let Some(pen) = &self.pen else { return };
        let p = pen.at(now);
        let at = Point::new(p.x * k, p.y * k) + corner;
        touch(frame, Rectangle::new(at, Size::ZERO).expand(RING));
        let ring = Path::circle(at, RING);
        frame.fill(&ring, look::PEN.scale_alpha(0.18));
        frame.stroke(&ring, Pencil::default().with_color(look::PEN).with_width(1.5));
    }

    /// A point of the window in millimetres of the sheet.
    fn mm(&self, place: &Place, bounds: Rectangle, at: Point) -> Point {
        let (k, corner) = self.scale(place, bounds.size());
        Point::new((at.x - corner.x) / k, (at.y - corner.y) / k)
    }

    /// Where frame `n` is drawn, in points, and its size: as stretched, moved or sized by the keys while that goes on.
    fn frame_rect(&self, place: &Place, n: usize, k: f32, corner: Vector) -> Option<(Rectangle, Stretch)> {
        let f = self.frames.get(n)?;
        let drag = place.drag.as_ref().filter(|d| d.n == n);
        let keyed = place.keyed.as_ref().filter(|(m, _, shown)| *m == n && *shown == self.shown).map(|(_, size, _)| size.clone());
        let size = drag.map(|d| d.size.clone()).or(keyed).unwrap_or_else(|| Stretch::of(f));
        let (x, y) = frames::stretched_place(f, &size);
        let moved = drag.and_then(|d| d.moved).map_or(0.0, |(by, _)| by);
        let at = Point::new((x as f32 + moved) * k, y as f32 * k) + corner;
        Some((Rectangle::new(at, Size::new(size.width as f32 * k, size.height as f32 * k)), size))
    }

    /// Where the grips of a frame are, in points.
    fn grips_of(f: &Framed, r: Rectangle, size: &Stretch) -> Vec<(Grip, Point)> {
        let columns = size.columns.as_ref().unwrap_or(&f.columns);
        let (right, bottom) = (r.x + r.width, r.y + r.height);
        let at = |grip| match grip {
            Grip::W => Point::new(r.x, r.center_y()),
            Grip::E => Point::new(right, r.center_y()),
            Grip::S => Point::new(r.center_x(), bottom),
            Grip::Sw => Point::new(r.x, bottom),
            Grip::Se => Point::new(right, bottom),
            Grip::Column(n) => {
                let before: f64 = columns.iter().take(n).sum();
                Point::new(r.x + (before / size.width) as f32 * r.width, r.center_y())
            }
        };
        f.grips().into_iter().map(|grip| (grip, at(grip))).collect()
    }

    /// The frame at a point of the canvas, and its grip there if any: the chosen frame first, then the one on top.
    fn hit(&self, place: &Place, p: Point, k: f32, corner: Vector) -> Option<(usize, Option<Grip>)> {
        for n in place.picked.into_iter().chain((0..self.frames.len()).rev()) {
            let Some((r, size)) = self.frame_rect(place, n, k, corner) else { continue };
            if !r.expand(GRIP_REACH).contains(p) {
                continue;
            }
            for (grip, at) in Self::grips_of(&self.frames[n], r, &size) {
                let (dx, dy) = ((p.x - at.x).abs(), (p.y - at.y).abs());
                let held = if matches!(grip, Grip::Column(_)) { dx <= 6.0 && dy <= 16.0 } else { dx.hypot(dy) <= GRIP_REACH };
                if held {
                    return Some((n, Some(grip)));
                }
            }
            if r.expand(2.0).contains(p) {
                return Some((n, None));
            }
        }
        None
    }

    /// Takes up the strokes of a frame that is changed, once for each showing of the frames.
    fn raise(&self, place: &mut Place, n: usize) {
        if place.raised.as_ref().is_some_and(|r| r.n == n && r.shown == self.shown) {
            return;
        }
        let Some(f) = self.frames.get(n) else { return };
        let around = [f.x - 0.5, f.y - 0.5, f.x + f.width + 0.5, f.y + f.height + 0.5].map(|v| v as f32);
        let inside: Vec<&Stroke> = self.strokes.iter().filter(|s| is_inside(s, around)).collect();
        let count = |strokes: &[Stroke]| strokes.iter().map(Vec::len).sum::<usize>();
        let mut strokes: Vec<Stroke> = inside.into_iter().cloned().collect();
        // first go the points that hardly change a line, by tolerances in mm
        for tolerance in [0.05, 0.1, 0.2, 0.4] {
            if count(&strokes) <= RAISED {
                break;
            }
            strokes = strokes.iter().map(|s| smoothed(s, tolerance)).collect();
        }
        let every = count(&strokes).div_ceil(RAISED).max(1);
        if every > 1 && strokes.len() > 20 * every {
            // of a photo some of its many strokes are enough
            strokes = strokes.into_iter().step_by(every).collect();
        } else if every > 1 {
            strokes = strokes.iter().map(|s| s.iter().step_by(every).chain(s.last()).copied().collect()).collect();
        }
        place.raised = Some(Raised { n, shown: self.shown, strokes });
    }

    /// The picture in the hand, over a sheet that shows faintly where it was.
    fn draw_raised(&self, frame: &mut Frame, place: &Place, k: f32, corner: Vector) {
        let Some(raised) = place.raised.as_ref().filter(|r| r.shown == self.shown) else { return };
        let Some((f, (to, _))) = self.frames.get(raised.n).zip(self.frame_rect(place, raised.n, k, corner)) else { return };
        let was = Point::new(f.x as f32, f.y as f32);
        let from = Rectangle::new(Point::new(was.x * k, was.y * k) + corner, Size::new(f.width as f32 * k, f.height as f32 * k));
        let (wide, high) = (to.width / from.width, to.height / from.height);
        let still = (to.x - from.x).abs().max((to.y - from.y).abs()) < 0.5 && (wide - 1.0).abs() < 1e-3;
        if still || (wide - high).abs() > 0.03 {
            return; // a table or a graph is written another way in its new size
        }
        touch(frame, from.expand(NIB * k));
        frame.fill_rectangle(from.position(), from.size(), look::PAPER.scale_alpha(0.8));
        frame.fill_rectangle(to.position(), to.size(), look::PAPER.scale_alpha(0.8));
        let at = |p: &Mm| Point::new(to.x + (p.x - was.x) * k * wide, to.y + (p.y - was.y) * k * high);
        let path = Path::new(|b| {
            for stroke in &raised.strokes {
                let Some(first) = stroke.first() else { continue };
                b.move_to(at(first));
                stroke[1..].iter().for_each(|p| b.line_to(at(p)));
            }
        });
        frame.stroke(&path, Pencil::default().with_color(look::INK.scale_alpha(0.75)).with_width((NIB * k).max(0.8)));
    }

    /// The guides a moved frame clings to, over the whole sheet.
    fn draw_guides(&self, frame: &mut Frame, [across, down]: [Option<f64>; 2], k: f32, corner: Vector) {
        let line = Pencil::default().with_color(look::NEXT).with_width(1.0);
        let end = Point::new(self.width * k, self.height * k) + corner;
        if let Some(x) = across.map(|x| x as f32 * k + corner.x) {
            touch(frame, Rectangle::new(Point::new(x, corner.y), Size::new(0.0, end.y - corner.y)));
            frame.stroke(&Path::line(Point::new(x, corner.y), Point::new(x, end.y)), line);
        }
        if let Some(y) = down.map(|y| y as f32 * k + corner.y) {
            touch(frame, Rectangle::new(Point::new(corner.x, y), Size::new(end.x - corner.x, 0.0)));
            frame.stroke(&Path::line(Point::new(corner.x, y), Point::new(end.x, y)), line);
        }
    }

    /// What can be done with the chosen frame, along the bottom of the canvas: as much of it as there is room for.
    fn draw_hint(&self, frame: &mut Frame, f: &Framed) {
        let own = |ru, en| self.lang.own(ru, en);
        let corner = own("Уголок меняет размер", "A corner changes the size");
        let hints: &[String] = &match (f.moves_freely(), f.lines.is_some(), f.grips().is_empty()) {
            (true, ..) if f.only_wide() => {
                let drag = own("Тяните таблицу, куда нужно", "Drag the table anywhere");
                let edge = own("Край меняет ширину", "An edge changes the width");
                let more = own("Двойной щелчок: изменить, Delete: убрать", "Double click: edit, Delete: remove");
                vec![format!("{drag}. {edge}. {more}"), format!("{drag}. {edge}"), drag.to_owned()]
            }
            (true, true, _) => vec![
                format!(
                    "{}. {corner}. {}",
                    own("Тяните рисунок, куда нужно", "Drag the picture anywhere"),
                    own("Двойной щелчок: настройки, Delete: убрать", "Double click: settings, Delete: remove")
                ),
                format!("{}. {corner}", own("Тяните рисунок, куда нужно", "Drag the picture anywhere")),
                own("Тяните рисунок, куда нужно", "Drag the picture anywhere").to_owned(),
            ],
            (true, false, false) => vec![format!("{}. {corner}", own("Тяните фото, куда нужно", "Drag the photo anywhere"))],
            (true, false, true) => vec![own("Тяните чертёж, куда нужно", "Drag the drawing anywhere").to_owned()],
            (false, ..) => vec![self.lang.t("stretchHint")],
        };
        self.draw_pill(frame, hints);
    }

    /// The first of the texts there is room for, along the bottom of the canvas.
    fn draw_pill(&self, frame: &mut Frame, texts: &[String]) {
        let wide = |text: &String| text.chars().count() as f32 * 6.6 + 24.0;
        let Some(text) = texts.iter().find(|text| wide(text) < frame.width() - RULER.1 - 16.0) else { return };
        let middle = Point::new((RULER.1 + frame.width()) / 2.0, frame.height() - 20.0);
        let size = Size::new(wide(text), 24.0);
        let pill = Rectangle::new(Point::new(middle.x - size.width / 2.0, middle.y - size.height / 2.0), size);
        touch(frame, pill);
        frame.fill(&Path::rounded_rectangle(pill.position(), size, 12.0.into()), look::INK.scale_alpha(0.88));
        frame.fill_text(Text {
            content: text.clone(),
            position: middle,
            color: Color::WHITE,
            size: 12.0.into(),
            align_x: iced::widget::text::Alignment::Center,
            align_y: alignment::Vertical::Center,
            ..Text::default()
        });
    }

    /// What the tag over a frame says: its size, or where it goes.
    fn tag(&self, f: &Framed, size: &Stretch, drag: Option<&Drag>) -> String {
        let lang = self.lang;
        if let (Some((x, y)), Some(Drag { grip: None, .. })) = (size.place, drag) {
            let words = lang.own("слева {x}, сверху {y} мм", "left {x}, top {y} mm").to_owned();
            let tenth = |v: f64| ((v * 10.0).round() / 10.0).to_string();
            return crate::i18n::fill(words, &[("x", tenth(x)), ("y", tenth(y))]);
        }
        if let Some((_, side)) = drag.and_then(|d| d.moved) {
            return lang.t(match side {
                Align::Left => "alignLeft",
                Align::Center => "alignCenter",
                Align::Right => "alignRight",
            });
        }
        let whole = |v: f64| format!("{}", (v + 0.5).floor());
        let key = if f.only_wide() { "stretchWide" } else { "stretchSize" };
        lang.tf(key, &[("name", f.name(lang)), ("w", whole(size.width)), ("h", whole(size.height))])
    }

    /// The frames under the pointer and the chosen one, with their grips; the pointer on the rulers.
    fn draw_live(&self, frame: &mut Frame, place: &Place, k: f32, corner: Vector) {
        self.draw_raised(frame, place, k, corner);
        if let Some(drag) = &place.drag {
            self.draw_guides(frame, drag.clings, k, corner);
            if drag.clings != [None; 2] {
                let key = if cfg!(target_os = "macos") { "Option" } else { "Alt" };
                let long = self.lang.own(
                    "Прилипает к краям и серединам. С {key} встаёт свободно",
                    "It clings to edges and middles. Hold {key} to place it freely",
                );
                let short = self.lang.own("С {key} не прилипает", "Hold {key} to place it freely");
                let said = |words: &str| crate::i18n::fill(words.to_owned(), &[("key", key.to_owned())]);
                self.draw_pill(frame, &[said(long), said(short)]);
            }
        }
        let hovered = place.pointer.filter(|_| place.drag.is_none()).and_then(|p| self.hit(place, p, k, corner)).map(|(n, _)| n);
        for (n, f) in self.frames.iter().enumerate() {
            let dragged = place.drag.as_ref().filter(|d| d.n == n);
            let chosen = place.picked == Some(n) || dragged.is_some();
            if !chosen && hovered != Some(n) {
                continue;
            }
            let Some((r, size)) = self.frame_rect(place, n, k, corner) else { continue };
            touch(frame, r.expand(GRIP_REACH));
            let outline = Path::rectangle(Point::new(r.x - 2.0, r.y - 2.0), Size::new(r.width + 4.0, r.height + 4.0));
            if chosen {
                frame.stroke(&outline, Pencil::default().with_color(CHOSEN).with_width(2.0));
            } else {
                let dashes = [4.0, 3.0];
                let line = Pencil {
                    line_dash: canvas::LineDash { segments: &dashes, offset: 0 },
                    ..Pencil::default().with_color(HOVERED).with_width(1.0)
                };
                frame.stroke(&outline, line);
            }
            for (grip, at) in Self::grips_of(f, r, &size) {
                let shape = match grip {
                    Grip::Column(_) => {
                        Path::rounded_rectangle(Point::new(at.x - 4.0, at.y - 11.0), Size::new(8.0, 22.0), 4.0.into())
                    }
                    _ => Path::circle(at, 7.0),
                };
                frame.fill(&shape, CHOSEN);
                frame.stroke(&shape, Pencil::default().with_color(Color::WHITE).with_width(2.0));
            }
            if chosen {
                let label = self.tag(f, &size, dragged);
                let width = label.chars().count() as f32 * 7.0 + 18.0;
                let top = Point::new(r.center_x() - width / 2.0, r.y - 32.0);
                touch(frame, Rectangle::new(top, Size::new(width, 22.0)));
                frame.fill(&Path::rounded_rectangle(top, Size::new(width, 22.0), 6.0.into()), CHOSEN);
                frame.fill_text(Text {
                    content: label,
                    position: Point::new(r.center_x(), top.y + 11.0),
                    color: Color::WHITE,
                    size: 12.0.into(),
                    align_x: iced::widget::text::Alignment::Center,
                    align_y: alignment::Vertical::Center,
                    ..Text::default()
                });
            }
        }
        if let Some(f) = place.picked.filter(|_| place.drag.is_none()).and_then(|n| self.frames.get(n)) {
            self.draw_hint(frame, f);
        }
        if let Some(p) = place.pointer {
            let (top, left) = RULER;
            let mark = Pencil::default().with_color(look::NEXT).with_width(1.0);
            if p.x > left {
                touch(frame, Rectangle::new(Point::new(p.x, top - 12.0), Size::new(0.0, 12.0)));
                frame.stroke(&Path::line(Point::new(p.x, top - 12.0), Point::new(p.x, top)), mark);
            }
            if p.y > top {
                touch(frame, Rectangle::new(Point::new(left - 12.0, p.y), Size::new(12.0, 0.0)));
                frame.stroke(&Path::line(Point::new(left - 12.0, p.y), Point::new(left, p.y)), mark);
            }
        }
    }

    /// Rulers along the top and the left, in millimetres of the sheet: every millimetre or half a centimetre where
    /// there is room for it, the centimetres named.
    fn draw_rulers(&self, frame: &mut Frame, k: f32, corner: Vector) {
        let (top, left) = RULER;
        let (width, height) = (frame.width(), frame.height());
        let colour = self.look.soft();
        frame.fill_rectangle(Point::ORIGIN, Size::new(width, top), self.look.mat());
        frame.fill_rectangle(Point::ORIGIN, Size::new(left, height), self.look.mat());
        let line = Pencil::default().with_color(colour).with_width(1.0);
        let marks = ruler_marks(self.width.max(self.height), k);
        let text = |content: String, position: Point, align_x, align_y| Text {
            content,
            position,
            color: colour,
            size: 10.0.into(),
            align_x,
            align_y,
            ..Text::default()
        };
        use iced::widget::text::Alignment as X;
        let ticks = Path::new(|b| {
            for (mm, long, _) in marks.iter().copied().take_while(|(mm, ..)| *mm <= self.width + 1e-3) {
                let x = (corner.x + mm * k).round() + 0.5;
                if x >= left && x <= width {
                    b.move_to(Point::new(x, top));
                    b.line_to(Point::new(x, top - [3.0, 5.0, 8.0][long]));
                }
            }
            for (mm, long, _) in marks.iter().copied().take_while(|(mm, ..)| *mm <= self.height + 1e-3) {
                let y = (corner.y + mm * k).round() + 0.5;
                if y >= top && y <= height {
                    b.move_to(Point::new(left, y));
                    b.line_to(Point::new(left - [3.0, 5.0, 8.0][long], y));
                }
            }
        });
        frame.stroke(&ticks, line);
        for (mm, _, name) in marks.iter().take_while(|(mm, ..)| *mm <= self.width + 1e-3) {
            let x = corner.x + mm * k;
            if let Some(name) = name.filter(|_| x >= left + 4.0 && x <= width - 4.0) {
                frame.fill_text(text(name.to_string(), Point::new(x, top - 10.0), X::Center, alignment::Vertical::Bottom));
            }
        }
        for (mm, _, name) in marks.iter().take_while(|(mm, ..)| *mm <= self.height + 1e-3) {
            let y = corner.y + mm * k;
            if let Some(name) = name.filter(|_| y >= top + 4.0 && y <= height - 4.0) {
                frame.fill_text(text(name.to_string(), Point::new(left - 10.0, y), X::Right, alignment::Vertical::Center));
            }
        }
    }
}

/// What is drawn anew each time reaches as far as this. A processor paints again only what the shapes have covered, and
/// counts them without the width of their lines: a shape nobody sees, a little larger, takes the rest of them in.
fn touch(frame: &mut Frame, shape: Rectangle) {
    let around = shape.expand(2.0);
    frame.fill_rectangle(around.position(), around.size(), Color::TRANSPARENT);
}

/// `rulerMarks`: the marks of a ruler `length` mm long at `pixels` points a millimetre: where, how long (0 to 2), and
/// the number of centimetres a named one says.
fn ruler_marks(length: f32, pixels: f32) -> Vec<(f32, usize, Option<u32>)> {
    let step = if pixels >= 5.0 {
        1
    } else if pixels >= 1.6 {
        5
    } else {
        10
    };
    let named = [1, 2, 5, 10].into_iter().find(|cm| (cm * 10) as f32 * pixels >= 24.0).unwrap_or(10);
    (0..=(length + 1e-3) as u32)
        .step_by(step)
        .map(|mm: u32| {
            let long = if mm.is_multiple_of(10) {
                2
            } else if mm.is_multiple_of(5) {
                1
            } else {
                0
            };
            (mm as f32, long, (mm.is_multiple_of(10) && (mm / 10).is_multiple_of(named)).then_some(mm / 10))
        })
        .collect()
}

impl Sheet {
    /// A key while a frame is chosen: Escape lets it go, Delete takes it away, Enter opens it, the arrows stretch it and
    /// with Alt move it.
    fn key(&self, place: &mut Place, key: &keyboard::Key, modifiers: keyboard::Modifiers) -> Option<Action<Chose>> {
        let n = place.picked?;
        let f = self.frames.get(n)?;
        let keyboard::Key::Named(key) = key else { return None };
        let step = match key {
            Named::Escape => {
                if place.drag.take().is_some() {
                    return Some(Action::request_redraw().and_capture());
                }
                (place.picked, place.keyed) = (None, None);
                return Some(Action::publish(Chose::Unpicked).and_capture());
            }
            // the keyboard goes on to the buttons, and the arrows with it
            Named::Tab => {
                (place.picked, place.keyed, place.drag) = (None, None, None);
                return Some(Action::publish(Chose::Unpicked));
            }
            Named::Delete | Named::Backspace if f.lines.is_some() => {
                place.picked = None;
                return Some(Action::publish(Chose::Remove(n)).and_capture());
            }
            Named::Enter => return Some(Action::publish(Chose::Open(n)).and_capture()),
            Named::ArrowRight => (1.0, 0.0),
            Named::ArrowLeft => (-1.0, 0.0),
            Named::ArrowDown => (0.0, 1.0),
            Named::ArrowUp => (0.0, -1.0),
            _ => return None,
        };
        // a drawing has a scale and no size of its own: it is only moved
        let moves = modifiers.alt() || f.kind == vecscribe_layout::ElementKind::Drawing;
        if modifiers.command() || if moves { !f.moves_freely() } else { f.only_wide() && step.1 != 0.0 } {
            return None;
        }
        let by = if modifiers.shift() { 5.0 } else { 1.0 };
        let now = place.keyed.as_ref().filter(|(m, _, shown)| *m == n && *shown == self.shown).map(|(_, size, _)| size.clone());
        let now = now.unwrap_or_else(|| Stretch::of(f));
        let (x, y) = now.place.unwrap_or((f.x, f.y));
        let size = if moves {
            let place = Some(((x + by * step.0).round(), (y + by * step.1).round()));
            Stretch { place, ..now }
        } else {
            let from = Framed { width: now.width, height: now.height, align: Align::Left, x, y, ..f.clone() };
            let wide = if from.keeps_shape() && step.0 == 0.0 { step.1 } else { step.0 };
            let grip = if wide != 0.0 { Grip::E } else { Grip::S };
            let size = frames::stretched_size(&from, grip, by * wide, by * step.1);
            // one the keys moved a moment ago is not put back into the text
            Stretch { place: size.place.or(now.place), ..size }
        };
        let size = size.within(f, self.reach_mm());
        self.raise(place, n);
        place.keyed = Some((n, size.clone(), self.shown));
        Some(Action::publish(Chose::Keyed(n, size)).and_capture())
    }

    /// The left button goes down on the sheet: a frame is chosen, stretched or moved; a double click opens it or
    /// shows the word there in the text; elsewhere the sheet is held.
    fn press(&self, place: &mut Place, bounds: Rectangle, at: Point, position: Point) -> Option<Action<Chose>> {
        let (k, corner) = self.scale(place, bounds.size());
        let click = iced::advanced::mouse::Click::new(at, mouse::Button::Left, place.click);
        place.click = Some(click);
        let hit = self.hit(place, at, k, corner);
        if click.kind() == iced::advanced::mouse::click::Kind::Double {
            place.drag = None;
            let chose = match hit {
                Some((n, _)) => Chose::Open(n),
                None => {
                    let mm = self.mm(place, bounds, at);
                    Chose::Word(mm.x, mm.y)
                }
            };
            return Some(Action::publish(chose).and_capture());
        }
        match hit {
            Some((n, grip)) => {
                place.picked = Some(n);
                let f = &self.frames[n];
                if grip.is_some() || f.moves() {
                    let size = Stretch::of(f);
                    place.drag = Some(Drag { n, grip, from: at, size, side: f.align, moved: None, clings: [None; 2] });
                }
            }
            None => {
                place.picked = None;
                place.held = Some((position, place.pan));
            }
        }
        Some(Action::request_redraw().and_capture())
    }

    /// The pointer moves while a frame is held.
    fn pull(&self, place: &mut Place, bounds: Rectangle, at: Point) {
        let (k, _) = self.scale(place, bounds.size());
        let Some(drag) = &mut place.drag else { return };
        let Some(f) = self.frames.get(drag.n) else { return };
        let (dx, dy) = (at.x - drag.from.x, at.y - drag.from.y);
        let still = if drag.grip.is_none() && f.moves_freely() && !f.free { STILL_IN_TEXT } else { STILL };
        let moved = dx.hypot(dy) > still;
        let (mm_x, mm_y) = (f64::from(dx / k), f64::from(dy / k));
        let reach = self.reach_mm();
        match drag.grip {
            _ if !moved => (drag.size, drag.clings) = (Stretch::of(f), [None; 2]),
            Some(grip) => drag.size = frames::stretched_size(f, grip, mm_x, mm_y).within(f, reach),
            None if f.moves_freely() => {
                let near = if place.alt { -1.0 } else { f64::from((CLING.0 / k).min(CLING.1)) };
                (drag.size, drag.clings) = frames::moved_place(f, (mm_x, mm_y), reach, &self.guides, near);
            }
            None => {
                drag.side = frames::moved_side(f, mm_x);
                drag.moved = Some((dx / k, drag.side));
            }
        }
        if moved {
            let n = drag.n;
            self.raise(place, n);
        }
    }

    /// The button is let go: what was done to the frame goes to the text.
    fn release(&self, place: &mut Place) -> Option<Chose> {
        let drag = place.drag.take()?;
        let f = self.frames.get(drag.n)?;
        if drag.grip.is_none() && !f.moves_freely() {
            return drag.moved.filter(|_| drag.side != f.align).map(|_| Chose::Sided(drag.n, drag.side));
        }
        let same = drag.size.width == f.width && drag.size.height == f.height;
        let same = same && drag.size.columns.as_ref().is_none_or(|c| *c == f.columns);
        let same = same && drag.size.place == Stretch::of(f).place;
        (!same).then(|| {
            place.keyed = Some((drag.n, drag.size.clone(), self.shown)); // it stays so until the layout has it
            Chose::Stretched(drag.n, drag.size)
        })
    }
}

impl Program<Chose> for Sheet {
    type State = Place;

    fn update(&self, place: &mut Place, event: &Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Action<Chose>> {
        if place.seen != bounds.size() {
            place.seen = bounds.size();
            self.redraw();
        }
        if place.picked.is_some_and(|n| n >= self.frames.len()) {
            place.picked = None;
        }
        if let Event::Keyboard(keyboard::Event::ModifiersChanged(modifiers)) = event {
            let changed = std::mem::replace(&mut place.alt, modifiers.alt()) != modifiers.alt();
            let at = place.pointer.filter(|_| changed && place.drag.is_some())?;
            self.pull(place, bounds, at); // the frame in the hand goes to its guide, or from it, at once
            return Some(Action::request_redraw());
        }
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
            return self.key(place, key, *modifiers);
        }
        if let Event::Window(window::Event::RedrawRequested(now)) = event {
            if let Some(zoom) = self.wanted.take() {
                let middle = Vector::new(bounds.width / 2.0, bounds.height / 2.0);
                self.zoom_to(place, zoom, middle, bounds.size());
                return Some(Action::request_redraw());
            }
            return self.pen.filter(|pen| pen.moves(*now)).map(|_| Action::request_redraw_at(*now + self.step.get()));
        }
        let Event::Mouse(event) = event else { return None };
        match event {
            mouse::Event::WheelScrolled { delta } => {
                let at = cursor.position_in(bounds)?;
                let turns = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * 0.15,
                    mouse::ScrollDelta::Pixels { y, .. } => y * 0.004,
                };
                self.zoom_to(place, place.zoom * turns.exp(), Vector::new(at.x, at.y), bounds.size());
                return Some(Action::publish(Chose::Zoomed).and_capture());
            }
            mouse::Event::ButtonPressed(mouse::Button::Left) if self.choosing => {
                place.from = Some(self.mm(place, bounds, cursor.position_in(bounds)?));
                return Some(Action::capture());
            }
            mouse::Event::CursorMoved { position } if place.from.is_some() => {
                let to = self.mm(place, bounds, *position - Vector::new(bounds.x, bounds.y));
                return Some(Action::publish(Chose::Moved(box_of(place.from?, to))).and_capture());
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) if place.from.is_some() => {
                place.from = None;
                return Some(Action::publish(Chose::Done).and_capture());
            }
            mouse::Event::ButtonPressed(mouse::Button::Left) => {
                let Some(at) = cursor.position_in(bounds) else {
                    // a click elsewhere lets the frame go: its keys are the text's again
                    place.picked = None;
                    return Some(Action::request_redraw());
                };
                return self.press(place, bounds, at, cursor.position()?);
            }
            mouse::Event::CursorMoved { position } => {
                let at = *position - Vector::new(bounds.x, bounds.y);
                let inside = bounds.contains(*position);
                let was = place.pointer.replace(at);
                if !inside {
                    place.pointer = None;
                }
                if place.drag.is_some() {
                    self.pull(place, bounds, at);
                    return Some(Action::request_redraw().and_capture());
                }
                let Some((from, pan)) = place.held else {
                    // the marks on the rulers and the frame under the pointer follow it
                    return (inside || was.is_some()).then(Action::request_redraw);
                };
                place.pan = pan + (*position - from);
            }
            mouse::Event::CursorLeft => {
                place.pointer = None;
                return Some(Action::request_redraw());
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => {
                if place.drag.is_some() {
                    let chose = self.release(place);
                    return Some(chose.map_or_else(Action::request_redraw, Action::publish).and_capture());
                }
                place.held.take()?;
                return Some(Action::capture());
            }
            mouse::Event::ButtonPressed(mouse::Button::Right) => {
                cursor.position_in(bounds)?;
                self.zoom_to(place, 1.0, Vector::ZERO, bounds.size());
                return Some(Action::publish(Chose::Zoomed).and_capture());
            }
            _ => return None,
        }
        self.redraw();
        Some(Action::request_redraw().and_capture())
    }

    fn draw(
        &self,
        place: &Place,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let (k, corner) = self.scale(place, bounds.size());
        let size = bounds.size();
        let mut layers = Vec::with_capacity(self.lots.len() + 5);
        layers.push(self.under.draw(renderer, size, |frame| self.draw_under(frame, k, corner)));
        for (number, (cache, place)) in self.lots.iter().zip(&self.places).enumerate() {
            if let Some(around) = self.around(*place, k, corner, size) {
                layers.push(cache.draw_with_bounds(renderer, around, |frame| self.draw_lot(frame, number, k, corner, size)));
            }
        }
        if let Some(batch) = self.batch_written()
            && let Some(around) = self.around(self.batches[batch], k, corner, size)
        {
            layers.push(self.written.draw_with_bounds(renderer, around, |frame| self.draw_batch(frame, batch, k, corner)));
        }
        if self.dot.is_some() || self.part.is_some() {
            layers.push(self.over.draw(renderer, size, |frame| self.draw_over(frame, k, corner)));
        }
        layers.push(self.rulers.draw(renderer, size, |frame| self.draw_rulers(frame, k, corner)));
        // what follows the pen and the pointer is drawn anew each time: a few lines
        let mut live = Frame::new(renderer, size);
        let software = matches!(renderer, Renderer::Secondary(_));
        self.step.set(STEPS[usize::from(software)]);
        // The packaging test needs to know both that the pen moved and which renderer drew it.
        if self.pen.is_some_and(|pen| pen.moves(Instant::now())) {
            static FIRST_MOVEMENT: std::sync::Once = std::sync::Once::new();
            FIRST_MOVEMENT.call_once(|| {
                if std::env::var_os("VECSCRIBE_TEST_GRAPHICS").is_some() {
                    let renderer = if software { "tiny-skia" } else { "wgpu" };
                    eprintln!("moving pen: {renderer}");
                }
            });
        }
        self.draw_pen(&mut live, Instant::now(), k, corner);
        self.draw_live(&mut live, place, k, corner);
        layers.push(live.into_geometry());
        layers
    }

    fn mouse_interaction(&self, place: &Place, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        let resizing = |grip: Grip| match grip {
            Grip::W | Grip::E => mouse::Interaction::ResizingHorizontally,
            Grip::S => mouse::Interaction::ResizingVertically,
            Grip::Sw => mouse::Interaction::ResizingDiagonallyUp,
            Grip::Se => mouse::Interaction::ResizingDiagonallyDown,
            Grip::Column(_) => mouse::Interaction::ResizingColumn,
        };
        if let Some(drag) = &place.drag {
            return drag.grip.map_or(mouse::Interaction::Grabbing, resizing);
        }
        let over = cursor.position_in(bounds);
        if self.choosing && (place.from.is_some() || over.is_some()) {
            return mouse::Interaction::Crosshair;
        }
        if place.held.is_some() {
            return mouse::Interaction::Grabbing;
        }
        let Some(at) = over else { return mouse::Interaction::default() };
        let (k, corner) = self.scale(place, bounds.size());
        match self.hit(place, at, k, corner) {
            Some((_, Some(grip))) => resizing(grip),
            Some((n, None)) if self.frames[n].moves() => mouse::Interaction::Grab,
            Some(_) => mouse::Interaction::Pointer,
            None => mouse::Interaction::Grab,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(points: &[(f32, f32)]) -> Stroke {
        points.iter().map(|&(x, y)| Mm { x, y }).collect()
    }

    #[test]
    fn a_stroke_is_inside_by_its_middle_as_the_page_tells_it() {
        let b = box_of(Point::new(30.0, 40.0), Point::new(10.0, 20.0));
        assert_eq!(b, [10.0, 20.0, 30.0, 40.0]);
        assert!(is_inside(&stroke(&[(5.0, 25.0), (25.0, 35.0)]), b)); // its middle is in, one end is not
        assert!(!is_inside(&stroke(&[(25.0, 35.0), (45.0, 35.0)]), b)); // its middle is out, one end is in
        assert!(is_inside(&stroke(&[(10.0, 20.0)]), b)); // the edge counts
        assert!(!is_inside(&[], b));
    }

    #[test]
    fn the_ring_glides_to_where_the_pen_is_and_then_rests() {
        let mut sheet = Sheet::new(Look::Light);
        let start = Instant::now();
        let at = |sheet: &Sheet, ms| sheet.pen_at(start + Duration::from_millis(ms)).map(|p| (p.x.round(), p.y.round()));
        let redraw = |sheet: &Sheet, ms| {
            let event = Event::Window(window::Event::RedrawRequested(start + Duration::from_millis(ms)));
            let bounds = Rectangle::new(Point::ORIGIN, Size::new(400.0, 400.0));
            let mut place = Place { seen: bounds.size(), ..Place::default() };
            sheet.update(&mut place, &event, bounds, mouse::Cursor::Unavailable).map(|a| a.into_inner().1)
        };
        assert_eq!((at(&sheet, 0), redraw(&sheet, 0)), (None, None));
        // the first place is known at once, the next ones are gone to
        sheet.set_pen(Some(Mm { x: 10.0, y: 10.0 }), start);
        assert_eq!((at(&sheet, 0), redraw(&sheet, 0)), (Some((10.0, 10.0)), None));
        sheet.set_pen(Some(Mm { x: 70.0, y: 40.0 }), start);
        assert_eq!(
            (at(&sheet, 0), at(&sheet, 300), at(&sheet, 600)),
            (Some((10.0, 10.0)), Some((40.0, 25.0)), Some((70.0, 40.0)))
        );
        let next = start + Duration::from_millis(300) + STEPS[0];
        assert_eq!(redraw(&sheet, 300), Some(window::RedrawRequest::At(next)));
        // told the same again, it goes on; told another place, it goes there from where it is
        sheet.set_pen(Some(Mm { x: 70.0, y: 40.0 }), start + Duration::from_millis(200));
        assert_eq!(at(&sheet, 300), Some((40.0, 25.0)));
        sheet.set_pen(Some(Mm { x: 40.0, y: 85.0 }), start + Duration::from_millis(300));
        assert_eq!(
            (at(&sheet, 300), at(&sheet, 600), at(&sheet, 900)),
            (Some((40.0, 25.0)), Some((40.0, 55.0)), Some((40.0, 85.0)))
        );
        assert_eq!(redraw(&sheet, 901), None, "nothing is drawn again while it rests");
        sheet.set_pen(None, start);
        assert_eq!(at(&sheet, 0), None);
    }

    /// A picture of the sheet, painted by the processor.
    fn painted(sheet: &Sheet, renderer: &mut Renderer, zoom: f32) -> Vec<u8> {
        use iced::advanced::Renderer as _;
        use iced::advanced::graphics::geometry::Renderer as _;
        use iced::advanced::renderer::Headless;
        let bounds = Rectangle::with_size(Size::new(400.0, 400.0));
        let place = Place { seen: bounds.size(), zoom, ..Place::default() };
        renderer.reset(bounds);
        for layer in sheet.draw(&place, renderer, &Theme::Light, bounds, mouse::Cursor::Unavailable) {
            renderer.draw_geometry(layer);
        }
        renderer.screenshot(Size::new(400, 400), 1.0, Color::BLACK)
    }

    fn processor() -> Renderer {
        use iced::advanced::renderer::Headless;
        smol::block_on(Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia"))).expect("tiny-skia")
    }

    #[test]
    fn the_batch_bounds_follow_the_sheet_and_ignore_empty_strokes() {
        let mut sheet = Sheet::new(Look::Light);
        let mut strokes = vec![Stroke::new(); BATCH * LOT + 1];
        strokes[BATCH] = stroke(&[(0.5, 8.0), (11.0, 3.0)]);
        strokes[BATCH * LOT] = stroke(&[(20.0, 7.0)]);
        let show = |sheet: &mut Sheet, strokes| sheet.show((30., 40.), [0., 0., 30., 40.], (5., 0., 0.), strokes);
        show(&mut sheet, strokes);
        assert_eq!(sheet.places, [[0.5, 3.0, 11.0, 8.0], [20.0, 7.0, 20.0, 7.0]]);
        assert!(sheet.around(sheet.batches[0], 2., Vector::ZERO, Size::new(60., 80.)).is_none());
        sheet.pencil_from(Some(BATCH), false);
        assert_eq!(sheet.batches[sheet.batch_written().unwrap()], sheet.places[0]);
        show(&mut sheet, vec![stroke(&[(5., 6.)])]);
        assert_eq!(sheet.batch_written(), None);
        assert_eq!(sheet.batches, [[5., 6., 5., 6.]]);
        show(&mut sheet, vec![]);
        assert!(sheet.places.is_empty() && sheet.batches.is_empty());
    }

    #[test]
    fn skipping_batches_off_screen_does_not_change_the_picture() {
        let mut renderer = processor();
        let mut sheet = Sheet::new(Look::Light);
        let mut strokes = vec![stroke(&[(2., 3.), (7., 9.)]); BATCH];
        strokes.push(stroke(&[(0., 100.), (165., 100.)])); // both ends outside at high zoom
        strokes.push(stroke(&[(83., 102.)]));
        sheet.show((165., 205.), [0., 0., 165., 205.], (5., 0., 0.), strokes);
        let clipped = painted(&sheet, &mut renderer, 12.);
        sheet.batches[0] = sheet.places[0]; // force both batches to be drawn
        sheet.redraw();
        assert!(clipped == painted(&sheet, &mut renderer, 12.));
    }

    #[test]
    fn what_is_kept_looks_as_if_it_was_drawn_anew() {
        let count = BATCH * (LOT + 2);
        let strokes: Vec<Stroke> = (0..count)
            .map(|n| ((n % 40) as f32 * 4.0 + 2.0, (n / 40) as f32 * 8.0 + 2.0))
            .map(|(x, y)| stroke(&[(x, y), (x + 3.0, y + 5.0), (x + 1.0, y + 6.0)]))
            .collect();
        let fresh = || {
            let mut sheet = Sheet::new(Look::Light);
            sheet.show((165.0, 205.0), [0.0, 0.0, 150.0, 205.0], (5.0, 0.0, 2.5), strokes.clone());
            sheet
        };
        let mut renderer = processor();
        let mut kept = fresh();
        let inked = painted(&kept, &mut renderer, 1.0);
        // the pen goes on by a stroke, to the next batch, to the next lot, back, and to the end
        for first in [0, 1, BATCH, BATCH * LOT - 1, BATCH * LOT, BATCH * LOT + 1, 3, count] {
            kept.pencil_from(Some(first), false);
            let mut anew = fresh();
            anew.pencil_from(Some(first), false);
            let (kept, anew) = (painted(&kept, &mut renderer, 1.0), painted(&anew, &mut renderer, 1.0));
            assert!(kept == anew, "{first} strokes written");
            assert_eq!(kept == inked, first == count, "{first} strokes written: the rest is in pencil");
        }
        kept.pencil_from(None, false);
        assert!(painted(&kept, &mut renderer, 1.0) == inked);
        // near, only some of the bands and the lots are on the canvas
        kept.redraw();
        assert!(painted(&kept, &mut renderer, 9.0) != inked);
    }

    #[test]
    fn the_paper_put_together_of_bands_shows_no_seam() {
        let mut renderer = processor();
        for (zoom, grid) in [(1.0, 0.0), (1.37, 0.0), (6.0, 0.0), (1.0, 5.0)] {
            let mut sheet = Sheet::new(Look::Light);
            sheet.show((165.0, 205.0), [0.0, 0.0, 165.0, 205.0], (grid, 0.0, 0.0), Vec::new());
            let picture = painted(&sheet, &mut renderer, zoom);
            let place = Place { zoom, ..Place::default() };
            let (k, corner) = sheet.scale(&place, Size::new(400.0, 400.0));
            // down the middle of a cell there is paper from the top to the bottom, but for the lines that cross it
            let x = (corner.x + 82.5 * k) as usize;
            let seen = (corner.y + 2.0).max(RULER.0 + 1.0) as usize..(corner.y + 205.0 * k - 2.0).min(399.0) as usize;
            let paper: Vec<bool> = seen.map(|y| picture[(y * 400 + x) * 4..][..3] == [0xfe; 3]).collect();
            let hidden = paper.iter().filter(|paper| !**paper).count();
            let lines = if grid > 0.0 { (paper.len() as f32 / (grid * k)).ceil() as usize } else { 0 };
            assert!(hidden <= lines * 2 && (hidden > 0) == (grid > 0.0), "zoom {zoom}: {hidden} of {} not paper", paper.len());
        }
    }

    /// A sheet 100 × 50 mm with a picture 40 × 20 mm at 10, 10 and a table 50 mm wide below it, in a column 80 mm wide, on a canvas that
    /// shows it 4 points a millimetre.
    fn framed() -> (Sheet, Rectangle, Place) {
        let mut sheet = Sheet::new(Look::Light);
        sheet.show((100.0, 50.0), [0.0, 0.0, 100.0, 50.0], (0.0, 0.0, 0.0), Vec::new());
        let picture = Framed {
            kind: vecscribe_layout::ElementKind::Picture,
            sheet: 0,
            x: 10.0,
            y: 10.0,
            width: 40.0,
            height: 20.0,
            align: Align::Left,
            least: 5.0,
            most: 80.0,
            tallest: 40.0,
            columns: Vec::new(),
            scale: 1.0,
            free: false,
            began: false,
            goes_on: false,
            lines: Some(0..1),
        };
        let table = Framed {
            kind: vecscribe_layout::ElementKind::Table,
            y: 35.0,
            width: 50.0,
            height: 10.0,
            columns: vec![20.0, 30.0],
            lines: Some(2..5),
            ..picture.clone()
        };
        sheet.set_frames(vec![picture, table], Some([10.0, 90.0]));
        let (top, left) = RULER;
        let bounds = Rectangle::new(Point::ORIGIN, Size::new(left + 400.0 + 2.0 * ROOM, top + 200.0 + 2.0 * ROOM));
        let place = Place { seen: bounds.size(), ..Place::default() };
        (sheet, bounds, place)
    }

    /// A point of the canvas at millimetres of the sheet.
    fn at(sheet: &Sheet, place: &Place, bounds: Rectangle, x: f32, y: f32) -> Point {
        let (k, corner) = sheet.scale(place, bounds.size());
        Point::new(corner.x + x * k, corner.y + y * k)
    }

    fn mouse(sheet: &Sheet, place: &mut Place, bounds: Rectangle, event: mouse::Event, p: Point) -> Option<Chose> {
        let cursor = mouse::Cursor::Available(p);
        let action = sheet.update(place, &Event::Mouse(event), bounds, cursor)?;
        action.into_inner().0
    }

    fn key(
        sheet: &Sheet,
        place: &mut Place,
        bounds: Rectangle,
        key: keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Option<Chose> {
        let event = keyboard::Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat: false,
        };
        sheet.update(place, &Event::Keyboard(event), bounds, mouse::Cursor::Unavailable)?.into_inner().0
    }

    #[test]
    fn the_sheet_stands_clear_of_the_rulers() {
        let (sheet, bounds, place) = framed();
        let (k, corner) = sheet.scale(&place, bounds.size());
        assert!((k - 4.0).abs() < 1e-4, "{k}");
        let (top, left) = RULER;
        assert!((corner.x - left - ROOM).abs() < 1e-3 && (corner.y - top - ROOM).abs() < 1e-3, "{corner:?}");
        let marks = ruler_marks(100.0, k);
        assert_eq!(marks.len(), 21, "every 5 mm at 4 points a millimetre");
        assert_eq!(marks[1], (5.0, 1, None));
        assert_eq!(marks[2], (10.0, 2, Some(1)));
        assert_eq!(ruler_marks(100.0, 6.0)[1], (1.0, 0, None), "every millimetre nearer");
        let far = ruler_marks(100.0, 1.0);
        let named: Vec<_> = far.iter().filter_map(|m| m.2).collect();
        assert_eq!(named, [0, 5, 10], "far away only some centimetres are named");
        assert_eq!(far[1].0, 10.0, "and only the centimetres are marked");
    }

    #[test]
    fn a_frame_is_chosen_stretched_by_a_grip_and_moved() {
        let (sheet, bounds, mut place) = framed();
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        let release = mouse::Event::ButtonReleased(mouse::Button::Left);
        // a click inside the picture chooses it; letting go without moving changes nothing
        let inside = at(&sheet, &place, bounds, 30.0, 20.0);
        assert_eq!(mouse(&sheet, &mut place, bounds, press, inside), None);
        assert_eq!(place.picked, Some(0));
        assert_eq!(mouse(&sheet, &mut place, bounds, release, inside), None);
        // the grip at its lower right corner, pulled 8 mm to the right, keeps its shape
        let corner = at(&sheet, &place, bounds, 50.0, 30.0);
        let (k, origin) = sheet.scale(&place, bounds.size());
        assert_eq!(sheet.hit(&place, corner, k, origin), Some((0, Some(Grip::Se))));
        place.click = None; // not a double click
        mouse(&sheet, &mut place, bounds, press, corner);
        let to = corner + Vector::new(32.0, 0.0);
        mouse(&sheet, &mut place, bounds, mouse::Event::CursorMoved { position: to }, to);
        let Some(Chose::Stretched(0, size)) = mouse(&sheet, &mut place, bounds, release, to) else { panic!("not stretched") };
        assert_eq!((size.width, size.height), (48.0, 24.0));
        // the table is moved by its body, down as far as the sheet goes
        place.click = None;
        let table = at(&sheet, &place, bounds, 45.0, 40.0);
        mouse(&sheet, &mut place, bounds, press, table);
        assert_eq!(place.picked, Some(1));
        let to = table + Vector::new(100.0, 40.0);
        mouse(&sheet, &mut place, bounds, mouse::Event::CursorMoved { position: to }, to);
        let Some(Chose::Stretched(1, size)) = mouse(&sheet, &mut place, bounds, release, to) else { panic!("not moved") };
        assert_eq!((size.width, size.place), (50.0, Some((35.0, 40.0))));
        // a press on the empty sheet lets it go and holds the sheet instead
        place.click = None;
        let empty = at(&sheet, &place, bounds, 90.0, 5.0);
        mouse(&sheet, &mut place, bounds, press, empty);
        assert_eq!(place.picked, None);
        assert!(place.held.is_some());
    }

    #[test]
    fn a_picture_is_dragged_anywhere_on_the_sheet() {
        let (mut sheet, bounds, mut place) = framed();
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        let release = mouse::Event::ButtonReleased(mouse::Button::Left);
        let drag = |sheet: &Sheet, place: &mut Place, by: Vector| {
            place.click = None;
            let from = at(sheet, place, bounds, 30.0, 20.0);
            mouse(sheet, place, bounds, press, from);
            let to = from + by;
            mouse(sheet, place, bounds, mouse::Event::CursorMoved { position: to }, to);
            let clings = place.drag.as_ref().map(|d| d.clings);
            (mouse(sheet, place, bounds, release, to), clings)
        };
        // a hand that shakes does not take it out of the text
        assert_eq!(drag(&sheet, &mut place, Vector::new(5.0, 3.0)).0, None);
        // 33 mm to the right and 5 mm down, 4 points a millimetre
        let (Some(Chose::Stretched(0, size)), clings) = drag(&sheet, &mut place, Vector::new(133.0, 21.0)) else {
            panic!("not moved")
        };
        assert_eq!((size.width, size.height, size.place), (40.0, 20.0, Some((43.0, 15.0))));
        assert_eq!(clings, Some([None, Some(25.0)]), "its middle is on the middle of the sheet");
        // with Alt it stands where the hand put it; pressed on the way, the key works at once
        let from = at(&sheet, &place, bounds, 30.0, 20.0);
        let to = from + Vector::new(133.0, 17.0);
        (place.click, place.keyed) = (None, None);
        mouse(&sheet, &mut place, bounds, press, from);
        mouse(&sheet, &mut place, bounds, mouse::Event::CursorMoved { position: to }, to);
        let held = |place: &Place| place.drag.as_ref().and_then(|d| d.size.place);
        assert_eq!(held(&place), Some((43.0, 15.0)));
        for (keys, y) in [(keyboard::Modifiers::ALT, 14.0), (keyboard::Modifiers::empty(), 15.0)] {
            let changed = Event::Keyboard(keyboard::Event::ModifiersChanged(keys));
            assert!(sheet.update(&mut place, &changed, bounds, mouse::Cursor::Available(to)).is_some());
            assert_eq!(held(&place), Some((43.0, y)));
        }
        assert!(mouse(&sheet, &mut place, bounds, release, to).is_some());
        // until the layout has it the frame stands there, with its strokes
        let (k, origin) = sheet.scale(&place, bounds.size());
        let (there, _) = sheet.frame_rect(&place, 0, k, origin).expect("its frame");
        assert_eq!(there.position(), at(&sheet, &place, bounds, 43.0, 15.0));
        assert!(place.raised.as_ref().is_some_and(|r| r.n == 0));
        // never off the sheet; one that is free already follows the hand at once
        let mut free = sheet.frames.clone();
        free[0].free = true;
        sheet.set_frames(free, None);
        let (Some(Chose::Stretched(0, size)), _) = drag(&sheet, &mut place, Vector::new(-4000.0, 4000.0)) else { panic!() };
        assert_eq!(size.place, Some((0.0, 20.0)), "there is room for its caption");
        sheet.set_frames(sheet.frames.clone(), None);
        let (Some(Chose::Stretched(0, size)), _) = drag(&sheet, &mut place, Vector::new(5.0, 0.0)) else { panic!() };
        assert_eq!(size.place, Some((11.0, 10.0)));
    }

    #[test]
    fn a_table_is_dragged_anywhere_on_the_sheet() {
        let (sheet, bounds, mut place) = framed();
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        let release = mouse::Event::ButtonReleased(mouse::Button::Left);
        // in a cell: between two columns the hand would take their border
        let from = at(&sheet, &place, bounds, 45.0, 40.0);
        let drag = |place: &mut Place, by: Vector| {
            place.click = None;
            mouse(&sheet, place, bounds, press, from);
            let to = from + by;
            mouse(&sheet, place, bounds, mouse::Event::CursorMoved { position: to }, to);
            let clings = place.drag.as_ref().map(|d| d.clings);
            (mouse(&sheet, place, bounds, release, to), clings)
        };
        assert_eq!(drag(&mut place, Vector::new(3.0, 5.0)).0, None, "a hand that shakes leaves it in the text");
        // 16 mm to the right and 14 mm up: a little beside the middle of the sheet, to which it clings
        let (Some(Chose::Stretched(1, size)), clings) = drag(&mut place, Vector::new(64.0, -56.0)) else { panic!("not moved") };
        assert_eq!((size.width, size.place, clings), (50.0, Some((25.0, 20.0)), Some([Some(50.0), Some(25.0)])));
    }

    #[test]
    fn the_picture_in_the_hand_is_drawn_with_few_points() {
        let (mut sheet, _, mut place) = framed();
        let hatch = |n: usize| (0..n).map(|i| stroke(&[(12.0, 12.0 + 0.001 * i as f32), (40.0, 12.0)])).collect::<Vec<_>>();
        // a scribble all over the picture: none of its points is near the line of the others
        let scribble: Vec<(f32, f32)> =
            (0..90_000).map(|i| (12.0 + 27.0 * (i as f32 * 0.618).fract(), 12.0 + 15.0 * (i as f32 * 0.755).fract())).collect();
        for strokes in [hatch(30_000), vec![stroke(&scribble), stroke(&[(80.0, 40.0), (81.0, 40.0)])]] {
            let frames = sheet.frames.clone();
            sheet.show((100.0, 50.0), [0.0, 0.0, 100.0, 50.0], (0.0, 0.0, 0.0), strokes);
            sheet.set_frames(frames, None);
            sheet.raise(&mut place, 0);
            let raised = place.raised.as_ref().expect("its strokes");
            let points: usize = raised.strokes.iter().map(Vec::len).sum();
            assert!((RAISED / 2..=RAISED + 2).contains(&points), "{points}");
            assert!(raised.strokes.iter().flatten().all(|p| p.x < 50.0), "only what is in the frame");
        }
        // a line of many points keeps its shape, and none of the strokes beside it is lost
        let round = |i: usize| (30.0 + 8.0 * (i as f32 * 0.001).cos(), 20.0 + 8.0 * (i as f32 * 0.001).sin());
        let circle: Vec<(f32, f32)> = (0..=6284).map(round).collect();
        let frames = sheet.frames.clone();
        let strokes = vec![stroke(&circle), stroke(&circle), stroke(&[(28.0, 18.0), (28.5, 18.0)])];
        sheet.show((100.0, 50.0), [0.0, 0.0, 100.0, 50.0], (0.0, 0.0, 0.0), strokes);
        sheet.set_frames(frames, None);
        sheet.raise(&mut place, 0);
        let raised = &place.raised.as_ref().expect("its strokes").strokes;
        assert_eq!(raised.len(), 3);
        assert!(raised[0].len() > 15 && raised[0].len() < 400, "{}", raised[0].len());
        assert!(raised[0].iter().all(|p| ((p.x - 30.0).hypot(p.y - 20.0) - 8.0).abs() < 0.01));
    }

    #[test]
    fn a_double_click_opens_a_frame_or_finds_a_word() {
        let (sheet, bounds, mut place) = framed();
        let press = mouse::Event::ButtonPressed(mouse::Button::Left);
        let inside = at(&sheet, &place, bounds, 30.0, 20.0);
        mouse(&sheet, &mut place, bounds, press, inside);
        assert_eq!(mouse(&sheet, &mut place, bounds, press, inside), Some(Chose::Open(0)));
        place.click = None;
        let word = at(&sheet, &place, bounds, 70.0, 5.0);
        mouse(&sheet, &mut place, bounds, press, word);
        let Some(Chose::Word(x, y)) = mouse(&sheet, &mut place, bounds, press, word) else { panic!("no word") };
        assert!((x - 70.0).abs() < 1e-3 && (y - 5.0).abs() < 1e-3, "{x} {y}");
    }

    #[test]
    fn the_keys_stretch_take_away_and_let_go_of_a_chosen_frame() {
        let (sheet, bounds, mut place) = framed();
        let none = keyboard::Modifiers::default();
        let arrow = |k| keyboard::Key::Named(k);
        // nothing is chosen: the keys are the text's
        assert_eq!(key(&sheet, &mut place, bounds, arrow(Named::ArrowRight), none), None);
        place.picked = Some(0);
        let Some(Chose::Keyed(0, size)) = key(&sheet, &mut place, bounds, arrow(Named::ArrowRight), keyboard::Modifiers::SHIFT)
        else {
            panic!("not stretched")
        };
        assert_eq!((size.width, size.height), (45.0, 22.5));
        // they go on from the size they gave, and down grows a picture too
        let Some(Chose::Keyed(0, size)) = key(&sheet, &mut place, bounds, arrow(Named::ArrowDown), none) else { panic!() };
        assert_eq!(size.width, 46.0);
        // with Alt they move it, and it keeps the size they gave
        let alt = keyboard::Modifiers::ALT;
        let Some(Chose::Keyed(0, size)) = key(&sheet, &mut place, bounds, arrow(Named::ArrowDown), alt) else { panic!() };
        assert_eq!((size.width, size.place), (46.0, Some((10.0, 11.0))));
        let Some(Chose::Keyed(0, size)) = key(&sheet, &mut place, bounds, arrow(Named::ArrowRight), none) else { panic!() };
        assert_eq!((size.width, size.place), (47.0, Some((10.0, 11.0))));
        // a table is only made wider, and moved like the picture
        place.picked = Some(1);
        let Some(Chose::Keyed(1, size)) = key(&sheet, &mut place, bounds, arrow(Named::ArrowRight), alt) else { panic!() };
        assert_eq!((size.width, size.place), (50.0, Some((11.0, 35.0))));
        assert_eq!(key(&sheet, &mut place, bounds, arrow(Named::ArrowDown), none), None);
        assert_eq!(key(&sheet, &mut place, bounds, arrow(Named::Delete), none), Some(Chose::Remove(1)));
        assert_eq!(place.picked, None);
        place.picked = Some(0);
        assert_eq!(key(&sheet, &mut place, bounds, arrow(Named::Enter), none), Some(Chose::Open(0)));
        assert_eq!(key(&sheet, &mut place, bounds, arrow(Named::Escape), none), Some(Chose::Unpicked));
        assert_eq!(place.picked, None);
    }
}
