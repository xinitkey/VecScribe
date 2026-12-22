//! The ink of one cell: without the lines of the form, without specks, as pieces that hang together.

use vecscribe_imaging::{Filter, Grey, Mask};

use crate::area::Area;
use crate::blobs::blobs;
use crate::light::tone_at;
use crate::trace::{Skeleton, Xy};

/// Pixels to the millimetre while the pen is followed, so many times those of the straightened sheet.
pub(crate) const FINER: usize = 2;
/// Around a guide line, millimetres.
const GUIDE: f64 = 0.6;
/// A dark guide line is taken away this far to both sides of its middle, millimetres.
const REACH: f64 = 0.25;
/// A pen that goes over a dark guide line makes it wider there by at least this, millimetres.
const OVER: f64 = 0.13;
/// Paper within a stroke is where the pen skipped when it is no larger than this, square millimetres.
const HOLE: f64 = 0.09;
/// No pen leaves so little, square millimetres.
const SPECK: f64 = 0.03;

/// The part of a straightened sheet that is written in: how dark it is, `px` pixels to the millimetre.
#[derive(Debug, Clone)]
pub(crate) struct Patch {
    dark: Grey,
    px: f64,
    area: Area,
    /// Pixels along its left side, top, right side and bottom where nothing is taken for ink.
    sides: [usize; 4],
}

/// Lines of the paper across a picture, all of them level.
struct Ruled<'a> {
    dark: &'a Grey,
    px: f64,
    /// From the top, millimetres.
    lines: &'a [f64],
    /// Pixels at the left and at the right that tell nothing about them.
    sides: (usize, usize),
}

/// What is known of a whole sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Level {
    /// How much light its ink takes, 0 to 255.
    pub(crate) ink: f64,
    /// How much light its guide lines take.
    pub(crate) line: Line,
}

/// How much light a guide line takes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Line {
    /// In its middle, 0 to 255.
    dark: f64,
    /// All across it, summed up over its pixels.
    across: f64,
}

impl Line {
    /// The usual line of a sheet with these cells.
    pub(crate) fn usual(patches: &[Patch]) -> Self {
        let lines: Vec<Self> = patches.iter().flat_map(Patch::lines).collect();
        let middle = |of: fn(&Self) -> f64| {
            let mut all: Vec<f64> = lines.iter().map(of).collect();
            all.sort_by(f64::total_cmp);
            all.get(all.len() / 2).copied().unwrap_or(0.0)
        };
        Self { dark: middle(|l| l.dark), across: middle(|l| l.across) }
    }
}

/// A guide line in a patch.
struct Found {
    /// The rows around it.
    rows: std::ops::Range<usize>,
    /// How much light it takes in each of them.
    dark: Vec<f32>,
    /// The row of its middle.
    middle: usize,
    /// How dark the paper is there.
    paper: f32,
}

/// Ink that hangs together.
pub(crate) struct Piece {
    pub(crate) skeleton: Skeleton,
    /// Where the skeleton's picture begins, in fine pixels of the patch.
    pub(crate) at: Xy,
    /// Its size without the room around it, and its area, fine pixels.
    pub(crate) width: f64,
    pub(crate) height: f64,
    pub(crate) area: f64,
    /// How far it comes into the cell, fine pixels, if it comes from beyond its sides.
    pub(crate) enters: Option<f64>,
    /// Whether it belongs to a letter beside this one.
    pub(crate) foreign: bool,
}

/// The ink of a cell.
pub(crate) struct Ink {
    pub(crate) pieces: Vec<Piece>,
    /// How much light it takes on the whole, 0 to 255.
    pub(crate) level: f64,
    fine: Grey,
    limit: f64,
}

impl Ink {
    /// Whether there is at least a trace of ink at a place, in fine pixels of the patch.
    pub(crate) fn faint(&self, (x, y): Xy) -> bool {
        let (x, y) = (x.round().max(0.0) as usize, y.round().max(0.0) as usize);
        x < self.fine.width() && y < self.fine.height() && f64::from(self.fine.at(x, y)) > 0.4 * self.limit
    }
}

impl Patch {
    /// Of a place for a letter.
    pub(crate) fn of(dark: &Grey, px: f64, area: Area) -> Self {
        let at = |mm: f64| (mm * px).round() as usize;
        let sides = area.sides.map(|side| (side * px).ceil() as usize);
        Self { dark: dark.cropped(at(area.x), at(area.y), at(area.width), at(area.height)), px, area, sides }
    }

    pub(crate) fn area(&self) -> &Area {
        &self.area
    }

