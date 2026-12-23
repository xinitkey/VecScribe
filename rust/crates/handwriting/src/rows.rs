//! Where the letters of a squared sheet truly are. Few people count the squares: one leaves two lines between the rows,
//! another writes past the lines or a little askew. So the ink itself is looked at: what hangs together makes a letter,
//! letters side by side make a row, and the rows are told from one another by their order, by how many letters they have
//! and by how these look.

use vecscribe_imaging::Grey;

use crate::Sheet;
use crate::blobs::{Blob, blobs};
use crate::judge::has_dots;
use crate::looks::{Known, Look, known};
use crate::squared::{self, LETTER, SQUARE};

/// Ink smaller than this is dust, square millimetres.
const DUST: f64 = 0.05;
/// A letter is larger than this, millimetres; only a few signs are not.
const TINY: f64 = 1.3;
const TINY_SIGNS: &str = ".,:;-–°\"'~";
/// No letter is larger.
const HUGE: f64 = 17.0;
/// Half the width of a pen, millimetres.
const PEN: f64 = 0.25;
/// What it costs that a letter is not there, that a large piece of ink or a small one is nobody's.
const MISSING: f64 = 0.3;
const LEFT_OUT: f64 = 2.0;
const SPOT_LEFT_OUT: f64 = 0.4;
/// What it costs that a letter does not look at all like the one it is taken for, and what a millimetre costs between a row
/// and its usual place: the looks of a whole row tell more than where it is.
const UNLIKE: f64 = 2.5;
const ASIDE: f64 = 0.015;
/// How many times it is looked whether what hangs together is two letters, and how much better they must be read then.
const DOUBTS: usize = 24;
const CLEARLY: f64 = 0.3;
/// How much a letter is worth that is found only so.
const FOUND: f64 = 0.6;
/// What it costs that nothing is seen over a letter that has dots or a mark there.
const BARE: f64 = 0.7;
/// Signs of parts that may stand far apart.
const WIDE_APART: &str = "ыЫ%№«»\"≈=÷:;!?";

/// The left side, the top, the right side and the bottom of some ink, millimetres on the straightened sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bounds {
    pub(crate) left: f64,
    pub(crate) top: f64,
    pub(crate) right: f64,
    pub(crate) bottom: f64,
}

impl Bounds {
    fn of(blob: &Blob, px: f64) -> Self {
        let [left, top, right, bottom] = [blob.left, blob.top, blob.right, blob.bottom].map(|v| v as f64 / px);
        Self { left, top, right, bottom }
    }

    fn with(self, other: Self) -> Self {
        Self {
            left: self.left.min(other.left),
            top: self.top.min(other.top),
            right: self.right.max(other.right),
            bottom: self.bottom.max(other.bottom),
        }
    }

    fn width(&self) -> f64 {
        self.right - self.left
    }

    fn height(&self) -> f64 {
        self.bottom - self.top
    }

    /// Like a dash.
    fn flat(&self) -> bool {
        self.width() > 2.0 * self.height()
    }

    fn size(&self) -> f64 {
        self.width().max(self.height())
    }

    pub(crate) fn middle(&self) -> f64 {
        (self.left + self.right) / 2.0
    }

    /// How much paper is between two, across and down; less than nothing where they overlap.
    fn gaps(&self, other: &Self) -> (f64, f64) {
        (self.left.max(other.left) - self.right.min(other.right), self.top.max(other.top) - self.bottom.min(other.bottom))
    }
}

/// A letter of the sheet in its place.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Place {
    pub(crate) ch: char,
    /// Its ink; none if it was not written.
    pub(crate) ink: Option<Bounds>,
    /// Its middle, and the line it stands on.
    pub(crate) x: f64,
    pub(crate) line: f64,
}

/// What was found on a sheet.
pub(crate) struct Written {
    /// Every letter of the sheet in its order.
    pub(crate) places: Vec<Place>,
    /// For every pixel of the sheet whose ink it is: the number of the letter from 1, [`NOBODY`]'s, or 0 for paper.
    pub(crate) owners: Grey,
}

/// Two pieces of ink by their numbers: those of one letter, or of two that touch.
type Pair = (usize, usize);

/// Ink that belongs to no letter.
pub(crate) const NOBODY: u8 = u8::MAX;

