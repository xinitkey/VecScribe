//! A formula -> strokes: fraction bars, roots with a roof, limits, matrices.
//!
//! Everything is measured in heights of a small letter, with the baseline at y = 0 and up negative. Letters tremble and
//! lean like those of the text, the bars and brackets stay straight.

use std::f64::consts::PI;
use std::rc::Rc;

use vecscribe_fonts::{kern, subscript, superscript, written_out};
use vecscribe_geometry::Point;
use vecscribe_parts::random::PythonRandom;
use vecscribe_text::formula::{Arrow, Big, Fence, Frac, FracSize, Grid, Limits, Mark, MarkKind, Node, Root, Row, Sym, SymKind};
use vecscribe_text::model::Align;
use vecscribe_text::{is_alnum, is_space};

use crate::alive::{Alive, fitted};
use crate::face::{Face, Shape};
use crate::hand::Bend;
use crate::python::{cos_sin, largest, max, min, smallest, sum};

/// Bars and big signs are centred here.
const AXIS: f64 = 0.5;
/// Scripts and limits.
const SMALL: f64 = 0.62;
/// Nothing is written smaller.
const LEAST: f64 = 0.45;
/// A fraction in a line of text.
const INLINE: f64 = 0.8;

/// The strokes of one letter or line.
pub(crate) type Strokes = Vec<Vec<Point>>;

/// What stands at the sides of a part, and so the room around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Class {
    #[default]
    Ord,
    Rel,
    Bin,
    Punct,
    Open,
    Close,
    Func,
    Inner,
    Fence,
    Big,
    Gap,
}

impl Class {
    /// A sign of "+" cannot join to what stands before it.
    fn needs_left(before: Option<Self>) -> bool {
        matches!(before, None | Some(Self::Rel | Self::Bin | Self::Open | Self::Punct | Self::Func | Self::Big))
    }

    fn space(self) -> f64 {
        match self {
            Self::Rel => 0.45,
            Self::Bin => 0.32,
            _ => 0.0,
        }
    }
}

/// A part of a formula.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct FormulaBox {
    pub(crate) width: f64,
    /// Above the baseline.
    pub(crate) up: f64,
    /// Below it.
    pub(crate) down: f64,
    /// One for every letter and line.
    pub(crate) marks: Vec<Strokes>,
    pub(crate) class: Class,
}

impl FormulaBox {
    fn of(class: Class) -> Self {
        Self { class, ..Self::default() }
    }

    /// Adds another one at dx, with its baseline at dy.
    fn put(&mut self, other: &Self, dx: f64, dy: f64) {
        let moved = other
            .marks
            .iter()
            .map(|mark| mark.iter().map(|s| s.iter().map(|p| Point::new(p.x + dx, p.y + dy)).collect()).collect());
        self.marks.extend(moved);
        self.width = max(self.width, dx + other.width);
        self.up = max(self.up, other.up - dy);
        self.down = max(self.down, other.down + dy);
    }

    fn line(&mut self, points: Vec<Point>) {
        let ys = || points.iter().map(|p| p.y);
        if let (Some(top), Some(bottom)) = (smallest(ys()), largest(ys())) {
            self.up = max(self.up, -top);
            self.down = max(self.down, bottom);
        }
        self.marks.push(vec![points]);
    }

    pub(crate) fn scaled(&self, k: f64) -> Self {
        let marks =
            self.marks.iter().map(|mark| mark.iter().map(|s| s.iter().map(|p| Point::new(p.x * k, p.y * k)).collect()).collect());
        Self { width: self.width * k, up: self.up * k, down: self.down * k, marks: marks.collect(), class: self.class }
    }

    fn has_room(&self) -> bool {
        !self.marks.is_empty() || self.width != 0.0
    }
}

/// How the letters of formulas are written.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FormulaStyle {
    pub(crate) letter_gap: f64,
    pub(crate) word_gap: f64,
    pub(crate) jitter: f64,
    /// The tangent of the slant.
    pub(crate) lean: f64,
    pub(crate) variety: f64,
}

/// Writes formulas with the letters and the chance of the text around them.
pub(crate) struct FormulaWriter<'a> {
    pub(crate) face: &'a mut Face,
    pub(crate) random: &'a mut PythonRandom,
    pub(crate) alive: &'a mut Alive,
    pub(crate) style: FormulaStyle,
}