    /// Counts how dark the patch is away from all lines.
    pub(crate) fn count(&self, counts: &mut [usize; 256]) {
        let (width, height) = (self.dark.width(), self.dark.height());
        let [left, top, right, bottom] = self.sides;
        let off = |lines: &[f64], v: usize| !lines.iter().any(|&line| band(line, self.px).contains(&v));
        let columns: Vec<usize> = (left..width - right).filter(|&x| off(&self.area.upright, x)).collect();
        for y in (top..height - bottom).filter(|&y| off(&self.area.level, y)) {
            let row = self.dark.row(y);
            for &x in &columns {
                counts[usize::from(row[x])] += 1;
            }
        }
    }

    /// How much light each of the lines takes.
    fn lines(&self) -> Vec<Line> {
        let [left, top, right, bottom] = self.sides;
        let level = Ruled { dark: &self.dark, px: self.px, lines: &self.area.level, sides: (left, right) };
        let mut out = level.usual();
        if !self.area.upright.is_empty() {
            let turned = self.dark.transposed();
            out.extend(Ruled { dark: &turned, px: self.px, lines: &self.area.upright, sides: (top, bottom) }.usual());
        }
        out
    }

    /// The patch without the lines of the paper and without its sides.
    fn cleared(&self, level: Level) -> Grey {
        let (width, height) = (self.dark.width(), self.dark.height());
        let [left, top, right, bottom] = self.sides;
        let mut out: Vec<f32> = self.dark.pixels().iter().map(|&v| f32::from(v)).collect();
        // lines that cross are pale ones of a notebook: where they do, neither can be told from ink by its width
        let pale = !self.area.upright.is_empty() || level.line.dark < 0.33 * level.ink;
        Ruled { dark: &self.dark, px: self.px, lines: &self.area.level, sides: (left, right) }.clear(&mut out, level, pale);
        if !self.area.upright.is_empty() {
            let turned = self.dark.transposed();
            let mut on_side = transposed(&out, width);
            Ruled { dark: &turned, px: self.px, lines: &self.area.upright, sides: (top, bottom) }.clear(
                &mut on_side,
                level,
                pale,
            );
            out = transposed(&on_side, height);
        }
        for (i, v) in out.iter_mut().enumerate() {
            let (x, y) = (i % width, i / width);
            if x < left || y < top || x + right >= width || y + bottom >= height {
                *v = 0.0;
            }
        }
        Grey::new(width, height, out.into_iter().map(|v| (v + 0.5) as u8).collect())
    }

    /// Its ink.
    pub(crate) fn ink(&self, level: Level) -> Ink {
        let clear = self.cleared(level);
        let (width, height) = (clear.width() * FINER, clear.height() * FINER);
        let fine = clear.resized(width, height, Filter::Bicubic).gaussian_blur(1.0);
        // the edge of a stroke is where half of its ink is
        let mut counts = [0; 256];
        fine.pixels().iter().filter(|&&v| f64::from(v) > 0.4 * level.ink).for_each(|&v| counts[usize::from(v)] += 1);
        let own = f64::from(tone_at(&counts, 0.75));
        let limit = (0.5 * own).clamp(0.35 * level.ink, 0.6 * level.ink);
        let px = self.px * FINER as f64;
        let mut ink: Vec<bool> = fine.pixels().iter().map(|&v| f64::from(v) > limit).collect();
        let paper: Vec<bool> = ink.iter().map(|v| !v).collect();
        for hole in blobs(&paper, width).iter().filter(|b| (b.area as f64) < HOLE * px * px) {
            hole.runs.iter().for_each(|&(y, a, b)| ink[y * width + a..y * width + b].fill(true));
        }
        let [left, top, right, bottom] = self.sides.map(|side| (side * FINER) as f64 + 3.0);
        let (right, bottom) = (width as f64 - right, height as f64 - bottom);
        let found = blobs(&ink, width).into_iter().filter(|b| b.area as f64 >= SPECK * px * px);
        let pieces = found.map(|b| {
            /// Paper around a piece, so that thinning sees where it ends.
            const ROOM: usize = 2;
            let (w, h) = (b.width() + 2 * ROOM, b.height() + 2 * ROOM);
            let mut own = vec![false; w * h];
            for &(y, from, to) in &b.runs {
                let row = (y - b.top + ROOM) * w + ROOM;
                own[row + from - b.left..row + to - b.left].fill(true);
            }
            let from_beyond = [
                ((b.left as f64) < left).then_some(b.right as f64 - left),
                ((b.top as f64) < top).then_some(b.bottom as f64 - top),
                (b.right as f64 > right).then_some(right - b.left as f64),
                (b.bottom as f64 > bottom).then_some(bottom - b.top as f64),
            ];
            Piece {
                skeleton: Skeleton::of(Mask::new(w, h, own)),
                at: (b.left as f64 - ROOM as f64, b.top as f64 - ROOM as f64),
                width: b.width() as f64,
                height: b.height() as f64,
                area: b.area as f64,
                enters: from_beyond.into_iter().flatten().reduce(f64::max),
                foreign: !self.area.owns(((b.left + b.right) as f64 / 2.0 / px, (b.top + b.bottom) as f64 / 2.0 / px)),
            }
        });
        Ink { pieces: pieces.collect(), level: own, fine, limit }
    }