/// Ink that may be a letter.
struct Mark {
    blobs: Vec<usize>,
    at: Bounds,
    /// The middle of its ink.
    x: f64,
    y: f64,
    look: Option<Look>,
}

impl Mark {
    fn tiny(&self) -> bool {
        self.at.size() < TINY
    }

    /// Whether it may be what is over this letter: little, and near.
    fn dots_of(&self, letter: &Self) -> bool {
        let (across, down) = self.at.gaps(&letter.at);
        self.at.height() < 0.5 * letter.at.height() && self.at.top < letter.at.top && across < 0.3 && down < 3.5
    }

    /// What it costs to take it for nobody's when most are of this size.
    fn left_out(&self, usual: f64) -> f64 {
        if self.at.size() < 0.35 * usual { SPOT_LEFT_OUT } else { LEFT_OUT }
    }
}

/// Where the columns are: the middle of the first one and how far they are apart, millimetres.
#[derive(Debug, Clone, Copy)]
struct Columns {
    first: f64,
    apart: f64,
}

/// A row of the sheet as it should be.
struct Wanted {
    /// The first of its letters among all, and how many there are.
    from: usize,
    count: usize,
    /// Where its line usually is.
    line: f64,
}

/// Which of one list goes with which of another.
type Pairs = Vec<(usize, usize)>;

/// Finds the letters: `clear` is the straightened sheet, `px` pixels to the millimetre, without the lines of the paper and
/// without the frame, and what is darker than `limit` in it is ink.
pub(crate) fn written(sheet: Sheet, clear: &Grey, limit: f64, px: f64) -> Written {
    let width = clear.width();
    let ink: Vec<bool> = clear.pixels().iter().map(|&v| f64::from(v) > limit).collect();
    let mut pieces = blobs(&ink, width);
    pieces.retain(|b| b.area as f64 > DUST * px * px);

    let letters: Vec<char> = sheet.characters().chars().collect();
    let known = known(&letters);
    let signs = letters.iter().any(|&ch| TINY_SIGNS.contains(ch));
    let all_bounds = |pieces: &[Blob]| -> Vec<Bounds> { pieces.iter().map(|b| Bounds::of(b, px)).collect() };
    // dots are put to their signs only when it is known how far the next row is
    let apart = signs.then(|| rows_apart(&marks(&pieces, &all_bounds(&pieces), px, None, &[]).0));
    let wanted = wanted(sheet);
    let read = |pieces: &[Blob], two: &[Pair]| {
        let (marks, too_large) = marks(pieces, &all_bounds(pieces), px, apart, two);
        let rows = in_rows(&marks, signs);
        let columns = Columns::of(&marks, &rows);
        let (cost, taken) = matched(&marks, &rows, &wanted, columns, &letters, &known);
        // at least two letters are lost with each, and of two ways the one is better that finds more
        let found = taken.iter().flatten().count();
        let bare = |(&ch, mark): (&char, &Option<usize>)| {
            let own = mark.filter(|_| ch.is_alphabetic() && has_dots(ch)).map(|m| &marks[m]);
            own.is_some_and(|own| own.blobs.len() == 1 && !marks.iter().any(|other| other.dots_of(own)))
        };
        let bare = letters.iter().zip(&taken).filter(|&letter| bare(letter)).count();
        (cost + 2.0 * LEFT_OUT * too_large as f64 + BARE * bare as f64 - FOUND * found as f64, marks, columns, taken)
    };
    // what may be two letters is two if the sheet is easier to read so
    let mut two: Vec<Pair> = Vec::new();
    let mut best = read(&pieces, &two);
    let mut large: Vec<usize> = (0..pieces.len()).filter(|&i| !cuts(&pieces[i], px).is_empty()).collect();
    for _ in 0..DOUBTS {
        // the largest first, for some letters are high themselves
        large.sort_by(|&a, &b| Bounds::of(&pieces[a], px).size().total_cmp(&Bounds::of(&pieces[b], px).size()));
        let Some(i) = large.pop() else { break };
        let ways = cuts(&pieces[i], px).into_iter().map(|(at, across)| {
            let (mut pieces, mut two) = (pieces.clone(), two.clone());
            let (first, second) = pieces[i].cut_at(at, across);
            two.push((i, pieces.len()));
            pieces[i] = first;
            pieces.push(second);
            (read(&pieces, &two), pieces, two)
        });
        let cheapest = ways.min_by(|a, b| a.0.0.total_cmp(&b.0.0));
        if let Some(other) = cheapest.filter(|other| other.0.0 < best.0 - CLEARLY) {
            (best, pieces, two) = other;
            // three may hang together
            large.extend([i, pieces.len() - 1].into_iter().filter(|&i| !cuts(&pieces[i], px).is_empty()));
        }
    }
    let bounds = all_bounds(&pieces);
    let between = if signs { Vec::new() } else { between(&bounds) };
    let doubts = over_one_another(&bounds).into_iter().take(DOUBTS).map(|pair| (pair, CLEARLY));
    for (pair, clearly) in doubts.chain(between.into_iter().take(DOUBTS).map(|pair| (pair, 0.0))) {
        two.push(pair);
        let other = read(&pieces, &two);
        if other.0 < best.0 - clearly {
            best = other;
        } else {
            two.pop();
        }
    }
    let (_, marks, columns, taken) = best;
    let mut places = placed(&marks, &taken, &wanted, columns, &letters, &known);
    // whose every piece is
    let mut owner: Vec<Option<usize>> = vec![None; pieces.len()];
    for (letter, mark) in taken.iter().enumerate() {
        mark.iter().flat_map(|&m| &marks[m].blobs).for_each(|&b| owner[b] = Some(letter));
    }
    for b in 0..pieces.len() {
        if owner[b].is_none() {
            owner[b] = nearest(&bounds[b], &places);
        }
    }
    let mut owners = vec![0; ink.len()];
    for (blob, owner) in pieces.iter().zip(&owner) {
        let number = owner.map_or(NOBODY, |letter| letter as u8 + 1);
        blob.runs.iter().for_each(|&(y, a, b)| owners[y * width + a..y * width + b].fill(number));
    }
    for (letter, place) in places.iter_mut().enumerate() {
        let own = bounds.iter().zip(&owner).filter(|(_, owner)| **owner == Some(letter)).map(|(at, _)| *at);
        place.ink = own.reduce(Bounds::with);
    }
    Written { places, owners: Grey::new(width, clear.height(), owners) }
}