fn point(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

impl FormulaWriter<'_> {
    /// The formula, cut where a line may end: after a relation or an operation.
    pub(crate) fn pieces(&mut self, tree: &Row, display: bool, room: f64) -> Vec<FormulaBox> {
        let size = 1.0;
        let mut boxes = self.cut(&tree.items, size, display);
        if boxes.iter().any(|b| b.width > room) {
            // open the brackets
            boxes = self.cut(&opened(&tree.items), size, display);
        }
        boxes.into_iter().map(|b| if b.width <= room { b } else { b.scaled(room / b.width) }).collect()
    }

    fn cut(&mut self, items: &[Node], size: f64, display: bool) -> Vec<FormulaBox> {
        let boxes: Vec<FormulaBox> = items.iter().map(|item| self.node(Some(item), size, display)).collect();
        let boxes = classes(boxes);
        let mut out = Vec::new();
        let mut current = FormulaBox::default();
        let mut before: Option<usize> = None;
        for (i, b) in boxes.iter().enumerate() {
            let gap = before.map_or(0.0, |k| self.gap(&boxes[k], b, size));
            current.put(b, current.width + gap, 0.0);
            let after = boxes.get(i + 1);
            before = Some(i);
            if let Some(after) = after
                && matches!(b.class, Class::Rel | Class::Bin | Class::Punct)
            {
                current.width += self.gap(b, after, size);
                out.push(std::mem::take(&mut current));
                before = None;
            }
        }
        if current.has_room() {
            out.push(current);
        }
        out
    }

    // -- rows --------------------------------------------------------------------------- //
    fn row(&mut self, items: &[Node], size: f64, display: bool) -> FormulaBox {
        let boxes: Vec<FormulaBox> = items.iter().map(|item| self.node(Some(item), size, display)).collect();
        let boxes = classes(boxes);
        let mut out = FormulaBox::default();
        for (i, b) in boxes.iter().enumerate() {
            let gap = if i > 0 { self.gap(&boxes[i - 1], b, size) } else { 0.0 };
            out.put(b, out.width + gap, 0.0);
        }
        out
    }

    fn gap(&self, a: &FormulaBox, b: &FormulaBox, size: f64) -> f64 {
        let (a, b) = (a.class, b.class);
        if a == Class::Gap || b == Class::Gap {
            return 0.0;
        }
        let near = 0.6 * self.style.letter_gap * size;
        let tight = size < 0.75;
        if a == Class::Open || b == Class::Close || b == Class::Punct {
            return near;
        }
        if a == Class::Punct {
            return near + 0.35 * size;
        }
        if a == Class::Rel && b == Class::Rel {
            return near;
        }
        let space = max(a.space(), b.space());
        if space != 0.0 {
            return near + (if tight { 0.25 } else { 1.0 }) * space * size;
        }
        if matches!(a, Class::Func | Class::Big) || matches!(b, Class::Func | Class::Big) {
            return near + if matches!(b, Class::Open | Class::Fence) { 0.0 } else { 0.3 * size };
        }
        if a == Class::Inner || b == Class::Inner {
            return near + 0.12 * size;
        }
        near
    }

    // -- nodes --------------------------------------------------------------------------- //
    fn node(&mut self, node: Option<&Node>, size: f64, display: bool) -> FormulaBox {
        let size = max(size, LEAST);
        let Some(node) = node else { return FormulaBox::default() };
        match node {
            Node::Row(row) => self.row(&row.items, size, display),
            Node::Sym(sym) => self.sym(sym, size),
            Node::Frac(frac) => self.frac(frac, size, display),
            Node::Script(script) => {
                let base = self.node(Some(&script.base), size, display);
                self.scripts(base, script.sub.as_deref(), script.sup.as_deref(), size)
            }
            Node::Root(root) => self.root(root, size, display),
            Node::Big(big) => self.big(big, size, display),
            Node::Stack(stack) => {
                let base = self.node(Some(&stack.base), size, display);
                self.stacked(base, stack.below.as_deref(), stack.above.as_deref(), size)
            }
            Node::Arrow(arrow) => self.arrow(arrow, size),
            Node::Fence(fence) => self.fence(fence, size, display),
            Node::Grid(grid) => self.grid(grid, size, display),
            Node::Mark(mark) => self.mark(mark, size, display),
            Node::Gap(gap) => FormulaBox { width: gap.width * size, ..FormulaBox::of(Class::Gap) },
            Node::Lost(lost) => {
                self.face.lose(&lost.name);
                FormulaBox::default()
            }
        }
    }

    fn sym(&mut self, node: &Sym, size: f64) -> FormulaBox {
        let class = match node.kind {
            SymKind::Rel => Class::Rel,
            SymKind::Bin => Class::Bin,
            SymKind::Punct => Class::Punct,
            SymKind::Open => Class::Open,
            SymKind::Close => Class::Close,
            SymKind::Func => Class::Func,
            SymKind::Ord | SymKind::Text => Class::Ord,
        };
        let mut out = FormulaBox::of(class);
        let mut before: Option<Rc<Shape>> = None;
        let expanded = node.text.chars().flat_map(|c| match written_out(c) {
            Some(text) => text.chars().collect::<Vec<_>>(),
            None => vec![c],
        });
        for ch in expanded {
            let (up, down) = (superscript(ch), subscript(ch));
            if let Some(small) = up.or(down) {
                let letter = self.letter(&small.to_string(), SMALL * size);
                let dy = (if up.is_some() { -0.75 } else { 0.35 }) * size;
                out.put(&letter, out.width + 0.1 * size, dy);
                before = None;
                continue;
            }
            if is_space(ch) {
                out.width += 0.8 * self.style.word_gap * size;
                before = None;
                continue;
            }
            let Some(shape) = self.face.glyph(ch) else { continue };
            let gap = before.as_ref().map_or(0.0, |b| (self.style.letter_gap - kern(b, &shape)) * size);
            let letter = self.letter(&ch.to_string(), size);
            out.put(&letter, max(0.0, out.width + gap), 0.0);
            before = Some(shape);
        }
        out
    }

    fn letter(&mut self, ch: &str, size: f64) -> FormulaBox {
        let Some(shape) = self.face.glyph_of(ch) else { return FormulaBox::default() };
        let j = self.style.jitter * if size > 0.75 { 1.0 } else { 0.6 };
        let k = size * (1.0 + self.random.uniform(-0.03, 0.03) * j);
        let angle = (self.random.uniform(-1.5, 1.5) * j).to_radians();
        let dy = self.random.uniform(-0.03, 0.03) * j * size;
        let (cos_a, sin_a) = cos_sin(angle);
        let alnum = !ch.is_empty() && ch.chars().all(is_alnum);
        let bent = Bend::new(self.random, shape.width, self.style.variety * if alnum && size > 0.5 { 0.7 } else { 0.2 });
        let lean = self.style.lean;
        // a letter of a formula may be written in any way the font has, but it stands where the formula puts it
        let written = ch.chars().next().map_or(&shape, |ch| shape.way(self.alive.way(ch, shape.ways())));
        let moves = self.alive.within(written.build(), if alnum && size > 0.5 { 0.6 } else { 0.25 });
        let (broad, aside) = if Rc::ptr_eq(written, &shape) { (1.0, 0.0) } else { fitted(shape.width, written.width) };
        let mut waves = written.waves().iter();
        let mark: Strokes = written
            .strokes
            .iter()
            .enumerate()
            .map(|(n, stroke)| {
                stroke
                    .iter()
                    .zip(&mut waves)
                    .enumerate()
                    .map(|(i, (&p, &wave))| {
                        let p = moves.at(written.build(), n, i, bent.at_wave(p, wave));
                        let (x, y) = ((p.x * broad + aside - p.y * lean) * k, p.y * k);
                        point(x * cos_a - y * sin_a, dy + x * sin_a + y * cos_a)
                    })
                    .collect()
            })
            .collect();
        let ys = || shape.strokes.iter().flatten().map(|p| p.y);
        let top = smallest(ys()).unwrap_or(0.0);
        let bottom = largest(ys()).unwrap_or(0.0);
        FormulaBox {
            width: shape.width * size,
            up: max(-top, 0.0) * size,
            down: max(bottom, 0.0) * size,
            marks: vec![mark],
            class: Class::Ord,
        }
    }

    fn frac(&mut self, node: &Frac, size: f64, display: bool) -> FormulaBox {
        let large = match node.size {
            FracSize::Auto => display,
            FracSize::Display => true,
            FracSize::Text => false,
        };
        let inner = if large { size } else { size * INLINE };
        let top = self.node(Some(&node.top), inner, false);
        let bottom = self.node(Some(&node.bottom), inner, false);
        let width = max(top.width, bottom.width) + (if node.bar { 0.4 } else { 0.0 }) * size;
        let gap = (if node.bar { 0.28 } else { 0.15 }) * size;
        let mut out = FormulaBox::of(Class::Inner);
        out.put(&top, (width - top.width) / 2.0, -(AXIS * size + gap + top.down));
        out.put(&bottom, (width - bottom.width) / 2.0, -AXIS * size + gap + max(bottom.up, size * 0.6));
        if node.bar {
            out.line(vec![point(0.0, -AXIS * size), point(width, -AXIS * size)]);
        }
        out.width = width;
        out
    }

    fn scripts(&mut self, base: FormulaBox, sub: Option<&Node>, sup: Option<&Node>, size: f64) -> FormulaBox {
        let small = max(SMALL * size, LEAST);
        let x = base.width + (if base.width != 0.0 { 0.14 } else { 0.0 }) * size;
        let mut out = FormulaBox::of(base.class);
        out.put(&base, 0.0, 0.0);
        let lower = sub.map(|node| self.node(Some(node), small, false));
        let upper = sup.map(|node| self.node(Some(node), small, false));
        let mut raise_by = max(0.75 * size, base.up - 0.75 * small);
        let mut drop = max(0.35 * size, base.down - 0.2 * small);
        if let Some(upper) = &upper {
            raise_by = max(raise_by, upper.down + 0.3 * size);
        }
        if let (Some(lower), Some(upper)) = (&lower, &upper) {
            drop += max(0.0, 0.18 * size - ((drop - lower.up) - (upper.down - raise_by)));
        }
        if let Some(upper) = &upper {
            out.put(upper, x + self.style.lean * raise_by, -raise_by);
        }
        if let Some(lower) = &lower {
            out.put(lower, x, drop);
        }
        out
    }

    fn root(&mut self, node: &Root, size: f64, display: bool) -> FormulaBox {
        let body = self.node(Some(&node.body), size, display);
        let top = max(body.up, size) + 0.3 * size;
        let bottom = max(body.down, 0.05 * size);
        let mut out = FormulaBox::of(Class::Inner);
        let mut x = 0.0;
        if let Some(degree) = &node.degree {
            let degree = self.node(Some(degree), max(0.5 * size, LEAST), false);
            out.put(&degree, 0.0, -0.75 * size - degree.down);
            x = max(0.0, degree.width - 0.3 * size);
        }
        let rise = 0.25 * size + 0.12 * (top + bottom);
        let left = x + 0.4 * size + rise;
        let right = left + 0.15 * size + max(body.width, 0.5 * size) + 0.15 * size;
        out.line(vec![
            point(x, -0.5 * size),
            point(x + 0.16 * size, -0.62 * size),
            point(x + 0.4 * size, bottom),
            point(left, -top),
            point(right, -top),
        ]);
        out.put(&body, left + 0.15 * size, 0.0);
        out.width = right;
        out
    }

    fn big(&mut self, node: &Big, size: f64, display: bool) -> FormulaBox {
        let sign = self.letter(&node.sign, size * if display { 1.6 } else { 1.15 });
        let middle = (sign.down - sign.up) / 2.0 + AXIS * size;
        let mut base = FormulaBox::of(Class::Big);
        base.put(&sign, 0.0, -middle);
        let integral = "∫∬∭∮".contains(node.sign.as_str());
        let limits = match node.limits {
            Limits::Auto => display && !integral,
            Limits::Above => true,
            Limits::Behind => false,
        };
        let mut out = if limits {
            self.stacked(base, node.sub.as_deref(), node.sup.as_deref(), size)
        } else {
            self.scripts(base, node.sub.as_deref(), node.sup.as_deref(), size)
        };
        out.class = Class::Big;
        out
    }

    fn stacked(&mut self, base: FormulaBox, below: Option<&Node>, above: Option<&Node>, size: f64) -> FormulaBox {
        let small = max(SMALL * size, LEAST);
        let below = below.map(|node| self.node(Some(node), small, false));
        let above = above.map(|node| self.node(Some(node), small, false));
        piled(&base, below.as_ref(), above.as_ref(), size)
    }

    fn arrow(&mut self, node: &Arrow, size: f64) -> FormulaBox {
        let small = max(SMALL * size, LEAST);
        let under = node.below.as_deref().map(|n| self.node(Some(n), small, false));
        let over = node.above.as_deref().map(|n| self.node(Some(n), small, false));
        let labels = [&under, &over].into_iter().flatten().map(|b| b.width + 0.8 * size);
        let width = largest(std::iter::once(1.5 * size).chain(labels)).unwrap_or(0.0);
        let (y, head) = (-AXIS * size, 0.3 * size);
        let mut out = FormulaBox { width, ..FormulaBox::of(Class::Rel) };
        let sign = node.sign.as_str();
        let rails: &[f64] = if "⇒⇄⇔".contains(sign) { &[-0.13 * size, 0.13 * size] } else { &[0.0] };
        for dy in rails {
            out.line(vec![point(0.0, y + dy), point(width, y + dy)]);
        }
        if "→⇒⇄↔⇔".contains(sign) {
            out.line(vec![point(width - head, y - head), point(width, y), point(width - head, y + head)]);
        }
        if "←⇄↔⇔".contains(sign) {
            out.line(vec![point(head, y - head), point(0.0, y), point(head, y + head)]);
        }
        piled(&out, under.as_ref(), over.as_ref(), size)
    }

    fn fence(&mut self, node: &Fence, size: f64, display: bool) -> FormulaBox {
        let body = self.node(Some(&node.body), size, display);
        let half = max(body.up - AXIS * size, body.down + AXIS * size) + 0.08 * size;
        let mut out = FormulaBox::of(Class::Fence);
        let mut x = 0.0;
        if !node.left.is_empty() {
            let left = self.bracket(&node.left, half, size);
            out.put(&left, 0.0, 0.0);
            x = left.width + 0.18 * size;
        }
        out.put(&body, x, 0.0);
        x += body.width;
        if !node.right.is_empty() {
            let right = self.bracket(&node.right, half, size);
            out.put(&right, x + 0.18 * size, 0.0);
        }
        out.width = max(out.width, x);
        out
    }

    /// Centred on the axis; of the font's own size unless something high is inside.
    fn bracket(&mut self, sign: &str, half: f64, size: f64) -> FormulaBox {
        if half < 1.25 * size && self.face.glyph_of(sign).is_some() {
            return self.letter(sign, size);
        }
        let (y, h) = (-AXIS * size, half);
        let w = min(0.22 * size + 0.1 * h, 0.7 * size);
        let arc: Vec<Point> =
            (0..13).map(|k| point(w * (1.0 - (PI * f64::from(k) / 12.0).sin()), y - h + 2.0 * h * f64::from(k) / 12.0)).collect();
        let flipped = |points: &[Point]| points.iter().map(|p| point(w - p.x, p.y)).collect::<Vec<_>>();
        let brace = brace(h, w, y);
        let p = point;
        let shapes: Vec<Vec<Point>> = match sign {
            "(" => vec![arc],
            ")" => vec![flipped(&arc)],
            "[" => vec![vec![p(w, y - h), p(0.0, y - h), p(0.0, y + h), p(w, y + h)]],
            "]" => vec![vec![p(0.0, y - h), p(w, y - h), p(w, y + h), p(0.0, y + h)]],
            "⌊" => vec![vec![p(0.0, y - h), p(0.0, y + h), p(w, y + h)]],
            "⌋" => vec![vec![p(w, y - h), p(w, y + h), p(0.0, y + h)]],
            "⌈" => vec![vec![p(w, y - h), p(0.0, y - h), p(0.0, y + h)]],
            "⌉" => vec![vec![p(0.0, y - h), p(w, y - h), p(w, y + h)]],
            "⟨" => vec![vec![p(w, y - h), p(0.0, y), p(w, y + h)]],
            "⟩" => vec![vec![p(0.0, y - h), p(w, y), p(0.0, y + h)]],
            "|" => vec![vec![p(0.0, y - h), p(0.0, y + h)]],
            "‖" => vec![vec![p(0.0, y - h), p(0.0, y + h)], vec![p(0.3 * size, y - h), p(0.3 * size, y + h)]],
            "/" => vec![vec![p(0.0, y + h), p(w, y - h)]],
            "\\" => vec![vec![p(0.0, y - h), p(w, y + h)]],
            "{" => vec![brace],
            "}" => vec![flipped(&brace)],
            "↑" => vec![vec![p(w / 2.0, y + h), p(w / 2.0, y - h)]],
            "↓" => vec![vec![p(w / 2.0, y - h), p(w / 2.0, y + h)]],
            _ => return self.letter(sign, size),
        };
        let mut out = FormulaBox::default();
        let width = largest(shapes.iter().flatten().map(|p| p.x)).unwrap_or(0.0);
        for points in shapes {
            out.line(points);
        }
        out.width = width;
        out
    }

    fn grid(&mut self, node: &Grid, size: f64, display: bool) -> FormulaBox {
        let right = node.align.contains(&Align::Right);
        let count = if node.rows.is_empty() { 0 } else { node.columns() };
        // a row that is shorter has empty cells at its end
        let cells: Vec<Vec<FormulaBox>> =
            node.rows.iter().map(|row| (0..count).map(|c| self.node(row.get(c), size, display && right)).collect()).collect();
        let widths: Vec<f64> = (0..count).map(|c| largest(cells.iter().map(|r| r[c].width)).unwrap_or(0.0)).collect();
        let aligned = right && node.align.contains(&Align::Left);
        let gaps: Vec<f64> = (0..count).map(|c| (if aligned && c % 2 == 0 { 0.45 } else { 1.2 }) * size).collect();
        let mut out = FormulaBox::of(Class::Inner);
        let mut y = 0.0;
        for (n, r) in cells.iter().enumerate() {
            let up = largest(std::iter::once(0.9 * size).chain(r.iter().map(|b| b.up))).unwrap_or(0.0);
            let down = largest(std::iter::once(0.25 * size).chain(r.iter().map(|b| b.down))).unwrap_or(0.0);
            y += if n > 0 { up } else { 0.0 };
            let mut x = 0.0;
            for (c, cell) in r.iter().enumerate() {
                let slack = widths[c] - cell.width;
                let shift = match node.align[c % node.align.len()] {
                    Align::Right => slack,
                    Align::Center => slack / 2.0,
                    Align::Left => 0.0,
                };
                out.put(cell, x + shift, y);
                x += widths[c] + gaps[c];
            }
            y += down + 0.5 * size;
        }
        out.width = sum(widths.iter().copied()) + sum(gaps.iter().take(count.saturating_sub(1)).copied());
        let mut middle = FormulaBox::of(Class::Inner);
        middle.put(&out, 0.0, (out.up - out.down) / 2.0 - AXIS * size); // its middle on the axis
        middle
    }

    fn mark(&mut self, node: &Mark, size: f64, display: bool) -> FormulaBox {
        let body = self.node(Some(&node.body), size, display);
        let mut out = FormulaBox::of(if node.kind == MarkKind::Boxed { Class::Inner } else { body.class });
        out.put(&body, 0.0, 0.0);
        let (mut w, y, lean) = (max(body.width, 0.5 * size), -(body.up + 0.28 * size), self.style.lean * body.up);
        let mid = w / 2.0 + lean;
        match node.kind {
            MarkKind::Vec => {
                let head = 0.2 * size;
                w = max(w, 0.8 * size);
                out.line(vec![point(lean, y), point(w + lean, y)]);
                out.line(vec![point(w + lean - head, y - head), point(w + lean, y), point(w + lean - head, y + head)]);
            }
            MarkKind::Bar => out.line(vec![point(lean, y), point(w + lean, y)]),
            MarkKind::Under => {
                out.line(vec![point(0.0, body.down + 0.25 * size), point(w, body.down + 0.25 * size)]);
            }
            MarkKind::Hat => {
                let reach = min(w / 2.0, 0.45 * size);
                out.line(vec![
                    point(mid - reach, y + 0.05 * size),
                    point(mid, y - 0.2 * size),
                    point(mid + reach, y + 0.05 * size),
                ]);
            }
            MarkKind::Tilde => {
                let reach = min(w / 2.0, 0.5 * size);
                out.line(
                    (0..13)
                        .map(|k| {
                            let k = f64::from(k);
                            point(mid + reach * (k / 6.0 - 1.0), y - 0.1 * size * (PI * k / 6.0).sin())
                        })
                        .collect(),
                );
            }
            MarkKind::Dot | MarkKind::Ddot => {
                let dots: &[f64] = if node.kind == MarkKind::Ddot { &[-0.2, 0.2] } else { &[0.0] };
                for dx in dots {
                    out.line(vec![point(mid + dx * size - 0.03, y), point(mid + dx * size + 0.03, y)]);
                }
            }
            MarkKind::Overbrace | MarkKind::Underbrace => {
                let high = 0.35 * size;
                let turned = brace(w / 2.0, high, w / 2.0).into_iter().map(|p| (p.y, p.x));
                let points = if node.kind == MarkKind::Overbrace {
                    turned.map(|(x, p)| point(x, p - body.up - 0.2 * size - high)).collect()
                } else {
                    turned.map(|(x, p)| point(x, body.down + 0.2 * size + high - p)).collect()
                };
                out.line(points);
            }
            MarkKind::Boxed => {
                let pad = 0.3 * size;
                let mut boxed = FormulaBox::of(Class::Inner);
                boxed.put(&body, pad, 0.0);
                let (right, top, low) = (w + 2.0 * pad, -(body.up + pad), body.down + pad);
                boxed.line(vec![point(0.0, low), point(0.0, top), point(right, top), point(right, low), point(0.0, low)]);
                boxed.width = right;
                return boxed;
            }
            MarkKind::Cancel => {
                out.line(vec![point(-0.05 * size, body.down + 0.1 * size), point(w + lean, -body.up - 0.05 * size)]);
            }
        }
        out.width = max(body.width, if node.kind == MarkKind::Vec { w } else { 0.0 });
        out
    }
}

