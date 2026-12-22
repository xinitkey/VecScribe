//! Pictures that stand at a place of their own on a sheet: `![](a.jpg){width=60 x=20 y=40 sheet=2}`.
//!
//! They are made before the text, so that the text knows where not to go: a line is written beside a picture where
//! there is room for it, else below. A note without such pictures is laid out as if none of this was here.

use vecscribe_text::picture::{FreePlace, free_place};

use super::{
    Block, Element, ElementKind, Figure, Frame, Kind, Letter, MAX_PAGES, NotePage, NotebookLayout, Part, Point, Stroke, Word,
};
use crate::python::{max, min, smallest};
use vecscribe_text::model::Align;

/// Mm around a picture and its caption that the text stays out of.
const AIR: f64 = 3.0;
/// In heights of small letters: with less room than that no line is written beside a picture.
const LEAST_BESIDE: f64 = 16.0;
/// Mm; a caption is not made narrower, however narrow its picture.
const LEAST_CAPTION: f64 = 40.0;
/// Of a line's height, from the picture down to the first line of its caption: as in the text.
const TO_CAPTION: f64 = 0.85;
/// What letters take above and below their line, in heights of small letters.
const TALL: (f64, f64) = (2.0, 0.75);
/// The size of a caption's letters.
const CAPTION: f64 = 0.9;

/// A picture at its place, with everything that is drawn there.
#[derive(Debug)]
pub(super) struct Free {
    block: usize,
    /// Counted from 0; the note may turn out to be shorter.
    pub(super) sheet: usize,
    frame: Frame,
    strokes: Vec<Stroke>,
    least: f64,
    most: f64,
    tallest: f64,
    /// Lines, and where each begins.
    caption: Vec<(Vec<Word>, Point)>,
    /// What the text stays out of.
    around: Frame,
}

/// The numbers of the blocks that are written one after another: all but the free pictures. The lines of those leave no
/// gap in the text: it is as if they were not there.
pub(super) fn in_flow(blocks: &[Block]) -> Vec<usize> {
    let together = |a: usize, b: usize| {
        matches!(
            (&blocks[a].kind, &blocks[b].kind),
            (Kind::Paragraph { .. }, Kind::Paragraph { .. }) | (Kind::ListItem { .. }, Kind::ListItem { .. })
        )
    };
    let is_blank = |&n: &usize| blocks[n].kind == Kind::Blank;
    let mut flow: Vec<usize> = Vec::with_capacity(blocks.len());
    let mut passed = false;
    for (n, block) in blocks.iter().enumerate() {
        if place_of(block).is_some() {
            passed = true;
        } else if !is_blank(&n) {
            if std::mem::take(&mut passed)
                && let [.., before, gap] = flow[..]
                && is_blank(&gap)
                && together(before, n)
            {
                flow.pop();
            }
            flow.push(n);
        } else if !(passed && flow.last().is_some_and(is_blank)) {
            flow.push(n);
        }
    }
    flow
}

fn place_of(block: &Block) -> Option<FreePlace> {
    match &block.kind {
        Kind::Picture(Figure::Picture(picture)) => free_place(picture),
        _ => None,
    }
}

/// `v` between two limits; the lower one if they cross.
fn between(v: f64, least: f64, most: f64) -> f64 {
    max(least, min(v, most))
}