/// Where a piece of ink that is too high or too wide for one letter could be cut, the likeliest first: letters of a hasty
/// hand touch those under them and beside them. For each how far from its first row or column (`true`) that is.
fn cuts(piece: &Blob, px: f64) -> Vec<(usize, bool)> {
    /// Few letters are higher or wider, and two cuts are no nearer to each other, millimetres.
    const LARGE: (f64, f64) = (12.0, 13.0);
    const NEAR: f64 = 0.7;
    /// No part is smaller, a share of it.
    const PART: f64 = 0.25;
    const MOST: usize = 10;
    let (wide, high) = (piece.width() as f64 / px, piece.height() as f64 / px);
    let across = wide > LARGE.1;
    // what is both is most likely a line, not two letters
    if across == (high > LARGE.0) {
        return Vec::new();
    }
    let size = if across { piece.width() } else { piece.height() };
    let mut ink = vec![0; size];
    for &(y, a, b) in &piece.runs {
        if across {
            (a..b).for_each(|x| ink[x - piece.left] += 1);
        } else {
            ink[y - piece.top] += b - a;
        }
    }
    let middle = |at: usize| (at as f64 / size as f64 - 0.5).abs();
    let mut inside: Vec<usize> = (1..size).filter(|&at| middle(at) < 0.5 - PART).collect();
    // the thinnest places
    inside.sort_by(|&a, &b| (ink[a] as f64 / px + middle(a)).total_cmp(&(ink[b] as f64 / px + middle(b))));
    let mut out: Vec<usize> = Vec::new();
    for at in inside {
        if out.len() < MOST && out.iter().all(|&other| at.abs_diff(other) as f64 > NEAR * px) {
            out.push(at);
        }
    }
    out.into_iter().map(|at| (at, across)).collect()
}

/// Large pieces of ink right over one another: a letter in two strokes, or one letter that nearly touches the next row.
fn over_one_another(bounds: &[Bounds]) -> Vec<Pair> {
    /// What is lower is a stroke, and how near the two are, millimetres.
    const LARGE: f64 = 2.5;
    const NEAR: f64 = 0.4;
    let large = |i: &usize| bounds[*i].height() > LARGE && bounds[*i].size() < HUGE;
    let two = |a: &Bounds, b: &Bounds| {
        let (across, down) = a.gaps(b);
        across < 0.3 && down < NEAR && -down < 0.4 * a.height().min(b.height())
    };
    let all = (0..bounds.len()).filter(large);
    all.flat_map(|i| (0..i).filter(large).filter(move |&j| two(&bounds[i], &bounds[j])).map(move |j| (j, i))).collect()
}

