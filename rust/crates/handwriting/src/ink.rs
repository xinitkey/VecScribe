//! The ink of one cell: without the lines of the form, without specks, as pieces that hang together.

use vecscribe_imaging::{Filter, Grey, Mask};

use crate::area::{Area, Owners};
use crate::blobs::{Blob, blobs};
use crate::fit::Shot;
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
/// And it leaves so much of its ink beside the line, no farther than this along it, millimetres.
const INK_BESIDE: f64 = 0.16;
const NEAR_INK: f64 = 0.3;
/// A line broader than this, millimetres, and no darker is one that the photo has spread.
const SPREAD: f64 = 0.4;
const SPREAD_DARK: f64 = 130.0;
/// So far to both sides of its middle it is looked at, millimetres.
const BROAD: f64 = 0.55;
/// Paper within a stroke is where the pen skipped when it is no larger than this, square millimetres.
const HOLE: f64 = 0.05;
/// How far a photo spreads the edges of strokes, millimetres, and how much of that is taken back.
const BLURRED: f64 = 0.28;
const CLEARER: f64 = 1.5;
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
    /// How far the tones of its paper are from each other: the deviation, 0 to 255.
    pub(crate) noise: f64,
    /// How much light its guide lines take.
    pub(crate) line: Line,
}

/// The least darkness taken for ink before the ink of the sheet is known, 0 to 255.
const LEAST_INK: f64 = 38.0;
/// A sheet with less ink than this is empty, square millimetres.
const NOTHING: f64 = 0.4;

impl Level {
    /// Of a sheet with these patches; none when there is no ink.
    pub(crate) fn of(patches: &[Patch]) -> Option<Self> {
        let px = patches.first()?.px;
        let mut counts = [0; 256];
        patches.iter().for_each(|p| p.count(&mut counts));
        // the paper is most of it; what is far darker than its own noise is ink
        let paper = f64::from(tone_at(&counts, 0.5));
        let noise = f64::from(tone_at(&counts, 0.84)) - paper;
        let least = (paper + 5.0 * noise).max(LEAST_INK);
        counts.iter_mut().enumerate().filter(|(tone, _)| (*tone as f64) < least).for_each(|(_, n)| *n = 0);
        let enough = counts.iter().sum::<usize>() as f64 > NOTHING * px * px;
        enough.then(|| Self { ink: f64::from(tone_at(&counts, 0.7)), line: Line::usual(patches), noise })
    }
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
    /// Whether a small photo has spread it.
    fn spread(self, px: f64) -> bool {
        self.dark < SPREAD_DARK && self.across > SPREAD * px * self.dark
    }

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
    /// How far it falls from one column to the next, pixels: the sheet does not lie quite flat.
    slope: f64,
    /// The column where it is in its rows.
    from: f64,
}

impl Found {
    /// How far it is below its rows in a column, pixels.
    fn below(&self, x: usize) -> f64 {
        self.slope * (x as f64 - self.from)
    }

    /// How much light it takes at a pixel.
    fn at(&self, x: usize, y: usize) -> f32 {
        let row = y as f64 - self.below(x) - self.rows.start as f64;
        let (first, on) = (row.floor(), row.fract().rem_euclid(1.0) as f32);
        let of = |i: f64| if i < 0.0 { 0.0 } else { self.dark.get(i as usize).copied().unwrap_or(0.0) };
        of(first) * (1.0 - on) + of(first + 1.0) * on
    }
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
    /// How much light it takes where it is darkest, 0 to 255.
    pub(crate) dark: f64,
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

    /// Whether the lines of the paper are looked through, and not told from ink by their width.
    fn pale(&self, level: Level) -> bool {
        // where the lines of a notebook cross, neither can be told from ink by its width, and neither can be a line in a
        // small photo, which spreads it until it is broad and pale
        !self.area.upright.is_empty() || level.line.dark < 0.33 * level.ink || level.line.spread(self.px)
    }

    /// The lines of the paper a stroke can hide under, for they are as dark as ink: how far they are from the top, pixels.
    pub(crate) fn hiding(&self, level: Level) -> Vec<f64> {
        if self.pale(level) { Vec::new() } else { self.area.level.iter().map(|line| line * self.px).collect() }
    }