    /// The patch as it looks: ink dark on white paper.
    pub(crate) fn picture(&self) -> Grey {
        Grey::new(self.dark.width(), self.dark.height(), self.dark.pixels().iter().map(|&v| 255 - v).collect())
    }
}

/// The rows around a line.
fn band(line: f64, px: f64) -> std::ops::Range<usize> {
    ((line - GUIDE) * px) as usize..((line + GUIDE) * px) as usize + 1
}

/// Rows made columns.
fn transposed(values: &[f32], width: usize) -> Vec<f32> {
    let height = values.len() / width;
    (0..values.len()).map(|i| values[(i % height) * width + i / height]).collect()
}

impl Ruled<'_> {
    /// A line as it is where no letter covers it, which is so in a good part of the width.
    fn guide(&self, line: f64) -> Found {
        let rows = band(line, self.px);
        let usual = |y: usize| {
            let mut row = self.dark.row(y)[self.sides.0..self.dark.width() - self.sides.1].to_vec();
            let at = row.len() * 3 / 10;
            f32::from(*row.select_nth_unstable(at).1)
        };
        let mut dark: Vec<f32> = rows.clone().map(usual).collect();
        let paper = dark[0].min(dark[dark.len() - 1]);
        dark.iter_mut().for_each(|v| *v = (*v - paper).max(0.0));
        let middle = (0..dark.len()).max_by(|&a, &b| dark[a].total_cmp(&dark[b])).unwrap_or(0) + rows.start;
        Found { rows, dark, middle, paper }
    }

    /// The rows of a dark line in a column, and how much light they take: it does not run quite straight.
    fn across(&self, line: &Found, x: usize) -> (std::ops::Range<usize>, f64) {
        let reach = (REACH * self.px).round() as usize;
        let rows = |middle: usize| middle - reach..middle + reach + 1;
        let taken =
            |rows: std::ops::Range<usize>| rows.map(|y| f64::from(f32::from(self.dark.at(x, y)) - line.paper)).sum::<f64>();
        let middle = [line.middle, line.middle - 1, line.middle + 1]
            .into_iter()
            .reduce(|best, y| if taken(y - 1..y + 2) > 1.02 * taken(best - 1..best + 2) { y } else { best })
            .unwrap_or(line.middle);
        (rows(middle), taken(rows(middle)))
    }

    /// How much light a line takes across itself where no letter covers it.
    fn alone(&self, line: &Found) -> f64 {
        let mut all: Vec<f64> = (self.sides.0..self.dark.width() - self.sides.1).map(|x| self.across(line, x).1).collect();
        let at = all.len() * 3 / 10;
        *all.select_nth_unstable_by(at, f64::total_cmp).1
    }

    /// How much light each of them takes.
    fn usual(&self) -> Vec<Line> {
        let lines = self.lines.iter().map(|&line| self.guide(line));
        lines.map(|l| Line { dark: f64::from(l.dark[l.middle - l.rows.start]), across: self.alone(&l) }).collect()
    }

    /// Takes them away.
    fn clear(&self, out: &mut [f32], level: Level, pale: bool) {
        let width = self.dark.width();
        for &line in self.lines {
            let line = self.guide(line);
            if pale {
                // light passes the line and then the ink: what the line took is given back, though never more than the
                // lines of this sheet take, for a long stroke along it looks like the line itself
                let most = 1.5 * level.line.dark as f32;
                for (y, dark) in line.rows.zip(&line.dark) {
                    let kept = 1.0 - dark.min(most) / 255.0;
                    for v in &mut out[y * width..(y + 1) * width] {
                        *v = (255.0 - (255.0 - *v) / kept).max(0.0);
                    }
                }
                continue;
            }
            // The line is as dark as ink: where there is more than of the line alone the pen went over it, and all of it
            // is kept there. The lines letters stand on can print thicker than the others, so the clear part of this
            // one is measured instead of taking its width for handwriting.
            let alone = self.alone(&line).max(0.5 * level.line.across).min(2.0 * level.line.across.max(0.0));
            for x in 0..width {
                let (rows, taken) = self.across(&line, x);
                if taken - alone < OVER * self.px * level.ink {
                    rows.for_each(|y| out[y * width + x] = 0.0);
                }
            }
        }
    }
}
