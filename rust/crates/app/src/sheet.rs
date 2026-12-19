//! The sheet on its mat, as the page draws it: paper, its grid, grey where the carriage does not get to, the strokes in
//! ink, or those still to be written in pencil with a red dot where the pen goes on; a part of the sheet in a dashed
//! box, the rest in pencil. Drawn once and kept, so that a slow computer has little to do.
//!
//! Rulers along its edges, and what stands on it in a frame of its own (`web/stretch.js`): stretched by its grips,
//! moved to a side, opened with a double click or Enter, taken away with Delete.

use iced::keyboard::{self, key::Named};
use iced::widget::canvas::{self, Action, Cache, Event, Frame, Geometry, Path, Program, Stroke as Pencil, Text};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme, Vector, alignment, color, mouse};
use vecscribe_text::model::Align;

use crate::frames::{self, Frame as Framed, Grip, Size as Stretch};
use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::work::{Mm, Stroke};

/// Room around the sheet, in points of the window.
const ROOM: f32 = 28.0;
const ZOOM: std::ops::RangeInclusive<f32> = 0.5..=12.0;
/// So many strokes are drawn together and kept: where nothing changes, nothing is drawn again.
const BATCH: usize = 48;
/// The ink of the page: 0.4 mm.
const NIB: f32 = 0.4;
/// The red dot: 1.1 mm.
const DOT: f32 = 1.1;
/// The dashes of the box around a part: mm.
const DASHES: [f32; 2] = [1.6, 1.2];

/// The rulers: as high along the top and as wide along the left, in points.
const RULER: (f32, f32) = (22.0, 24.0);
/// A frame as the page draws it: the outline of the chosen one, of one under the pointer, the grips.
const CHOSEN: Color = color!(0x1d46c4);
const HOVERED: Color = color!(0x5b78d8);
/// How far from its middle a grip is taken hold of, in points.
const GRIP_REACH: f32 = 12.0;
/// A press that moves less than this is a click, in points.
const STILL: f32 = 3.0;

/// What the person does on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub enum Chose {
    /// The box of a part so far: left, top, right, bottom in mm.
    Moved([f32; 4]),
    /// The button was let go.
    Done,
    /// The frame of this number was stretched to a size.
    Stretched(usize, Stretch),
    /// The frame was moved to a side.
    Sided(usize, Align),
    /// The frame was stretched by the keys: the size stands until they rest.
    Keyed(usize, Stretch),
    /// The frame is opened: in its dialog, or its lines in the text.
    Open(usize),
    Remove(usize),
    /// The frame was let go: a size the keys gave it and that is not in the text yet is forgotten.
    Unpicked,
    /// Cmd+Z on a frame: the text takes back its last change, or with Shift does it again.
    Undo {
        again: bool,
    },
    /// A double click away from the frames, in mm of the sheet: the word there is shown in the text.
    Word(f32, f32),
}

/// A frame being stretched or moved.
#[derive(Debug, Clone)]
struct Drag {
    n: usize,
    /// None: the frame is moved to a side.
    grip: Option<Grip>,
    /// Where the button went down, in points of the canvas.
    from: Point,
    size: Stretch,
    side: Align,
    /// How far the frame was moved, mm, and the side it is nearer to then; none while it was hardly moved.
    moved: Option<(f32, Align)>,
}

/// Left, top, right, bottom of two corners.
fn box_of(a: Point, b: Point) -> [f32; 4] {
    [a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y)]
}

