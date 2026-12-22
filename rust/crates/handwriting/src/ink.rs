//! The ink of one cell: without the lines of the form, without specks, as pieces that hang together.

use vecscribe_imaging::{Filter, Grey, Mask};

use crate::blobs::blobs;
use crate::light::tone_at;
use crate::sheet::{CELL, Cell, GUIDES, STRIP};
use crate::trace::{Skeleton, Xy};

/// Pixels to the millimetre while the pen is followed, so many times those of the straightened sheet.
pub(crate) const FINER: usize = 2;
/// Along the sides of a cell nothing is taken for ink: the side itself is there, millimetres.
const SIDE: f64 = 0.55;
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
    /// Of a cell.
    pub(crate) fn of(dark: &Grey, px: f64, cell: &Cell) -> Self {
        let at = |mm: f64| (mm * px).round() as usize;
        Self { dark: dark.cropped(at(cell.x), at(cell.top()), at(CELL.0), at(CELL.1 - STRIP)), px }
    }

    /// The rows around a guide line.
    fn band(&self, guide: f64) -> std::ops::Range<usize> {
        ((guide - GUIDE) * self.px) as usize..((guide + GUIDE) * self.px) as usize + 1
    }

    /// Counts how dark the patch is away from all lines.
    pub(crate) fn count(&self, counts: &mut [usize; 256]) {
        let side = (SIDE * self.px).ceil() as usize;
        let (width, height) = (self.dark.width(), self.dark.height());
        for y in (side..height - side).filter(|y| !GUIDES.iter().any(|&g| self.band(g).contains(y))) {
            for &v in &self.dark.row(y)[side..width - side] {
                counts[usize::from(v)] += 1;
            }
        }
    }

    /// A guide line as it is where no letter covers it, which is so in a good part of the cell's width.
    fn guide(&self, guide: f64) -> Found {
        let side = (SIDE * self.px).ceil() as usize;
        let rows = self.band(guide);
        let usual = |y: usize| {
            let mut row = self.dark.row(y)[side..self.dark.width() - side].to_vec();
            let at = row.len() * 3 / 10;
            f32::from(*row.select_nth_unstable(at).1)
        };
        let mut dark: Vec<f32> = rows.clone().map(usual).collect();
        let paper = dark[0].min(dark[dark.len() - 1]);
        dark.iter_mut().for_each(|v| *v = (*v - paper).max(0.0));
        let middle = (0..dark.len()).max_by(|&a, &b| dark[a].total_cmp(&dark[b])).unwrap_or(0) + rows.start;
        Found { rows, dark, middle, paper }
    }

    /// The rows of a dark guide line in a column, and how much light they take: it does not run quite straight.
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

    /// How much light each of the guide lines takes.
    fn lines(&self) -> impl Iterator<Item = Line> {
        let side = (SIDE * self.px).ceil() as usize;
        GUIDES.into_iter().map(move |guide| {
            let line = self.guide(guide);
            let mut across: Vec<f64> = (side..self.dark.width() - side).map(|x| self.across(&line, x).1).collect();
            let at = across.len() * 3 / 10;
            let dark = f64::from(line.dark[line.middle - line.rows.start]);
            Line { dark, across: *across.select_nth_unstable_by(at, f64::total_cmp).1 }
        })
    }

    /// The patch without the guide lines and the sides of the cell.
    fn cleared(&self, level: Level) -> Grey {
        let (width, height) = (self.dark.width(), self.dark.height());
        let side = (SIDE * self.px).ceil() as usize;
        let mut out: Vec<f32> = self.dark.pixels().iter().map(|&v| f32::from(v)).collect();
        for guide in GUIDES {
            let line = self.guide(guide);
            if level.line.dark < 0.33 * level.ink {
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
            // the line is as dark as ink: where there is more than of the line alone the pen went over it, and all of it
            // is kept there
            // Baselines can print thicker than the other guides. Measure the clear part of this line
            // instead of treating the extra width as handwriting across the entire cell.
            let mut amounts: Vec<_> = (side..width - side).map(|x| self.across(&line, x).1).collect();
            let at = amounts.len() * 3 / 10;
            let local = *amounts.select_nth_unstable_by(at, f64::total_cmp).1;
            let guide_ink = local.max(0.5 * level.line.across).min(2.0 * level.line.across.max(0.0));
            for x in 0..width {
                let (rows, taken) = self.across(&line, x);
                if taken - guide_ink < OVER * self.px * level.ink {
                    rows.for_each(|y| out[y * width + x] = 0.0);
                }
            }
        }
        for (i, v) in out.iter_mut().enumerate() {
            let (x, y) = (i % width, i / width);
            if x < side || y < side || x + side >= width || y + side >= height {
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
        let side = (SIDE * self.px).ceil() * FINER as f64 + 3.0;
        let (right, bottom) = (width as f64 - side, height as f64 - side);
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
                ((b.left as f64) < side).then_some(b.right as f64 - side),
                ((b.top as f64) < side).then_some(b.bottom as f64 - side),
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
            }
        });
        Ink { pieces: pieces.collect(), level: own, fine, limit }
    }

    /// The patch as it looks: ink dark on white paper.
    pub(crate) fn picture(&self) -> Grey {
        Grey::new(self.dark.width(), self.dark.height(), self.dark.pixels().iter().map(|&v| 255 - v).collect())
    }
}