/// A minus at the beginning or after another sign belongs to what follows.
fn classes(mut boxes: Vec<FormulaBox>) -> Vec<FormulaBox> {
    let mut before = None;
    for b in &mut boxes {
        if b.class == Class::Bin && Class::needs_left(before) {
            b.class = Class::Ord;
        }
        if b.class != Class::Gap {
            before = Some(b.class);
        }
    }
    boxes
}

fn piled(base: &FormulaBox, below: Option<&FormulaBox>, above: Option<&FormulaBox>, size: f64) -> FormulaBox {
    let empty = FormulaBox::default();
    let (under, over) = (below.unwrap_or(&empty), above.unwrap_or(&empty));
    let width = max(max(base.width, under.width), over.width);
    let mut out = FormulaBox::of(base.class);
    out.put(base, (width - base.width) / 2.0, 0.0);
    if below.is_some() {
        out.put(under, (width - under.width) / 2.0, base.down + 0.25 * size + under.up);
    }
    if above.is_some() {
        out.put(over, (width - over.width) / 2.0, -(base.up + 0.25 * size + over.down));
    }
    out.width = width;
    out
}

/// A "{" of the given half height around y, its point at x = 0.
fn brace(half: f64, w: f64, y: f64) -> Vec<Point> {
    (0..25)
        .map(|k| {
            let t = f64::from(k) / 24.0 * 2.0 - 1.0; // -1 top, 0 the point, 1 bottom
            let a = t.abs();
            let x = if a < 0.2 {
                0.5 * w * (a / 0.2 * PI / 2.0).sin()
            } else if a > 0.8 {
                0.5 * w + 0.5 * w * (1.0 - ((a - 0.8) / 0.2 * PI / 2.0).cos())
            } else {
                0.5 * w
            };
            point(x, y + half * t)
        })
        .collect()
}

fn opened(items: &[Node]) -> Vec<Node> {
    let mut out = Vec::new();
    for item in items {
        if let Node::Fence(fence) = item
            && let Node::Row(row) = &*fence.body
            && row.items.len() > 1
        {
            out.push(Node::Sym(Sym::new(fence.left.clone(), SymKind::Open)));
            out.extend(opened(&row.items));
            out.push(Node::Sym(Sym::new(fence.right.clone(), SymKind::Close)));
        } else if let Node::Row(row) = item {
            out.extend(opened(&row.items));
        } else {
            out.push(item.clone());
        }
    }
    out.retain(|item| !matches!(item, Node::Sym(sym) if sym.text.is_empty()));
    out
}
