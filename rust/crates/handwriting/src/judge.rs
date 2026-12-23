//! Whether what was written in a cell will do as a letter.

use std::sync::Arc;

use vecscribe_fonts::{FontLibrary, Typeface};
use vecscribe_geometry::{Stroke, distance};

use crate::Lang;
use crate::sheet::X_HEIGHT;

/// What a cell holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// A letter.
    Good,
    /// Nothing.
    Empty,
    /// A letter that goes on beyond the sides of its cell; what is there of it is kept.
    TouchesEdge,
    /// Less than a letter.
    TooLittle,
    /// A letter, but something is odd about it.
    Doubtful(Doubt),
}

/// What is odd about a letter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// It should have dots or another part of its own, and has none.
    Dots,
    /// It is much larger or smaller than the others.
    Size,
    /// It hangs above the line or below it.
    Place,
    /// There is far more ink than the letter needs, as if it had been crossed out.
    Crossed,
    /// The pen left hardly any ink.
    Faint,
}

impl State {
    /// Whether the letter goes into the font unless a person decides otherwise.
    #[must_use]
    pub fn usable(self) -> bool {
        !matches!(self, Self::Empty | Self::TooLittle | Self::Doubtful(Doubt::Crossed))
    }

    /// How good it is, to choose between two photos of a letter.
    pub(crate) fn rank(self) -> u8 {
        match self {
            Self::Good => 4,
            Self::Doubtful(Doubt::Crossed) => 1,
            Self::Doubtful(_) => 3,
            Self::TouchesEdge => 2,
            Self::TooLittle => 1,
            Self::Empty => 0,
        }
    }

    /// What to tell a person.
    #[must_use]
    pub fn message(self, lang: Lang) -> &'static str {
        match self {
            Self::Good => lang.of("хорошо", "good"),
            Self::Empty => lang.of("пусто", "empty"),
            Self::TouchesEdge => lang.of("выходит за клетку", "goes beyond the cell"),
            Self::TooLittle => lang.of("почти ничего не написано", "hardly anything is written"),
            Self::Doubtful(Doubt::Dots) => lang.of("не видно точек или значка сверху", "its dots or mark are not seen"),
            Self::Doubtful(Doubt::Size) => lang.of("другого размера, чем остальные", "of another size than the others"),
            Self::Doubtful(Doubt::Place) => lang.of("стоит не на линии", "does not stand on the line"),
            Self::Doubtful(Doubt::Crossed) => lang.of("похоже на зачёркнутое", "looks crossed out"),
            Self::Doubtful(Doubt::Faint) => lang.of("написано слишком бледно", "is written too faintly"),
        }
    }
}

/// Letters and signs made of parts that do not touch.
const IN_PARTS: &str = "ёЁйЙij!?:;=÷%≈\"";
/// Letters and signs with a dot: a small spot beside any other is dirt.
const WITH_DOTS: &str = "ёЁйЙij!?:;÷%.°№";

/// Whether a small spot can belong to the letter.
pub(crate) fn has_dots(ch: char) -> bool {
    WITH_DOTS.contains(ch)
}

/// Whether it is made of parts that do not touch, some of them dots or little marks.
pub(crate) fn is_in_parts(ch: char) -> bool {
    IN_PARTS.contains(ch)
}

/// What was found in a cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Seen<'a> {
    pub(crate) ch: char,
    /// Millimetres; the line is y = 0.
    pub(crate) strokes: &'a [Stroke],
    /// Whether it goes on beyond the cell.
    pub(crate) cut: bool,
    /// How long a line of its pen all its ink would make, millimetres.
    pub(crate) line: f64,
    /// How much light its ink takes, to that of all ink of the sheet.
    pub(crate) ink: f64,
}

/// The size of a letter, millimetres.
#[derive(Debug, Clone, Copy)]
struct Size {
    height: f64,
    /// How far below the line it ends.
    bottom: f64,
    /// Of all its strokes.
    length: f64,
}