/// Little marks right under a letter and over another one, each with the upper letter: they may be of either.
fn between(bounds: &[Bounds]) -> Vec<Pair> {
    /// Marks are lower than this and letters higher, and how far they may be from one another, millimetres.
    const LOW: f64 = 2.5;
    const FAR: f64 = 3.5;
    let under = |upper: &Bounds, lower: &Bounds| {
        let (across, down) = upper.gaps(lower);
        across < 0.3 && (-0.5..FAR).contains(&down) && upper.top < lower.top
    };
    let letters = || (0..bounds.len()).filter(|&i| bounds[i].height() > LOW && bounds[i].size() < HUGE);
    let mut out = Vec::new();
    for mark in (0..bounds.len()).filter(|&i| bounds[i].height() < LOW) {
        if letters().any(|lower| under(&bounds[mark], &bounds[lower])) {
            out.extend(letters().filter(|&upper| under(&bounds[upper], &bounds[mark])).map(|upper| (upper, mark)));
        }
    }
    out
}

/// Puts pieces together that are parts of one letter: dots and marks over it, and strokes that do not touch.
/// Of signs it is told how far their rows are apart, millimetres.
/// The pairs `two` are parts of two letters. Tells also how many are left out, for together they are too large for a letter.
fn marks(pieces: &[Blob], bounds: &[Bounds], px: f64, signs: Option<f64>, two: &[Pair]) -> (Vec<Mark>, usize) {
    /// Between two strokes of a letter side by side, and between a letter and what is over it or under it, millimetres.
    const BESIDE: f64 = 2.3;
    const OVER: f64 = 1.8;
    /// Two strokes that far apart from side to side are two letters.
    const WIDE: f64 = 13.0;
    /// The same over one another for signs: the bars of an equals sign, and the dots of a colon.
    const BARS: f64 = 3.5;
    const DOTS: f64 = 5.6;
    const LARGE: f64 = 2.5;
    /// A mark under a letter is as good as one that is so much farther away over the next.
    const UNDER: f64 = 0.8;
    let usable: Vec<usize> = (0..pieces.len()).filter(|&i| bounds[i].size() < HUGE).collect();
    // a thick pen makes large dots
    let dot = |a: &Bounds, of: &Bounds, apart: f64| {
        let round = a.width().min(a.height()) > 0.5 * a.size();
        a.size() < TINY.max(0.09 * apart).max(0.3 * of.size()) || round && a.size() < 0.12 * apart
    };
    let together = |a: &Bounds, b: &Bounds| {
        let (across, down) = a.gaps(b);
        let low = a.height().min(b.height());
        // wide letters nearly touch one another
        let beside = if a.with(*b).width() > WIDE { 0.3 } else { BESIDE };
        // dots are seldom right over one another
        let (aside, over) = match signs {
            _ if low > LARGE => (0.3, 0.4),
            // the dot under a large sign can as well be a sign of the row before
            Some(apart) if dot(a, b, apart) || dot(b, a, apart) => {
                let dots = DOTS.min(0.36 * apart);
                (1.2, if a.size().max(b.size()) < dots { dots } else { 0.17 * apart })
            }
            Some(apart) if a.flat() || b.flat() => (0.3, BARS.min(0.25 * apart)),
            Some(_) => (0.3, 0.4),
            None => (0.3, OVER),
        };
        (across < beside && -down > 0.4 * low) || (across < aside && down < over)
    };
    let mut sizes: Vec<f64> = usable.iter().map(|&i| bounds[i].height()).filter(|&h| h > LARGE).collect();
    sizes.sort_by(f64::total_cmp);
    let highest = 2.2 * sizes.get(sizes.len() / 2).copied().unwrap_or(HUGE);
    let mut near: Vec<(f64, usize, usize)> = Vec::new();
    for i in 0..usable.len() {
        for j in 0..i {
            let (a, b) = (&bounds[usable[i]], &bounds[usable[j]]);
            if together(a, b) {
                let (across, down) = a.gaps(b);
                // what is over a letter belongs to it sooner than what is beside it or under it
                let (upper, lower) = if a.top < b.top { (a, b) } else { (b, a) };
                let under = signs.is_none() && upper.height() > 1.5 * lower.height() && down > 0.0;
                near.push((across.max(0.0).hypot(down.max(0.0)) + if under { UNDER } else { 0.0 }, i, j));
            }
        }
    }
    // the nearest first: a mark between two rows goes to its own letter, and does not hang that on the other one
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut group: Vec<usize> = (0..usable.len()).collect();
    let mut whole: Vec<Bounds> = usable.iter().map(|&i| bounds[i]).collect();
    for (_, i, j) in near {
        let (from, to) = (group[i].max(group[j]), group[i].min(group[j]));
        let of = |g: usize, piece: usize| usable.iter().zip(&group).any(|(&own, &group)| own == piece && group == g);
        if two.iter().any(|&(a, b)| of(from, a) && of(to, b) || of(from, b) && of(to, a)) {
            continue;
        }
        let (a, b) = (whole[from], whole[to]);
        let low = a.height().min(b.height());
        let high = low > LARGE && -a.gaps(&b).1 < 0.4 * low && a.with(b).height() > highest;
        if from != to && !high {
            group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
            whole[to] = a.with(b);
        }
    }
    // a long line is nobody's, but what could be cut is
    let lost = |i: &usize| bounds[*i].size() >= HUGE && !cuts(&pieces[*i], px).is_empty();
    let (mut out, mut too_large) = (Vec::new(), (0..pieces.len()).filter(lost).count());
    for first in 0..usable.len() {
        let own: Vec<usize> = (0..usable.len()).filter(|&i| group[i] == first).map(|i| usable[i]).collect();
        let Some(at) = own.iter().map(|&b| bounds[b]).reduce(Bounds::with) else { continue };
        if at.size() >= HUGE {
            too_large += 1;
            continue;
        }
        let area: f64 = own.iter().map(|&b| pieces[b].area as f64).sum();
        let mean = |of: fn((f64, f64)) -> f64| {
            own.iter().map(|&b| of(pieces[b].middle()) * pieces[b].area as f64).sum::<f64>() / area / px
        };
        let runs = own.iter().flat_map(|&b| &pieces[b].runs);
        let ink: Vec<(f64, f64, f64)> =
            runs.flat_map(|&(y, a, b)| (a..b).step_by(2).map(move |x| (x as f64, y as f64, 1.0))).collect();
        out.push(Mark { at, x: mean(|p| p.0), y: mean(|p| p.1), look: Look::of(&ink), blobs: own });
    }
    (out, too_large)
}