    /// Whether some ink is what is left of a line of the paper: it lies along one, and is pale.
    pub(crate) fn left_of_line(&self, level: Level, piece: &Piece) -> bool {
        let px = self.px * FINER as f64;
        if !self.pale(level) || piece.height.min(piece.width) > 0.8 * px {
            return false;
        }
        let middle = (piece.at.0 + 2.0 + piece.width / 2.0, piece.at.1 + 2.0 + piece.height / 2.0);
        let on = |lines: &[f64], at: f64| lines.iter().any(|line| (line * px - at).abs() < 0.35 * px);
        let along = if piece.width > piece.height { on(&self.area.level, middle.1) } else { on(&self.area.upright, middle.0) };
        along && piece.dark < 0.7 * level.ink
    }

    /// The patch without the lines of the paper and without its sides.
    pub(crate) fn cleared(&self, level: Level) -> Grey {
        let (width, height) = (self.dark.width(), self.dark.height());
        let [left, top, right, bottom] = self.sides;
        let mut out: Vec<f32> = self.dark.pixels().iter().map(|&v| f32::from(v)).collect();
        let (pale, squares) = (self.pale(level), !self.area.upright.is_empty());
        Ruled { dark: &self.dark, px: self.px, lines: &self.area.level, sides: (left, right) }
            .clear(&mut out, level, pale, squares);
        if !self.area.upright.is_empty() {
            let turned = self.dark.transposed();
            let mut on_side = transposed(&out, width);
            Ruled { dark: &turned, px: self.px, lines: &self.area.upright, sides: (top, bottom) }.clear(
                &mut on_side,
                level,
                pale,
                squares,
            );
            out = transposed(&on_side, height);
        }
        let paper = self.paper();
        unfolded(&mut out, paper.as_deref(), width, (left, right), level);
        let mut on_side = transposed(&out, width);
        let paper = paper.map(|paper| transposed(&paper, width));
        unfolded(&mut on_side, paper.as_deref(), height, (top, bottom), level);
        let mut out = transposed(&on_side, height);
        for (i, v) in out.iter_mut().enumerate() {
            let (x, y) = (i % width, i / width);
            if x < left || y < top || x + right >= width || y + bottom >= height {
                *v = 0.0;
            }
        }
        Grey::new(width, height, out.into_iter().map(|v| (v + 0.5) as u8).collect())
    }

    /// Which pixels are paper and not near any ink, if it is known whose ink is where.
    fn paper(&self) -> Option<Vec<bool>> {
        /// So far from ink a pixel can still be darker for it, millimetres.
        const NEAR: f64 = 0.35;
        let map = &self.area.owners.as_ref()?.map;
        let (width, height, near) = (self.dark.width(), self.dark.height(), (NEAR * self.px).ceil() as usize);
        let mut out = vec![true; width * height];
        for y in 0..height.min(map.height()) {
            for x in (0..width.min(map.width())).filter(|&x| map.at(x, y) > 0) {
                for row in y.saturating_sub(near)..(y + near + 1).min(height) {
                    out[row * width + x.saturating_sub(near)..row * width + (x + near + 1).min(width)].fill(false);
                }
            }
        }
        Some(out)
    }

    /// Its ink.
    pub(crate) fn ink(&self, level: Level) -> Ink {
        self.ink_from(level, 0.5)
    }