/// Whether the middle of a stroke is in the box, as the page tells it.
pub fn is_inside(stroke: &[Mm], [x0, y0, x1, y1]: [f32; 4]) -> bool {
    let Some(first) = stroke.first() else { return false };
    let (mut lo, mut hi) = (*first, *first);
    for p in stroke {
        (lo.x, lo.y, hi.x, hi.y) = (lo.x.min(p.x), lo.y.min(p.y), hi.x.max(p.x), hi.y.max(p.y));
    }
    let (x, y) = ((lo.x + hi.x) / 2.0, (lo.y + hi.y) / 2.0);
    x >= x0 && x <= x1 && y >= y0 && y <= y1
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
    /// The strokes from this one on are in pencil.
    pencil_from: Option<usize>,
    /// Where the pen goes on.
    dot: Option<Mm>,
    /// A part of the sheet: the strokes outside it in pencil.
    part: Option<[f32; 4]>,
    /// A left drag draws the box of a part instead of moving the sheet.
    pub choosing: bool,
    /// What can be stretched on this sheet.
    frames: Vec<Framed>,
    /// So many times frames were shown: a size chosen by the keys holds until the next ones come.
    shown: u64,
    /// For the names on the frames.
    pub lang: Lang,
    under: Cache,
    batches: Vec<Cache>,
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
            pencil_from: None,
            dot: None,
            part: None,
            choosing: false,
            frames: Vec::new(),
            shown: 0,
            lang: Lang::default(),
            under: Cache::new(),
            batches: Vec::new(),
            over: Cache::new(),
            rulers: Cache::new(),
        }
    }

    /// What can be stretched on the sheet on screen; none while a part is chosen or the pen is followed.
    pub fn set_frames(&mut self, frames: Vec<Framed>) {
        self.frames = frames;
        self.shown += 1;
    }

    /// A frame of the sheet on screen.
    pub fn frame(&self, n: usize) -> Option<&Framed> {
        self.frames.get(n)
    }

    /// A sheet of this size with these strokes.
    pub fn show(&mut self, (width, height): (f32, f32), reach: [f32; 4], grid: (f32, f32, f32), strokes: Vec<Stroke>) {
        (self.width, self.height, self.reach, self.grid) = (width, height, reach, grid);
        self.batches.resize_with(strokes.len().div_ceil(BATCH), Cache::new);
        self.strokes = strokes;
        (self.pencil_from, self.dot, self.part) = (None, None, None);
        self.set_frames(Vec::new());
        self.redraw();
    }

    /// The box of a part; none: the whole sheet.
    pub fn set_part(&mut self, part: Option<[f32; 4]>) {
        if part != self.part {
            self.part = part;
            self.batches.iter().for_each(Cache::clear);
            self.over.clear();
        }
    }

    /// The strokes from `first` on in pencil, with a red dot at its start if asked; none: all in ink.
    pub fn pencil_from(&mut self, first: Option<usize>, dot: bool) {
        let dot = first.filter(|_| dot).and_then(|n| self.strokes.get(n)).and_then(|s| s.first()).copied();
        if first == self.pencil_from && dot == self.dot {
            return;
        }
        // only the strokes between the old border and the new one change
        let changed = match (self.pencil_from, first) {
            (Some(a), Some(b)) => a.min(b)..a.max(b),
            _ => 0..usize::MAX,
        };
        for (n, cache) in self.batches.iter().enumerate() {
            if n * BATCH < changed.end && changed.start < (n + 1) * BATCH {
                cache.clear();
            }
        }
        self.pencil_from = first;
        self.dot = dot;
        self.over.clear();
    }

    /// Forgets every picture that was kept.
    pub fn redraw(&self) {
        self.under.clear();
        self.batches.iter().for_each(Cache::clear);
        self.over.clear();
        self.rulers.clear();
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

    fn draw_under(&self, frame: &mut Frame, k: f32, corner: Vector) {
        let (thin, bold) = self.look.mat_lines();
        frame.fill_rectangle(Point::ORIGIN, frame.size(), self.look.mat());
        let (width, height) = (frame.width(), frame.height());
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
        let paper = Size::new(self.width * k, self.height * k);
        let at = Point::ORIGIN + corner;
        for (grow, dark) in [(7.0, 0.03), (4.0, 0.05), (2.0, 0.07)] {
            let shade = Path::rounded_rectangle(at + Vector::new(-grow / 2.0, grow), paper + Size::new(grow, 0.0), 4.0.into());
            frame.fill(&shade, iced::color!(0x0a281e, dark));
        }
        frame.fill(&Path::rectangle(at, paper), look::PAPER);
        let mm = |x: f32, y: f32| at + Vector::new(x * k, y * k);
        let (cell, gx, gy) = self.grid;
        if cell > 0.0 {
            // as the page: from the first lines of the grid, every cell
            let cells = Path::new(|b| {
                let mut x = gx % cell;
                while x <= self.width {
                    b.move_to(mm(x, 0.0));
                    b.line_to(mm(x, self.height));
                    x += cell;
                }
                let mut y = gy % cell;
                while y <= self.height {
                    b.move_to(mm(0.0, y));
                    b.line_to(mm(self.width, y));
                    y += cell;
                }
            });
            frame.stroke(&cells, Pencil::default().with_color(look::GRID).with_width((0.15 * k).max(0.6)));
        }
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

    fn draw_batch(&self, frame: &mut Frame, number: usize, k: f32, corner: Vector) {
        let batch = self.strokes.chunks(BATCH).nth(number).unwrap_or_default();
        let at = |p: &Mm| Point::new(p.x * k, p.y * k) + corner;
        let inked = |n: usize, stroke: &Stroke| {
            self.pencil_from.is_none_or(|first| number * BATCH + n < first) && self.part.is_none_or(|b| is_inside(stroke, b))
        };
        let (ink, pencil): (Vec<_>, Vec<_>) = batch.iter().enumerate().partition(|(n, s)| inked(*n, s));
        // the pencil under the ink, as the page draws them
        for (strokes, colour) in [(pencil, look::PENCIL), (ink, look::INK)] {
            if strokes.is_empty() {
                continue;
            }
            let path = Path::new(|b| {
                for (_, stroke) in &strokes {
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
        let size = drag.filter(|d| d.grip.is_some()).map(|d| d.size.clone()).or(keyed).unwrap_or_else(|| Stretch::of(f));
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

    /// What the tag over a frame says: its size, or the side it goes to.
    fn tag(&self, f: &Framed, size: &Stretch, side: Option<Align>) -> String {
        let lang = self.lang;
        if let Some(side) = side {
            return lang.t(match side {
                Align::Left => "alignLeft",
                Align::Center => "alignCenter",
                Align::Right => "alignRight",
            });
        }
        let whole = |v: f64| format!("{}", (v + 0.5).floor());
        let key = if f.only_wide() { "stretchWide" } else { "stretchSize" };
        lang.tf(key, &[("name", lang.t(&f.name_key())), ("w", whole(size.width)), ("h", whole(size.height))])
    }

    /// The frames under the pointer and the chosen one, with their grips; the pointer on the rulers.
    fn draw_live(&self, frame: &mut Frame, place: &Place, k: f32, corner: Vector) {
        let hovered = place.pointer.filter(|_| place.drag.is_none()).and_then(|p| self.hit(place, p, k, corner)).map(|(n, _)| n);
        for (n, f) in self.frames.iter().enumerate() {
            let dragged = place.drag.as_ref().filter(|d| d.n == n);
            let chosen = place.picked == Some(n) || dragged.is_some();
            if !chosen && hovered != Some(n) {
                continue;
            }
            let Some((r, size)) = self.frame_rect(place, n, k, corner) else { continue };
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
                let label = self.tag(f, &size, dragged.and_then(|d| d.moved).map(|(_, side)| side));
                let width = label.chars().count() as f32 * 7.0 + 18.0;
                let top = Point::new(r.center_x() - width / 2.0, r.y - 32.0);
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
        if let Some(p) = place.pointer {
            let (top, left) = RULER;
            let mark = Pencil::default().with_color(look::NEXT).with_width(1.0);
            if p.x > left {
                frame.stroke(&Path::line(Point::new(p.x, top - 12.0), Point::new(p.x, top)), mark);
            }
            if p.y > top {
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
    /// A key while a frame is chosen: Escape lets it go, Delete takes it away, Enter opens it, the arrows stretch it.
    fn key(&self, place: &mut Place, key: &keyboard::Key, modifiers: keyboard::Modifiers) -> Option<Action<Chose>> {
        let n = place.picked?;
        let f = self.frames.get(n)?;
        if modifiers.command() && key.as_ref() == keyboard::Key::Character("z") {
            // the text has the undo; a photo is not in the text
            let undo = f.kind != vecscribe_layout::ElementKind::Photo;
            return undo.then(|| Action::publish(Chose::Undo { again: modifiers.shift() }).and_capture());
        }
        let keyboard::Key::Named(key) = key else { return None };
        let step = match key {
            Named::Escape => {
                if place.drag.take().is_some() {
                    return Some(Action::request_redraw().and_capture());
                }
                (place.picked, place.keyed) = (None, None);
                return Some(Action::publish(Chose::Unpicked).and_capture());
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
        if modifiers.command() || modifiers.alt() || f.only_wide() && step.1 != 0.0 {
            return None;
        }
        let by = if modifiers.shift() { 5.0 } else { 1.0 };
        let now = place.keyed.as_ref().filter(|(m, _, shown)| *m == n && *shown == self.shown).map(|(_, size, _)| size.clone());
        let now = now.unwrap_or_else(|| Stretch::of(f));
        let from = Framed { width: now.width, height: now.height, align: Align::Left, ..f.clone() };
        let wide = if from.keeps_shape() && step.0 == 0.0 { step.1 } else { step.0 };
        let grip = if wide != 0.0 { Grip::E } else { Grip::S };
        let size = frames::stretched_size(&from, grip, by * wide, by * step.1);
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
                    place.drag = Some(Drag { n, grip, from: at, size, side: f.align, moved: None });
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
        let moved = dx.hypot(dy) > STILL;
        let (mm_x, mm_y) = (f64::from(dx / k), f64::from(dy / k));
        match drag.grip {
            Some(grip) => drag.size = if moved { frames::stretched_size(f, grip, mm_x, mm_y) } else { Stretch::of(f) },
            None if moved => {
                drag.side = frames::moved_side(f, mm_x);
                drag.moved = Some((dx / k, drag.side));
            }
            None => {}
        }
    }

    /// The button is let go: what was done to the frame goes to the text.
    fn release(&self, place: &mut Place) -> Option<Chose> {
        let drag = place.drag.take()?;
        let f = self.frames.get(drag.n)?;
        match drag.grip {
            Some(_) => {
                let same = drag.size.width == f.width && drag.size.height == f.height;
                let same = same && drag.size.columns.as_ref().is_none_or(|c| *c == f.columns);
                (!same).then(|| {
                    place.keyed = Some((drag.n, drag.size.clone(), self.shown)); // it stays so until the layout has it
                    Chose::Stretched(drag.n, drag.size)
                })
            }
            None => drag.moved.filter(|_| drag.side != f.align).map(|_| Chose::Sided(drag.n, drag.side)),
        }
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
        if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
            return self.key(place, key, *modifiers);
        }
        let Event::Mouse(event) = event else { return None };
        match event {
            mouse::Event::WheelScrolled { delta } => {
                let at = cursor.position_in(bounds)?;
                let turns = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * 0.15,
                    mouse::ScrollDelta::Pixels { y, .. } => y * 0.004,
                };
                let (before, corner) = self.scale(place, bounds.size());
                place.zoom = (place.zoom * turns.exp()).clamp(*ZOOM.start(), *ZOOM.end());
                let (after, moved) = self.scale(place, bounds.size());
                // what is under the cursor stays there
                let under = (Vector::new(at.x, at.y) - corner) * (after / before);
                place.pan += Vector::new(at.x, at.y) - under - moved;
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
                place.zoom = 1.0;
                place.pan = Vector::ZERO;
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
        let mut layers = Vec::with_capacity(self.batches.len() + 4);
        layers.push(self.under.draw(renderer, size, |frame| self.draw_under(frame, k, corner)));
        for (number, cache) in self.batches.iter().enumerate() {
            layers.push(cache.draw(renderer, size, |frame| self.draw_batch(frame, number, k, corner)));
        }
        if self.dot.is_some() || self.part.is_some() {
            layers.push(self.over.draw(renderer, size, |frame| self.draw_over(frame, k, corner)));
        }
        layers.push(self.rulers.draw(renderer, size, |frame| self.draw_rulers(frame, k, corner)));
        // what follows the pointer is drawn anew each time: a few lines
        let mut live = Frame::new(renderer, size);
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
        sheet.set_frames(vec![picture, table]);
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
        // the table is moved to the right by its body
        place.click = None;
        let table = at(&sheet, &place, bounds, 45.0, 40.0);
        mouse(&sheet, &mut place, bounds, press, table);
        assert_eq!(place.picked, Some(1));
        let to = table + Vector::new(100.0, 0.0);
        mouse(&sheet, &mut place, bounds, mouse::Event::CursorMoved { position: to }, to);
        assert_eq!(mouse(&sheet, &mut place, bounds, release, to), Some(Chose::Sided(1, Align::Right)));
        // a press on the empty sheet lets it go and holds the sheet instead
        place.click = None;
        let empty = at(&sheet, &place, bounds, 90.0, 5.0);
        mouse(&sheet, &mut place, bounds, press, empty);
        assert_eq!(place.picked, None);
        assert!(place.held.is_some());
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
        // a table is only made wider
        place.picked = Some(1);
        assert_eq!(key(&sheet, &mut place, bounds, arrow(Named::ArrowDown), none), None);
        assert_eq!(key(&sheet, &mut place, bounds, arrow(Named::Delete), none), Some(Chose::Remove(1)));
        assert_eq!(place.picked, None);
        place.picked = Some(0);
        let z = keyboard::Key::Character("z".into());
        assert_eq!(key(&sheet, &mut place, bounds, z, keyboard::Modifiers::COMMAND), Some(Chose::Undo { again: false }));
        assert_eq!(key(&sheet, &mut place, bounds, arrow(Named::Enter), none), Some(Chose::Open(0)));
        assert_eq!(key(&sheet, &mut place, bounds, arrow(Named::Escape), none), Some(Chose::Unpicked));
        assert_eq!(place.picked, None);
    }
}