/// How far the rows are apart, millimetres: from a letter to the one under it.
fn rows_apart(marks: &[Mark]) -> f64 {
    let all = || marks.iter().filter(|m| !m.tiny());
    let under = |a: &Mark| {
        let under = all().filter(|b| (a.x - b.x).abs() < SQUARE).map(|b| b.y - a.y);
        under.filter(|&far| far > 0.8 * SQUARE).reduce(f64::min)
    };
    let mut apart: Vec<f64> = all().filter_map(under).collect();
    apart.sort_by(f64::total_cmp);
    if apart.len() < 3 { LETTER.1 as f64 * SQUARE } else { apart[apart.len() / 2] }
}

/// Which marks stand side by side in a row, from left to right; the upper row first.
fn in_rows(marks: &[Mark], signs: bool) -> Vec<Vec<usize>> {
    /// No two letters of a row are nearer to each other from middle to middle, millimetres.
    const NEAR: f64 = 4.0;
    let all: Vec<usize> = (0..marks.len()).filter(|&m| signs || !marks[m].tiny()).collect();
    let most = (0.42 * rows_apart(marks)).clamp(3.0, 8.0);
    let mut pairs: Vec<(bool, f64, usize, usize)> = Vec::new();
    for (i, &a) in all.iter().enumerate() {
        for &b in &all[..i] {
            let (across, down) = ((marks[a].x - marks[b].x).abs(), (marks[a].y - marks[b].y).abs());
            let cost = down + 0.03 * across;
            if cost < most && across > NEAR {
                pairs.push((marks[a].tiny() || marks[b].tiny(), cost, a, b));
            }
        }
    }
    // spots come after all others: that of an exclamation mark is no letter
    pairs.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut row: Vec<usize> = (0..marks.len()).collect();
    let mut rows: Vec<Vec<usize>> = (0..marks.len()).map(|m| vec![m]).collect();
    for (_, _, a, b) in pairs {
        let (to, from) = (row[a], row[b]);
        let clash = |&(m, n): &(usize, usize)| (marks[m].x - marks[n].x).abs() < NEAR;
        let both = rows[to].iter().flat_map(|&m| rows[from].iter().map(move |&n| (m, n)));
        if to == from || both.into_iter().any(|pair| clash(&pair)) {
            continue;
        }
        let moved = std::mem::take(&mut rows[from]);
        moved.iter().for_each(|&m| row[m] = to);
        rows[to].extend(moved);
    }
    let mut rows: Vec<Vec<usize>> = rows.into_iter().filter(|r| r.iter().any(|m| all.contains(m))).collect();
    rows.iter_mut().for_each(|r| r.sort_by(|&a, &b| marks[a].x.total_cmp(&marks[b].x)));
    let middle = |r: &Vec<usize>| r.iter().map(|&m| marks[m].y).sum::<f64>() / r.len() as f64;
    rows.sort_by(|a, b| middle(a).total_cmp(&middle(b)));
    rows
}