    /// Its ink, when the edge of a stroke is where this share of it is: with a larger one what is narrowly open stays so, with
    /// a smaller one pale strokes hang together.
    pub(crate) fn ink_from(&self, level: Level, share: f64) -> Ink {
        let clear = self.cleared(level);
        let (width, height) = (clear.width() * FINER, clear.height() * FINER);
        let fine = clear.resized(width, height, Filter::Bicubic).gaussian_blur(1.0);
        // a small loop is pale inside, for the photo blurs its sides into one another
        let wide = fine.gaussian_blur((BLURRED * self.px * FINER as f64) as f32);
        let clearer = |(&v, &around): (&u8, &u8)| {
            let (v, around) = (f64::from(v), f64::from(around));
            (v + CLEARER * (v - around)).clamp(0.0, 255.0) as u8
        };
        let fine = Grey::new(width, height, fine.pixels().iter().zip(wide.pixels()).map(clearer).collect());
        // the edge of a stroke is where half of its ink is
        let mut counts = [0; 256];
        fine.pixels().iter().filter(|&&v| f64::from(v) > 0.4 * level.ink).for_each(|&v| counts[usize::from(v)] += 1);
        let own = f64::from(tone_at(&counts, 0.75));
        let limit = (share * own).clamp(0.7 * share * level.ink, 1.2 * share * level.ink);
        let px = self.px * FINER as f64;
        let mut ink: Vec<bool> = fine.pixels().iter().map(|&v| f64::from(v) > limit).collect();
        let paper: Vec<bool> = ink.iter().map(|v| !v).collect();
        for hole in blobs(&paper, width).iter().filter(|b| (b.area as f64) < HOLE * px * px) {
            hole.runs.iter().for_each(|&(y, a, b)| ink[y * width + a..y * width + b].fill(true));
        }
        let [left, top, right, bottom] = self.sides.map(|side| (side * FINER) as f64 + 3.0);
        let (right, bottom) = (width as f64 - right, height as f64 - bottom);
        let found = self.parted(blobs(&ink, width), width);
        let found = found.into_iter().filter(|b| b.area as f64 >= SPECK * px * px);
        let darkest = |runs: &[(usize, usize, usize)]| {
            let tones = runs.iter().flat_map(|&(y, a, b)| (a..b).map(move |x| (x / FINER, y / FINER)));
            f64::from(tones.map(|(x, y)| clear.at(x, y)).max().unwrap_or(0))
        };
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
                dark: darkest(&b.runs),
                enters: from_beyond.into_iter().flatten().reduce(f64::max),
                foreign: !self.area.owns(&b.runs, FINER),
            }
        });
        Ink { pieces: pieces.collect(), level: own, fine, limit }
    }

    /// The pieces of ink in rows of `width` fine pixels, those cut in which this letter touches another one.
    fn parted(&self, pieces: Vec<Blob>, width: usize) -> Vec<Blob> {
        /// So far around its ink a stroke is still dark, millimetres.
        const EDGE: f64 = 0.35;
        let Some(Owners { own, map }) = &self.area.owners else { return pieces };
        let reach = (EDGE * self.px).ceil() as isize;
        // the letter whose ink is nearest
        let whose = |x: usize, y: usize| {
            let (x, y) = ((x / FINER) as isize, (y / FINER) as isize);
            let inside = |(dx, dy): &(isize, isize)| {
                (0..map.width() as isize).contains(&(x + dx)) && (0..map.height() as isize).contains(&(y + dy))
            };
            let at = |(dx, dy): (isize, isize)| (dx * dx + dy * dy, map.at((x + dx) as usize, (y + dy) as usize));
            let (_, here) = Some((0, 0)).filter(inside).map(at)?;
            if here > 0 {
                return Some(here);
            }
            let around = (-reach..=reach).flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)));
            around.filter(inside).map(at).filter(|&(far, of)| of > 0 && far <= reach * reach).min().map(|(_, of)| of)
        };
        let mut out = Vec::new();
        for piece in pieces {
            let (mine, others) = self.area.shared(&piece.runs, FINER);
            if mine == 0 || others == 0 {
                out.push(piece);
                continue;
            }
            let height = piece.bottom;
            let (mut ours, mut theirs) = (vec![false; width * height], vec![false; width * height]);
            for &(y, a, b) in &piece.runs {
                for x in a..b {
                    let of = if whose(x, y).is_none_or(|of| of == *own) { &mut ours } else { &mut theirs };
                    of[y * width + x] = true;
                }
            }
            out.extend(blobs(&ours, width));
            out.extend(blobs(&theirs, width));
        }
        out
    }

    /// What the pen is followed through: the ink without the lines of the paper, and without the pieces that are no lines of
    /// this letter.
    pub(crate) fn shot(&self, level: Level, ink: &Ink, is_line: &[bool]) -> Shot {
        /// So far around another piece nothing is looked at, millimetres.
        const AROUND: f64 = 0.35;
        const AROUND_LETTER: f64 = 0.9;
        let clear = self.cleared(level);
        let (width, height) = (clear.width(), clear.height());
        let reach = (AROUND * self.px).ceil() as isize;
        let mut others = vec![false; width * height];
        let mut own = vec![false; width * height];
        for (piece, &line) in ink.pieces.iter().zip(is_line) {
            let map = if line { &mut own } else { &mut others };
            let (left, top) = (piece.at.0 / FINER as f64, piece.at.1 / FINER as f64);
            for y in top as usize..(top + piece.height / FINER as f64 + 3.0) as usize {
                for x in left as usize..(left + piece.width / FINER as f64 + 3.0) as usize {
                    let at = ((x * FINER) as f64 - piece.at.0, (y * FINER) as f64 - piece.at.1);
                    if x < width && y < height && piece.skeleton.inked(at) {
                        map[y * width + x] = true;
                    }
                }
            }
        }
        let near = |map: &[bool], x: usize, y: usize, reach: isize| {
            (-reach..=reach).any(|dy| {
                (-reach..=reach).any(|dx| {
                    let (x, y) = (x as isize + dx, y as isize + dy);
                    dx * dx + dy * dy <= reach * reach
                        && (0..width as isize).contains(&x)
                        && (0..height as isize).contains(&y)
                        && map[y as usize * width + x as usize]
                })
            })
        };
        // only the letter with a little paper around it
        let room = (AROUND_LETTER * self.px) as usize;
        let inked = || (0..own.len()).filter(|&i| own[i]);
        let (left, right) = (inked().map(|i| i % width).min().unwrap_or(0), inked().map(|i| i % width).max().unwrap_or(0));
        let (top, bottom) = (inked().next().unwrap_or(0) / width, inked().next_back().unwrap_or(0) / width);
        let columns = left.saturating_sub(room)..(right + room + 1).min(width);
        let rows = top.saturating_sub(room)..(bottom + room + 1).min(height);
        let all = || rows.clone().flat_map(|y| columns.clone().map(move |x| (x, y)));
        // where there was a line of the paper it is less sure what is ink
        let unsure = (level.line.dark / level.ink).min(1.0) as f32;
        let (broad, share) = if level.line.spread(self.px) { (BROAD, 0.85) } else { (REACH, 0.7) };
        let on = |lines: &[f64], v: usize| lines.iter().any(|line| (line * self.px - v as f64).abs() < broad * self.px);
        let sure = |x: usize, y: usize| {
            if on(&self.area.level, y) || on(&self.area.upright, x) { 1.0 - share * unsure } else { 1.0 }
        };
        let weight = all().map(|(x, y)| if !near(&others, x, y, reach) || near(&own, x, y, 2) { sure(x, y) } else { 0.0 });
        let weight = weight.collect();
        // the paper around it is not quite white
        let mut tones: Vec<u8> = all().filter(|&(x, y)| !own[y * width + x]).map(|(x, y)| clear.at(x, y)).collect();
        tones.sort_unstable();
        let paper = f32::from(tones.get(tones.len() / 2).copied().unwrap_or(0));
        let seen = all().map(|(x, y)| (f32::from(clear.at(x, y)) - paper) / level.ink as f32).collect();
        Shot::new((columns.start, rows.start), columns.len(), rows.len(), seen, weight)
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
fn transposed<T: Copy>(values: &[T], width: usize) -> Vec<T> {
    let height = values.len() / width;
    (0..values.len()).map(|i| values[(i % height) * width + i / height]).collect()
}

/// Takes away what is a little dark all the way across, as where the sheet was folded; `paper` are the pixels without ink.
fn unfolded(dark: &mut [f32], paper: Option<&[bool]>, width: usize, sides: (usize, usize), level: Level) {
    /// Strokes hardly ever leave so little of a row free of them.
    const FREE: f64 = 0.22;
    /// What can be seen of the paper says more, if it is this much of a row.
    const SEEN: f64 = 0.08;
    let mut tones = Vec::with_capacity(width);
    let mut at = |row: &[f32], paper: Option<&[bool]>, share: f64| {
        tones.clear();
        let within = sides.0..width - sides.1;
        tones.extend(within.clone().filter(|&x| paper.is_none_or(|paper| paper[x])).map(|x| row[x]));
        let place = (tones.len() as f64 * share) as usize;
        (tones.len() as f64 > SEEN * within.len() as f64).then(|| *tones.select_nth_unstable_by(place, f32::total_cmp).1)
    };
    for (y, row) in dark.chunks_exact_mut(width).enumerate() {
        let Some(fold) = at(row, None, FREE) else { continue };
        // a stem that stands on a line of the paper, and the letter under it with another one, are no fold
        let seen = paper.and_then(|paper| at(row, Some(&paper[y * width..(y + 1) * width]), 0.5));
        let fold = seen.map_or(fold, |seen| fold.min(1.2 * seen + 1.0));
        if fold > 1.0 {
            // it is hardly ever darker than ink, and a line of the paper in it was taken away before
            let kept = 1.0 - fold.min(level.ink as f32) / 255.0;
            row.iter_mut().for_each(|v| *v = (255.0 - (255.0 - *v) / kept).max(0.0));
        }
    }
}

impl Ruled<'_> {
    /// A line as it is where no letter covers it, which is so in a good part of the width.
    fn guide(&self, line: f64) -> Found {
        /// It rises or falls by no more, a share of its length, and in so many steps this is looked at.
        const STEEPEST: f64 = 0.05;
        const STEPS: i32 = 10;
        let rows = band(line, self.px);
        let columns = self.sides.0..self.dark.width() - self.sides.1;
        let from = (columns.start + columns.end) as f64 / 2.0;
        let last = self.dark.height() - 1;
        let mut row = Vec::with_capacity(columns.len());
        // how dark a row is that falls so
        let mut usual = |y: usize, slope: f64| {
            row.clear();
            row.extend(columns.clone().map(|x| {
                let at = (y as f64 + slope * (x as f64 - from)).clamp(0.0, last as f64);
                let (upper, on) = (at as usize, at.fract() as f32);
                f32::from(self.dark.at(x, upper)) * (1.0 - on) + f32::from(self.dark.at(x, (upper + 1).min(last))) * on
            }));
            let at = row.len() * 3 / 10;
            *row.select_nth_unstable_by(at, f32::total_cmp).1
        };
        let middle = rows.start + rows.len() / 2;
        let near = (REACH * self.px).ceil() as usize;
        let mut darkest = |slope: f64| (middle - near..=middle + near).map(|y| usual(y, slope)).fold(0.0, f32::max);
        // a line that is quite straight looks as dark on ways that are a little askew: the level one is preferred
        let slopes = (0..=STEPS).flat_map(|i| [i, -i]).map(|i| STEEPEST * f64::from(i) / f64::from(STEPS));
        let (slope, _) = slopes
            .map(|slope| (slope, darkest(slope)))
            .fold((0.0, 0.0), |best: (f64, f32), it| if it.1 > 1.03 * best.1 + 0.5 { it } else { best });
        let mut dark: Vec<f32> = rows.clone().map(|y| usual(y, slope)).collect();
        let paper = dark[0].min(dark[dark.len() - 1]);
        dark.iter_mut().for_each(|v| *v = (*v - paper).max(0.0));
        let middle = (0..dark.len()).max_by(|&a, &b| dark[a].total_cmp(&dark[b])).unwrap_or(0) + rows.start;
        Found { rows, dark, middle, paper, slope, from }
    }

    /// The rows of a dark line in a column, and how much light they take: it does not run quite straight.
    fn across(&self, line: &Found, x: usize, reach: f64) -> (std::ops::Range<usize>, f64) {
        let reach = (reach * self.px).round() as usize;
        let rows = |middle: usize| middle - reach..middle + reach + 1;
        let taken =
            |rows: std::ops::Range<usize>| rows.map(|y| f64::from(f32::from(self.dark.at(x, y)) - line.paper)).sum::<f64>();
        let most = self.dark.height() - reach - 3;
        let middle = ((line.middle as f64 + line.below(x)).round() as usize).clamp(reach + 2, most.max(reach + 2));
        let middle = [middle, middle - 1, middle + 1]
            .into_iter()
            .reduce(|best, y| if taken(y - 1..y + 2) > 1.02 * taken(best - 1..best + 2) { y } else { best })
            .unwrap_or(middle);
        (rows(middle), taken(rows(middle)))
    }

    /// How much light a line takes across itself where no letter covers it.
    fn alone(&self, line: &Found, reach: f64) -> f64 {
        let mut all: Vec<f64> = (self.sides.0..self.dark.width() - self.sides.1).map(|x| self.across(line, x, reach).1).collect();
        let at = all.len() * 3 / 10;
        *all.select_nth_unstable_by(at, f64::total_cmp).1
    }

    /// How much light each of them takes.
    fn usual(&self) -> Vec<Line> {
        let lines = self.lines.iter().map(|&line| self.guide(line));
        lines.map(|l| Line { dark: f64::from(l.dark[l.middle - l.rows.start]), across: self.alone(&l, REACH) }).collect()
    }

    /// Takes them away.
    fn clear(&self, out: &mut [f32], level: Level, pale: bool, squares: bool) {
        let width = self.dark.width();
        for &line in self.lines {
            let mut line = self.guide(line);
            if pale {
                // light passes the line and then the ink: what the line took is given back, though never more than the
                // lines of this sheet take, for a long stroke along it looks like the line itself
                // of the lines of the form those that letters stand on are the thickest
                let most = if squares { 1.5 } else { 2.5 } * level.line.dark as f32;
                let peak = line.dark.iter().copied().fold(0.0, f32::max);
                if !squares && peak > most {
                    // a stroke lies on most of it: it takes no more itself than the others do
                    line.dark.iter_mut().for_each(|v| *v *= level.line.dark as f32 / peak);
                }
                let falls = line.below(width).abs().ceil() as usize + 1;
                for y in line.rows.start.saturating_sub(falls)..(line.rows.end + falls).min(self.dark.height()) {
                    for (x, v) in out[y * width..(y + 1) * width].iter_mut().enumerate() {
                        let kept = 1.0 - line.at(x, y).min(most) / 255.0;
                        *v = (255.0 - (255.0 - *v) / kept).max(0.0);
                    }
                }
                // a small photo shows the line of a form now narrow and dark, now broad and pale. All across it takes as much
                // light everywhere, but where the pen went over it
                if !squares && level.line.spread(self.px) {
                    let alone = self.alone(&line, BROAD).min(2.5 * level.line.across);
                    let columns: Vec<_> = (0..width).map(|x| self.across(&line, x, BROAD)).collect();
                    let (written, free): (Vec<usize>, Vec<usize>) =
                        (0..width).partition(|&x| columns[x].1 - alone >= OVER * self.px * level.ink);
                    // how dark it is on the way across, as it is seen where nothing is written; what is called the paper
                    // beside such a line is still darkened by it
                    let within = |x: &&usize| (self.sides.0..width - self.sides.1).contains(*x);
                    let count = free.iter().filter(within).count().max(1) as f32;
                    let mean = |i: usize| {
                        let all = free.iter().filter(within).map(|&x| f32::from(self.dark.at(x, columns[x].0.start + i)));
                        all.sum::<f32>() / count
                    };
                    let own: Vec<f32> = (0..columns[0].0.len()).map(mean).collect();
                    for x in free {
                        columns[x].0.clone().for_each(|y| out[y * width + x] = 0.0);
                    }
                    for x in written {
                        for (y, own) in columns[x].0.clone().zip(&own) {
                            let kept = 1.0 - own.min(200.0) / 255.0;
                            out[y * width + x] = (255.0 - (255.0 - f32::from(self.dark.at(x, y))) / kept).max(0.0);
                        }
                    }
                }
                continue;
            }
            // The line is as dark as ink: where there is more than of the line alone the pen went over it, and all of it
            // is kept there. The lines letters stand on can print thicker than the others, so the clear part of this
            // one is measured instead of taking its width for handwriting.
            let alone = self.alone(&line, REACH).max(0.5 * level.line.across).min(2.0 * level.line.across.max(0.0));
            // the pen also leaves ink beside the line
            let away = (REACH * self.px).round() + 2.0;
            let beside = |x: usize| {
                let middle = line.middle as f64 + line.below(x);
                [middle - away, middle + away].into_iter().any(|y| {
                    let y = y.round().clamp(0.0, self.dark.height() as f64 - 1.0) as usize;
                    f64::from(f32::from(self.dark.at(x, y)) - line.paper - line.at(x, y)) > INK_BESIDE * level.ink
                })
            };
            let beside: Vec<bool> = (0..width).map(beside).collect();
            let near = (NEAR_INK * self.px) as usize;
            for x in 0..width {
                let (rows, taken) = self.across(&line, x, REACH);
                let pen = beside[x.saturating_sub(near)..(x + near + 1).min(width)].contains(&true);
                if !pen || taken - alone < OVER * self.px * level.ink {
                    rows.for_each(|y| out[y * width + x] = 0.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::{Owners, Room};

    const PX: f64 = 12.0;
    const WIDE: usize = 240;
    const HIGH: usize = 240;

    /// A place for a letter, 20 mm each way, with lines of the paper that are drawn by `dark` as all else is.
    fn patch(level: Vec<f64>, upright: Vec<f64>, owners: Option<Owners>, dark: impl Fn(usize, usize) -> f64) -> Patch {
        let of = |i: usize| dark(i % WIDE, i / WIDE).clamp(0.0, 255.0) as u8;
        let room = Room { across: 20.0, above: 15.0, below: 5.0 };
        let (width, height) = (20.0, 20.0);
        let area =
            Area {
                ch: 'р', x: 0.0, y: 0.0, width, height, left: 0.0, line: 15.0, room, level, upright, sides: [0.0; 4], owners
            };
        Patch { dark: Grey::new(WIDE, HIGH, (0..WIDE * HIGH).map(of).collect()), px: PX, area, sides: [0; 4] }
    }

    /// What is seen of a line `spread` pixels wide at a distance from its middle.
    fn soft(off: f64, dark: f64, spread: f64) -> f64 {
        dark * (-(off / spread).powi(2) / 2.0).exp()
    }

    #[test]
    fn a_stem_along_a_line_of_the_paper_is_no_fold_and_a_fold_is_no_ink() {
        // the stem of this letter stands on a line of the paper, and that of the next one below it on the same
        let stem = |x: usize, y: usize| (58..=63).contains(&x) && ((20..130).contains(&y) || y > 150);
        let mut map = vec![0; WIDE * HIGH];
        (0..map.len()).filter(|i| stem(i % WIDE, i / WIDE)).for_each(|i| map[i] = if i / WIDE < 140 { 1 } else { 2 });
        let owners = Owners { own: 1, map: Grey::new(WIDE, HIGH, map) };
        let dark = |x: usize, y: usize| {
            let line = soft(x as f64 - 60.0, 40.0, 2.0);
            let fold = soft(x as f64 - 180.0, 60.0, 8.0);
            if stem(x, y) { 160.0 } else { line.max(fold) }
        };
        let level = Level { ink: 160.0, line: Line { dark: 40.0, across: 200.0 }, noise: 2.0 };
        let clear = patch(Vec::new(), vec![5.0], Some(owners), dark).cleared(level);
        assert!((30..120).all(|y| clear.at(60, y) > 110), "the stem is there: {}", clear.at(60, 80));
        assert!((0..HIGH).all(|y| clear.at(180, y) < 12), "and the fold is not: {}", clear.at(180, 80));
        assert!((132..148).all(|y| clear.at(60, y) < 25), "nor is the line between them: {}", clear.at(60, 140));
    }

    #[test]
    fn a_printed_line_that_the_photo_has_spread_leaves_nothing_beside_the_pen() {
        // a stroke comes down on the line and ends there; what is under its end is the line alone
        let dark = |x: usize, y: usize| {
            let line = soft(y as f64 - 180.0, 60.0, 7.0);
            let pen = if y < 176 { soft(x as f64 - 100.0, 100.0, 5.0) } else { 0.0 };
            255.0 - (255.0 - line) * (255.0 - pen) / 255.0
        };
        let level = Level { ink: 100.0, line: Line { dark: 60.0, across: 900.0 }, noise: 2.0 };
        assert!(level.line.spread(PX));
        let clear = patch(vec![15.0], Vec::new(), None, dark).cleared(level);
        assert!(clear.at(100, 150) > 85 && clear.at(100, 172) > 60, "{} {}", clear.at(100, 150), clear.at(100, 172));
        for x in 0..WIDE {
            assert!((178..200).all(|y| clear.at(x, y) < 14), "{x}: {:?}", (178..200).map(|y| clear.at(x, y)).max());
        }
    }
}