impl NotebookLayout<'_> {
    /// Makes the pictures that have a place of their own.
    pub(super) fn make_free(&mut self, blocks: &[Block]) {
        for (n, block) in blocks.iter().enumerate() {
            if let (Kind::Picture(figure), Some(place)) = (&block.kind, place_of(block)) {
                self.number = n;
                if let Some(free) = self.free_picture(block, figure, place) {
                    self.free.push(free);
                }
            }
        }
    }

    fn free_picture(&mut self, b: &Block, figure: &Figure, place: FreePlace) -> Option<Free> {
        let step = self.sheet.line_step;
        let (left, top) = (self.sheet.min_left, self.sheet.min_top);
        let (right, bottom) = (self.sheet.width - self.sheet.min_right, self.sheet.height - self.sheet.min_bottom);
        // one that does not say how wide it is stays as wide as it is in the text
        let asked = matches!(figure, Figure::Picture(p) if p.width.is_some());
        let room = if asked { right - left } else { self.right() - self.left() };
        let words = self.words_of(&b.spans, CAPTION);
        let mut below = if words.is_empty() { 0.0 } else { self.caption_height(1) };
        let mut drawn = self.drawn(figure, room, bottom - top - below).ok()?;
        let mut lines = Vec::new();
        if !words.is_empty() {
            let across = |width: f64| min(max(width, LEAST_CAPTION), right - left);
            lines = self.wrap(words.clone(), across(drawn.width));
            below = self.caption_height(lines.len());
            if top + drawn.height + below > bottom + 1e-6 {
                // a caption of several lines under a picture as high as the sheet
                drawn = self.drawn(figure, room, max(bottom - top - below, 0.5 * (bottom - top))).ok()?;
                lines = self.wrap(words, across(drawn.width));
                below = self.caption_height(lines.len());
            }
        }
        let frame = Frame {
            x: between(place.x, left, right - drawn.width),
            y: between(place.y, top, bottom - below - drawn.height),
            width: drawn.width,
            height: drawn.height,
        };
        let (mut x0, mut x1, mut y1) = (frame.x, frame.x + frame.width, frame.y + frame.height);
        let mut caption = Vec::new();
        let first = y1 + TO_CAPTION * step;
        let last = |first: f64| first + (max(lines.len() as f64, 1.0) - 1.0) * step + TALL.1 * self.xh();
        // on a printed line, if that is still on the sheet
        let mut y = if last(self.snap(first)) <= bottom { self.snap(first) } else { first };
        for line in lines {
            let width = self.line_width(&line);
            let x = between(frame.x + (frame.width - width) / 2.0, left, right - width);
            (x0, x1, y1) = (min(x0, x), max(x1, x + width), y + TALL.1 * self.xh());
            caption.push((line, Point::new(x, y)));
            y += step;
        }
        let around = Frame { x: x0 - AIR, y: frame.y - AIR, width: x1 - x0 + 2.0 * AIR, height: y1 - frame.y + 2.0 * AIR };
        Some(Free {
            block: self.number,
            sheet: place.sheet.clamp(1, MAX_PAGES) - 1,
            frame,
            strokes: drawn.strokes,
            least: drawn.least,
            most: right - left,
            tallest: bottom - top - below,
            caption,
            around,
        })
    }

    /// What so many lines of a caption take below their picture, mm.
    fn caption_height(&self, lines: usize) -> f64 {
        (TO_CAPTION + (max(lines as f64, 1.0) - 1.0)) * self.sheet.line_step + TALL.1 * self.xh()
    }

    /// Whether a picture stands freely on the sheet that is written.
    pub(crate) fn has_free(&self) -> bool {
        self.around_free().next().is_some()
    }

    fn around_free(&self) -> impl Iterator<Item = &Frame> {
        let sheet = self.pages.len() - 1;
        self.free.iter().filter(move |free| free.sheet == sheet).map(|free| &free.around)
    }

    /// The first top from `top` down where a frame of this size, with its left edge at `x`, is clear of the free
    /// pictures.
    pub(crate) fn below_free(&self, x: f64, width: f64, mut top: f64, height: f64) -> f64 {
        let hit = |a: &&Frame, top: f64| {
            a.x < x + width && x < a.x + a.width && a.y < top + height - 1e-6 && top < a.y + a.height - 1e-6
        };
        // every turn leaves one of them behind
        while let Some(bottom) = smallest(self.around_free().filter(|a| hit(a, top)).map(|a| a.y + a.height)) {
            top = bottom;
        }
        top
    }

    /// The widest part of the lines between `top` and `bottom` that no free picture takes.
    fn beside_free(&self, top: f64, bottom: f64) -> (f64, f64) {
        let mut parts = vec![(self.left(), self.right())];
        for a in self.around_free().filter(|a| a.y < bottom && top < a.y + a.height) {
            let cut = parts.into_iter().flat_map(|(from, to)| [(from, min(to, a.x)), (max(from, a.x + a.width), to)]);
            parts = cut.filter(|(from, to)| to > from).collect();
        }
        let nothing = (self.left(), self.left());
        parts.into_iter().fold(nothing, |best, part| if part.1 - part.0 > best.1 - best.0 + 1e-6 { part } else { best })
    }

    /// Between which edges the next line is written: the line goes down, and to the next sheet, until there is so much
    /// room beside the free pictures. `reach` is what the line takes above and below its baseline.
    pub(super) fn make_way(&mut self, reach: (f64, f64), room: f64) -> (f64, f64) {
        let hang = self.hang;
        loop {
            let (from, to) = self.beside_free(self.y - reach.0, self.y + reach.1);
            if to - from >= min(room, self.right() - self.left()) - 1e-6 || self.too_long {
                self.hang = hang;
                return (from, to);
            }
            self.y = self.snap(self.y + self.sheet.line_step);
            if self.y + hang > self.bottom() + 1e-6 {
                self.new_page();
                self.y = self.snap(self.y + self.sheet.line_step);
            }
        }
    }

    /// What a line of letters of this size takes above and below its baseline, its formulas too, mm.
    pub(super) fn line_reach<'w>(&self, line: impl IntoIterator<Item = &'w Word>, scale: f64) -> (f64, f64) {
        let (up, down) = self.reach(line);
        (max(up, TALL.0 * scale * self.xh()), max(down, TALL.1 * scale * self.xh()))
    }

    /// The room a line that begins with this word needs beside a picture: a formula is rather written below it than
    /// broken.
    pub(super) fn least_beside(&self, word: Option<&Word>) -> f64 {
        let least = LEAST_BESIDE * self.xh();
        let formula = word.filter(|word| word.iter().any(|letter: &Letter| letter.piece().is_some()));
        formula.map_or(least, |word| max(least, self.width(word)))
    }

    /// Draws the pictures on their sheets. One whose sheet the text does not get to stands on a sheet after it.
    pub(super) fn put_free(&mut self) {
        let mut free = std::mem::take(&mut self.free);
        free.sort_by_key(|f| f.sheet);
        let (there, beyond): (Vec<Free>, Vec<Free>) = free.into_iter().partition(|f| f.sheet < self.pages.len());
        for f in there {
            let sheet = f.sheet;
            self.draw_free(f, sheet);
        }
        self.drop_empty();
        let mut wanted = None;
        for f in beyond {
            let empty = self.pages.last().is_some_and(|p| p.marks.is_empty());
            if wanted != Some(f.sheet) && !empty && self.pages.len() < MAX_PAGES {
                self.pages.push(NotePage::default());
            }
            wanted = Some(f.sheet);
            self.draw_free(f, self.pages.len() - 1);
        }
    }

    fn draw_free(&mut self, f: Free, sheet: usize) {
        // everything is drawn on the last sheet
        let later = self.pages.split_off(sheet + 1);
        self.number = f.block;
        for stroke in &f.strokes {
            let moved: Vec<Point> = stroke.iter().map(|p| Point::new(f.frame.x + p.x, f.frame.y + p.y)).collect();
            self.line_of(&moved, Part::Picture);
        }
        self.elements.push(Element {
            kind: ElementKind::Picture,
            sheet,
            block: f.block,
            x: f.frame.x,
            y: f.frame.y,
            width: f.frame.width,
            height: f.frame.height,
            align: Align::Left,
            least: f.least,
            most: f.most,
            tallest: f.tallest,
            columns: Vec::new(),
            scale: 1.0,
            free: true,
        });
        for (line, at) in &f.caption {
            self.y = at.y;
            self.write_line(line, at.x);
        }
        self.pages.extend(later);
    }
}