impl Columns {
    fn usual() -> Self {
        let apart = LETTER.0 as f64 * SQUARE;
        Self { first: squared::at(0, 0).0 + apart / 2.0, apart }
    }

    fn at(self, column: usize) -> f64 {
        self.first + column as f64 * self.apart
    }

    /// Those the letters stand in: usually three squares apart, but some leave two, and some begin farther to the right.
    fn of(marks: &[Mark], rows: &[Vec<usize>]) -> Self {
        let usual = Self::usual();
        let xs: Vec<f64> = rows.iter().filter(|r| r.len() > 2).flatten().map(|&m| marks[m].at.middle()).collect();
        if xs.len() < 9 {
            return usual;
        }
        let mut best = (f64::INFINITY, usual);
        for apart in (0..=15).map(|i| 9.0 + 0.5 * f64::from(i)) {
            for first in (-10..=20).map(|i| usual.first + 0.5 * f64::from(i)) {
                let off = |x: &f64| {
                    let column = ((x - first) / apart).round().clamp(0.0, crate::sheet::COLUMNS as f64 - 1.0);
                    ((x - first) / apart - column).powi(2).min(1.0)
                };
                let aside = 0.006 * (apart - usual.apart).abs() + 0.002 * (first - usual.first).abs();
                let cost = xs.iter().map(off).sum::<f64>() / xs.len() as f64 + aside;
                if cost < best.0 {
                    best = (cost, Self { first, apart });
                }
            }
        }
        best.1
    }
}

/// How large most letters are.
fn usual_size(marks: &[Mark]) -> f64 {
    let mut sizes: Vec<f64> = marks.iter().filter(|m| !m.tiny()).map(|m| m.at.size()).collect();
    sizes.sort_by(f64::total_cmp);
    sizes.get(sizes.len() / 2).copied().unwrap_or(SQUARE)
}

fn wanted(sheet: Sheet) -> Vec<Wanted> {
    let mut from = 0;
    let row = |(row, count): (usize, usize)| {
        from += count;
        Wanted { from: from - count, count, line: squared::usual_line(row) }
    };
    sheet.rows().into_iter().enumerate().map(row).collect()
}

/// What it costs to take a mark for a letter that should be so many columns from its place, when most are of the `usual` size;
/// none if it cannot be.
fn taken_for(mark: &Mark, ch: char, known: Option<&Known>, off: f64, usual: f64) -> Option<f64> {
    if off.abs() > 0.8 || mark.tiny() && !TINY_SIGNS.contains(ch) {
        return None;
    }
    // all spots look the same
    let look = mark.look.as_ref().filter(|_| !mark.tiny());
    let like = known.zip(look).map_or(0.9, |(known, look)| known.like(look));
    // a small sign is a sign, however it looks
    let spot = TINY_SIGNS.contains(ch) && mark.at.height() < 0.6 * usual;
    let most = if spot { SPOT_LEFT_OUT } else { LEFT_OUT };
    Some((1.5 * off * off + UNLIKE * (1.0 - like)).min(MISSING + most - 0.1))
}