impl Size {
    fn of(strokes: &[Stroke], unit: f64) -> Option<Self> {
        let ys = || strokes.iter().flatten().map(|p| p.y * unit);
        let (top, bottom) = (ys().reduce(f64::min)?, ys().reduce(f64::max)?);
        let length = strokes.iter().flat_map(|s| s.windows(2)).map(|w| distance(w[0], w[1])).sum::<f64>() * unit;
        Some(Self { height: bottom - top, bottom, length })
    }
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

/// The least and the most of what two ways of writing a letter take: plain letters and joined ones.
#[derive(Debug, Clone, Copy)]
struct Usual {
    least: Size,
    most: Size,
}

/// What to think of every cell of a sheet, by how such letters are written usually and by the other cells; and how high the
/// small letters of this hand are, millimetres.
pub(crate) fn judged(cells: &[Seen<'_>]) -> (Vec<State>, f64) {
    let face = |id: &str| -> Typeface {
        let fonts =
            [id, "pangolin"].map(|id| -> Arc<_> { FontLibrary::bundled(id).expect("the fonts of the program are whole") });
        Typeface::new(fonts).expect("the fonts of the program can be measured")
    };
    let (mut plain, mut joined) = (face("technical"), face("propis"));
    let mut usual = |ch: char| {
        let [a, b] = [&mut plain, &mut joined].map(|f| f.glyph(ch).and_then(|glyph| Size::of(&glyph.strokes, X_HEIGHT)));
        let (a, b) = (a?, b?);
        let of = |pick: fn(f64, f64) -> f64| Size {
            height: pick(a.height, b.height),
            bottom: pick(a.bottom, b.bottom),
            length: pick(a.length, b.length),
        };
        Some(Usual { least: of(f64::min), most: of(f64::max) })
    };
    let sizes: Vec<Option<(Size, Usual)>> = cells.iter().map(|c| Size::of(c.strokes, 1.0).zip(usual(c.ch))).collect();
    // letters and digits are compared with each other, signs are written in too many ways
    let letters = || cells.iter().zip(&sizes).filter(|(c, _)| c.ch.is_alphanumeric()).filter_map(|(_, s)| *s);
    let mean = |usual: &Usual| (usual.least.height + usual.most.height) / 2.0;
    let scale = median(letters().map(|(own, usual)| own.height / mean(&usual)).collect()).unwrap_or(1.0);
    let on_line = |usual: &Usual| usual.most.bottom < 0.1 * X_HEIGHT;
    let line = median(letters().filter(|(_, usual)| on_line(usual)).map(|(own, _)| own.bottom).collect()).unwrap_or(0.0);
    let states = cells
        .iter()
        .zip(&sizes)
        .map(|(cell, sizes)| {
            let Some((own, usual)) = sizes else { return State::Empty };
            let letter = cell.ch.is_alphanumeric();
            let (least, most) = (usual.least, usual.most);
            let up = line - own.bottom;
            if least.length > 3.0 && own.length < 0.3 * least.length * scale {
                State::TooLittle
            } else if cell.cut {
                State::TouchesEdge
            } else if letter && own.length.max(cell.line) > 2.6 * most.length * scale {
                State::Doubtful(Doubt::Crossed)
            } else if cell.ink < 0.55 {
                State::Doubtful(Doubt::Faint)
            } else if IN_PARTS.contains(cell.ch) && cell.strokes.len() < 2 {
                State::Doubtful(Doubt::Dots)
            } else if letter && !(0.5 * least.height * scale..1.8 * most.height * scale).contains(&own.height) {
                State::Doubtful(Doubt::Size)
            } else if letter && (up > X_HEIGHT || (on_line(usual) && !(-1.2 * X_HEIGHT..0.4 * X_HEIGHT).contains(&up))) {
                State::Doubtful(Doubt::Place)
            } else {
                State::Good
            }
        })
        .collect();
    (states, scale * X_HEIGHT)
}
