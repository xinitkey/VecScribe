//! The letters a note is written with, and what of it could not be drawn.

use std::cell::OnceCell;
use std::collections::BTreeSet;
use std::ops::Deref;
use std::rc::Rc;
use std::sync::Arc;

use vecscribe_fonts::{ByChar, GlyphShape, Typeface};

use crate::alive::Build;
use crate::hand::Wave;

/// A letter of the font, with what is the same each time it is bent.
#[derive(Debug)]
pub(crate) struct Shape {
    glyph: Arc<GlyphShape>,
    waves: OnceCell<Vec<Wave>>,
    build: OnceCell<Build>,
    /// The same letter written in other ways, if the font has them.
    others: Vec<Rc<Shape>>,
}

impl Shape {
    fn new(glyph: Arc<GlyphShape>, others: Vec<Rc<Self>>) -> Self {
        Self { glyph, waves: OnceCell::new(), build: OnceCell::new(), others }
    }

    /// How many ways there are to write it.
    pub(crate) fn ways(&self) -> usize {
        1 + self.others.len()
    }

    /// One of them; the first is this one.
    pub(crate) fn way(self: &Rc<Self>, n: usize) -> &Rc<Self> {
        n.checked_sub(1).and_then(|n| self.others.get(n)).unwrap_or(self)
    }

    /// How its strokes hold together.
    pub(crate) fn build(&self) -> &Build {
        self.build.get_or_init(|| Build::of(&self.glyph.strokes))
    }

    /// Of every point of its strokes, one after another.
    pub(crate) fn waves(&self) -> &[Wave] {
        let of = |p| Wave::new(p, self.glyph.width);
        self.waves.get_or_init(|| self.glyph.strokes.iter().flatten().copied().map(of).collect())
    }
}

impl Deref for Shape {
    type Target = GlyphShape;

    fn deref(&self) -> &GlyphShape {
        &self.glyph
    }
}

/// A typeface that also remembers what was asked of it in vain.
#[derive(Debug)]
pub(crate) struct Face {
    typeface: Typeface,
    known: ByChar<Option<Rc<Shape>>>,
    /// Of formulas and pictures: not a letter, or more than one.
    lost: BTreeSet<String>,
}

impl Face {
    pub(crate) fn new(typeface: Typeface) -> Self {
        Self { typeface, known: ByChar::default(), lost: BTreeSet::new() }
    }

    pub(crate) fn glyph(&mut self, ch: char) -> Option<Rc<Shape>> {
        let find = || {
            let glyph = self.typeface.glyph(ch)?;
            let others = self.typeface.others(ch).into_iter().map(|other| Rc::new(Shape::new(Arc::new(other), Vec::new())));
            Some(Rc::new(Shape::new(glyph, others.collect())))
        };
        self.known.entry(ch).or_insert_with(find).clone()
    }

    /// The shape of a sign that may be written with more than one character; such a sign is never found.
    pub(crate) fn glyph_of(&mut self, sign: &str) -> Option<Rc<Shape>> {
        let mut chars = sign.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            return self.glyph(ch);
        }
        self.lose(sign);
        None
    }

    /// Something that cannot be drawn.
    pub(crate) fn lose(&mut self, name: &str) {
        if !self.lost.contains(name) {
            self.lost.insert(name.to_owned());
        }
    }

    /// All that could not be drawn, in order.
    pub(crate) fn missing(&self) -> Vec<String> {
        let letters = self.typeface.missing().iter().map(char::to_string);
        let all: BTreeSet<String> = letters.chain(self.lost.iter().cloned()).collect();
        all.into_iter().collect()
    }
}