/// Which marks of a row are which letters of a row of the sheet, and what that costs.
fn in_columns(
    marks: &[Mark],
    row: &[usize],
    wanted: &Wanted,
    columns: Columns,
    letters: &[char],
    known: &[Option<Known>],
) -> (f64, Pairs) {
    let usual = usual_size(marks);
    aligned(
        row.len(),
        wanted.count,
        MISSING,
        |i| marks[row[i]].left_out(usual),
        |i, column| {
            let letter = wanted.from + column;
            let off = (marks[row[i]].at.middle() - columns.at(column)) / columns.apart;
            taken_for(&marks[row[i]], letters[letter], known[letter].as_ref(), off, usual)
        },
    )
}

/// The cheapest way to pair two lists without changing the order of either: what a second one costs that has no first, what
/// a first one costs that has no second, and what a pair costs if it can be one.
fn aligned(
    first: usize,
    second: usize,
    missing: f64,
    left_out: impl Fn(usize) -> f64,
    pair: impl Fn(usize, usize) -> Option<f64>,
) -> (f64, Pairs) {
    #[derive(Clone, Copy)]
    enum Step {
        LeftOut,
        Missing,
        Pair,
    }
    let wide = second + 1;
    let mut best = vec![(f64::INFINITY, Step::Missing); (first + 1) * wide];
    best[0].0 = 0.0;
    for i in 0..=first {
        for j in 0..=second {
            let mut here = best[i * wide + j];
            let mut offer = |cost: f64, step: Step| {
                if cost < here.0 {
                    here = (cost, step);
                }
            };
            if i > 0 {
                offer(best[(i - 1) * wide + j].0 + left_out(i - 1), Step::LeftOut);
            }
            if j > 0 {
                offer(best[i * wide + j - 1].0 + missing, Step::Missing);
            }
            if i > 0
                && j > 0
                && let Some(cost) = pair(i - 1, j - 1)
            {
                offer(best[(i - 1) * wide + j - 1].0 + cost, Step::Pair);
            }
            best[i * wide + j] = here;
        }
    }
    let (mut i, mut j) = (first, second);
    let mut pairs = Vec::new();
    while i > 0 || j > 0 {
        match best[i * wide + j].1 {
            Step::LeftOut => i -= 1,
            Step::Missing => j -= 1,
            Step::Pair => {
                (i, j) = (i - 1, j - 1);
                pairs.push((i, j));
            }
        }
    }
    pairs.reverse();
    (best[first * wide + second].0, pairs)
}

/// The mark of every letter of the sheet, for those that were written, and what it costs to read the sheet so.
fn matched(
    marks: &[Mark],
    rows: &[Vec<usize>],
    wanted: &[Wanted],
    columns: Columns,
    letters: &[char],
    known: &[Option<Known>],
) -> (f64, Vec<Option<usize>>) {
    let ways: Vec<Vec<(f64, Pairs)>> =
        rows.iter().map(|row| wanted.iter().map(|w| in_columns(marks, row, w, columns, letters, known)).collect()).collect();
    let line = |row: &[usize]| row.iter().map(|&m| marks[m].at.bottom).sum::<f64>() / row.len() as f64;
    let usual = usual_size(marks);
    let out_of = |i: usize| rows[i].iter().map(|&m| marks[m].left_out(usual)).sum::<f64>();
    // letters that are missing cost the same whether their row was found or not
    let nothing: Vec<f64> = wanted.iter().map(|w| MISSING * w.count as f64).collect();
    let (cost, pairs) = aligned(rows.len(), wanted.len(), 0.0, out_of, |i, j| {
        Some(ways[i][j].0 - nothing[j] + ASIDE * (line(&rows[i]) - wanted[j].line).abs())
    });
    let mut out = vec![None; letters.len()];
    for (i, j) in pairs {
        for &(m, column) in &ways[i][j].1 {
            out[wanted[j].from + column] = Some(rows[i][m]);
        }
    }
    (cost, out)
}

/// Every letter with the line it stands on.
fn placed(
    marks: &[Mark],
    taken: &[Option<usize>],
    wanted: &[Wanted],
    columns: Columns,
    letters: &[char],
    known: &[Option<Known>],
) -> Vec<Place> {
    /// A letter that ends so near the line stands on it, millimetres.
    const ON_LINE: f64 = 1.5;
    /// How much a row may rise or fall, a share of its length.
    const STEEP: f64 = 0.06;
    let median = |mut values: Vec<f64>| {
        values.sort_by(f64::total_cmp);
        values.get(values.len() / 2).copied()
    };
    let of = |i: usize| Some((taken[i].map(|m| &marks[m])?, known[i].as_ref()?));
    let sizes = (0..letters.len()).filter(|&i| letters[i].is_alphanumeric()).filter_map(of);
    // the height of a small letter
    let small = median(sizes.map(|(mark, known)| (mark.at.height() - 2.0 * PEN) / known.height).collect()).unwrap_or(SQUARE);
    // how far the rows before were from their usual places
    let mut aside = 0.0;
    let mut out = Vec::with_capacity(letters.len());
    for row in wanted {
        let of_row = || row.from..row.from + row.count;
        let own = |i: usize| of(i).and_then(|(mark, known)| Some((mark.at.bottom - PEN, known.below?)));
        let stood = |i: usize| {
            let (bottom, below) = own(i)?;
            Some((marks[taken[i]?].at.middle(), bottom - below * small))
        };
        // signs hang where a hand likes to put them
        let sure: Vec<(f64, f64)> = of_row().filter(|&i| letters[i].is_alphanumeric()).filter_map(stood).collect();
        let seen = if sure.is_empty() { of_row().filter_map(stood).collect() } else { sure };
        let slopes = seen.iter().enumerate().flat_map(|(i, a)| seen[..i].iter().map(move |b| (a.1 - b.1) / (a.0 - b.0)));
        let slope = if seen.len() < 4 { 0.0 } else { median(slopes.collect()).unwrap_or(0.0).clamp(-STEEP, STEEP) };
        let any = || median(of_row().filter_map(|i| taken[i]).map(|m| marks[m].at.bottom - PEN).collect());
        let base = median(seen.iter().map(|(x, y)| y - slope * x).collect()).or_else(any);
        let usual = row.line + aside;
        let line = |x: f64| base.map_or(usual, |base| base + slope * x);
        if base.is_some() {
            aside = line(columns.at(row.count / 2)) - row.line;
        }
        for (column, i) in of_row().enumerate() {
            let x = taken[i].map_or(columns.at(column), |m| marks[m].at.middle());
            let line = line(x);
            let stands = own(i).filter(|&(bottom, below)| {
                // a sign may still get a dot under it
                letters[i].is_alphanumeric() && below.abs() < 0.12 && (bottom - line).abs() < ON_LINE
            });
            let ink = taken[i].map(|m| marks[m].at);
            out.push(Place { ch: letters[i], ink, x, line: stands.map_or(line, |own| own.0) });
        }
    }
    out
}

/// The letter a piece of ink belongs to that was not taken for a part of any.
fn nearest(piece: &Bounds, places: &[Place]) -> Option<usize> {
    /// How far from a letter its dots and marks may be, across and down, and how large a part of it may be, millimetres.
    const NEAR: (f64, f64) = (1.5, 3.5);
    const PART: f64 = 3.5;
    /// The same for signs of parts that stand far apart.
    const APART: (f64, f64) = (4.0, 5.5);
    /// And for signs with a dot when a slanting hand puts it aside.
    const LEANING: (f64, f64) = (3.0, 4.5);
    let far = |(i, place): (usize, &Place)| {
        let at = place.ink?;
        let (across, down) = at.gaps(piece);
        let apart = WIDE_APART.contains(place.ch) && (across < 0.0 || down < 0.0);
        let aside = ";:!?".contains(place.ch) && piece.size() < 2.0 * TINY;
        let most = if apart {
            APART
        } else if aside {
            LEANING
        } else {
            NEAR
        };
        // what is large stands beside the rest of its letter
        let part = apart || piece.size() < PART || -down > 0.5 * piece.height().min(at.height());
        if across > most.0 || down > most.1 || !part {
            return None;
        }
        // what is over a letter that should have dots is most likely those
        let dots = has_dots(place.ch) && piece.bottom < at.top + 0.5;
        Some((across.max(0.0).hypot(down.max(0.0)) - if dots { 1.5 } else { 0.0 }, i))
    };
    places.iter().enumerate().filter_map(far).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, i)| i)
}
