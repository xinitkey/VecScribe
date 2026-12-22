//! What a hand does and chance letter by letter does not: a line slowly rises and sinks, letters lean and grow together, a
//! word has a slope of its own, strokes end a little early or late, and no letter looks like the same one before it.
//!
//! Lengths are heights of small letters. All of it has its own chance, so that without it a note is laid out as before.

use std::collections::HashMap;
use std::f64::consts::PI;

use vecscribe_geometry::{Point, Stroke, distance};
use vecscribe_parts::random::PythonRandom;

/// The usual change of the height over the line, of the size, the slant (its tangent) and the place to the side: they go
/// on from letter to letter.
const RISE: f64 = 0.045;
const SIZE: f64 = 0.036;
const LEAN: f64 = 0.045;
const SIDE: f64 = 0.034;
/// Of a word: how high it begins, how fast it climbs and how far at most, how it leans.
const WORD_RISE: f64 = 0.032;
const WORD_SLOPE: f64 = 0.011;
const WORD_CLIMB: f64 = 0.13;
const WORD_LEAN: f64 = 0.028;
/// Of the room between words, a share of it.
const GAP: f64 = 0.14;
/// Where a line begins.
const MARGIN: f64 = 0.06;
/// How far a free end of a stroke runs on or stops short, and how far it turns aside.
const LONGER: f64 = 0.1;
const ASIDE: f64 = 0.065;
/// How far a ring is left open or closed over.
const OPEN: f64 = 0.055;
/// How far a dot or another part that stands alone moves, and a bar across others.
const APART: f64 = 0.06;
const BAR: f64 = 0.035;
/// Nothing goes further than so many times the usual.
const MOST: f64 = 2.0;
/// Of a stroke's end: what of it goes along when the end moves.
const REACH: f64 = 0.6;
/// Ink this close touches.
const TOUCHES: f64 = 0.1;
/// Letters written another way are wider or narrower than the first by this at most.
const WIDER: f64 = 0.25;
/// Chance of its own, apart from that of the letters.
const APART_FROM_LETTERS: u64 = 0x6c69_7665;

/// Something that changes slowly: every step keeps most of what was.
#[derive(Debug, Clone, Copy)]
struct Walk {
    now: f64,
    keeps: f64,
}

impl Walk {
    /// Forgets where it was after about so many letters.
    fn over(letters: f64) -> Self {
        Self { now: 0.0, keeps: (-1.0 / letters).exp() }
    }

    fn step(&mut self, by: f64) -> f64 {
        self.now = (self.keeps * self.now + (1.0 - self.keeps * self.keeps).sqrt() * by).clamp(-MOST, MOST);
        self.now
    }
}

/// How a letter stands, besides what chance does to it alone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stand {
    pub(crate) dx: f64,
    pub(crate) dy: f64,
    /// Its size is so many times the usual.
    pub(crate) size: f64,
    /// Added to the tangent of the slant.
    pub(crate) lean: f64,
}

impl Stand {
    const STILL: Self = Self { dx: 0.0, dy: 0.0, size: 1.0, lean: 0.0 };
}

/// The word that is written.
#[derive(Debug, Clone, Copy, Default)]
struct Word {
    rise: f64,
    slope: f64,
    lean: f64,
}

/// The hand that writes a note.
#[derive(Debug)]
pub(crate) struct Alive {
    random: PythonRandom,
    amount: f64,
    rise: Walk,
    size: Walk,
    lean: Walk,
    side: Walk,
    margin: f64,
    word: Word,
    /// How each letter was written last, of the ways there are.
    ways: HashMap<char, usize>,
}

impl Alive {
    /// Nothing changes with an amount of 0; 1 is usual.
    pub(crate) fn new(seed: u64, amount: f64) -> Self {
        Self {
            random: PythonRandom::new(seed ^ APART_FROM_LETTERS),
            amount,
            rise: Walk::over(9.0),
            size: Walk::over(14.0),
            lean: Walk::over(12.0),
            side: Walk::over(4.0),
            margin: 0.0,
            word: Word::default(),
            ways: HashMap::new(),
        }
    }

    pub(crate) fn still(&self) -> bool {
        self.amount <= 0.0
    }

    /// Mostly within 1 of 0, never beyond [`MOST`].
    fn chance(&mut self) -> f64 {
        let sum: f64 = (0..3).map(|_| self.random.uniform(-1.0, 1.0)).sum();
        sum.clamp(-MOST, MOST)
    }

    /// A line of so many words begins: by how much wider each gap in it is, a share; none of it makes the line longer.
    pub(crate) fn line(&mut self, words: usize) -> Vec<f64> {
        let gaps = words.saturating_sub(1);
        if self.still() {
            return vec![0.0; gaps];
        }
        self.margin = MARGIN * self.chance();
        let by: Vec<f64> = (0..gaps).map(|_| (GAP * self.amount).min(0.2) * self.chance()).collect();
        let mean = by.iter().sum::<f64>() / gaps.max(1) as f64;
        by.into_iter().map(|v| v - mean).collect()
    }

    pub(crate) fn word(&mut self) {
        if !self.still() {
            self.word =
                Word { rise: WORD_RISE * self.chance(), slope: WORD_SLOPE * self.chance(), lean: WORD_LEAN * self.chance() };
        }
    }

    /// The next letter, `along` from the beginning of its word.
    pub(crate) fn letter(&mut self, along: f64) -> Stand {
        if self.still() {
            return Stand::STILL;
        }
        let by: [f64; 4] = std::array::from_fn(|_| self.chance());
        let climbed = (self.word.slope * along).clamp(-WORD_CLIMB, WORD_CLIMB);
        Stand {
            dx: self.amount * (self.margin + SIDE * self.side.step(by[0])),
            dy: self.amount * (RISE * self.rise.step(by[1]) + self.word.rise - climbed),
            size: 1.0 + self.amount * SIZE * self.size.step(by[2]),
            lean: self.amount * (LEAN * self.lean.step(by[3]) + self.word.lean),
        }
    }

    /// Which of so many ways to write a letter comes next: never the same twice running.
    pub(crate) fn way(&mut self, ch: char, ways: usize) -> usize {
        if self.still() || ways < 2 {
            return 0;
        }
        let further = 1 + (self.random.random() * (ways - 1) as f64) as usize;
        let way = match self.ways.get(&ch) {
            Some(last) => (last + further.min(ways - 1)) % ways,
            None => (self.random.random() * ways as f64) as usize % ways,
        };
        self.ways.insert(ch, way);
        way
    }

    /// What moves within a letter this time; `share` of the usual.
    pub(crate) fn within(&mut self, build: &Build, share: f64) -> Moves {
        if self.still() {
            return Moves(Vec::new());
        }
        let k = self.amount * share;
        Moves(build.parts.iter().map(|part| self.part(part, k)).collect())
    }

    fn part(&mut self, part: &Part, k: f64) -> Move {
        let mut end = |end: &End| match end {
            End::Free { along } => {
                let (on, aside) = (k * LONGER * self.chance(), k * ASIDE * self.chance());
                Point::new(along.x * on - along.y * aside, along.y * on + along.x * aside)
            }
            End::Ring => Point::new(k * OPEN * self.chance(), k * OPEN * self.chance()),
            End::Held => Point::ORIGIN,
        };
        let (first, last) = (end(&part.ends[0]), end(&part.ends[1]));
        let whole = match part.stands {
            Stands::Apart => Point::new(k * APART * self.chance(), k * APART * self.chance()),
            Stands::Bar { across } => {
                let by = k * BAR * self.chance();
                Point::new(across.x * by, across.y * by)
            }
            Stands::With => Point::ORIGIN,
        };
        Move { first, last, whole }
    }

    /// A line drawn by hand from one place to another on the same height, `unit` the height of small letters.
    pub(crate) fn drawn(&mut self, a: f64, b: f64, y: f64, unit: f64) -> Stroke {
        if self.still() {
            return vec![Point::new(a, y), Point::new(b, y)];
        }
        let k = self.amount.min(1.5) * unit;
        let (from, to) = (a + 0.05 * k * self.chance(), b + 0.08 * k * self.chance());
        let (tilt, bow, wave) = (0.035 * k * self.chance(), 0.035 * k * self.chance(), 0.015 * k * self.chance());
        let n = ((to - from).abs() / (0.8 * unit)).ceil().clamp(4.0, 200.0);
        (0..=n as usize)
            .map(|i| {
                let t = i as f64 / n;
                let off = tilt * (2.0 * t - 1.0) + bow * (PI * t).sin() + wave * (3.0 * PI * t).sin();
                Point::new(from + (to - from) * t, y + off)
            })
            .collect()
    }
}

/// How the strokes of a letter hold together: what may move without tearing it apart.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Build {
    parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq)]
struct Part {
    /// The way of the pen up to every point.
    way: Vec<f64>,
    ends: [End; 2],
    stands: Stands,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    /// Nothing is there; the pen came from or went on in this direction.
    Free { along: Point },
    /// It meets the other end of its stroke.
    Ring,
    /// It is on another stroke.
    Held,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stands {
    /// With others, and is no bar.
    With,
    /// It touches none of the larger part of the letter.
    Apart,
    /// A straight line on others.
    Bar { across: Point },
}

impl Build {
    pub(crate) fn of(strokes: &[Stroke]) -> Self {
        let groups = groups(strokes);
        let ways: Vec<Vec<f64>> = strokes.iter().map(|s| way(s)).collect();
        let long = |i: usize| ways[i].last().copied().unwrap_or(0.0);
        let weight = |group: usize| (0..strokes.len()).filter(|&i| groups[i] == group).map(long).sum::<f64>();
        let main = groups.iter().copied().max_by(|&a, &b| weight(a).total_cmp(&weight(b)).then(b.cmp(&a)));
        let parts = strokes.iter().enumerate().map(|(i, stroke)| {
            let alone = groups.iter().filter(|&&g| g == groups[i]).count() == 1;
            let stands = match straight(stroke, long(i)) {
                _ if Some(groups[i]) != main => Stands::Apart,
                Some(across) if !alone => Stands::Bar { across },
                _ => Stands::With,
            };
            let ends = [false, true].map(|last| end(strokes, i, last, long(i)));
            Part { way: ways[i].clone(), ends, stands }
        });
        Self { parts: parts.collect() }
    }
}

/// How far the pen has gone at every point.
fn way(stroke: &[Point]) -> Vec<f64> {
    let mut sum = 0.0;
    let steps = stroke.windows(2).map(|w| {
        sum += distance(w[0], w[1]);
        sum
    });
    std::iter::once(0.0).chain(steps).take(stroke.len()).collect()
}

/// The direction across a stroke that is nearly a straight line.
fn straight(stroke: &[Point], long: f64) -> Option<Point> {
    let (&a, &b) = (stroke.first()?, stroke.last()?);
    let far = distance(a, b);
    (long > 0.3 && far > 0.97 * long).then(|| Point::new(-(b.y - a.y) / far, (b.x - a.x) / far))
}

fn end(strokes: &[Stroke], i: usize, last: bool, long: f64) -> End {
    let stroke = &strokes[i];
    if stroke.len() < 2 || long < 0.15 {
        return End::Held; // a dot moves as a whole
    }
    let (at, other) = if last { (stroke[stroke.len() - 1], stroke[0]) } else { (stroke[0], stroke[stroke.len() - 1]) };
    if distance(at, other) < 0.05 && long > 0.5 {
        return End::Ring;
    }
    let others = strokes.iter().enumerate().filter(|&(j, _)| j != i).flat_map(|(_, s)| pairs(s));
    // its own stroke too, but for the part that leads to this end
    let mut left = 3.0 * TOUCHES;
    let own = pairs(stroke).collect::<Vec<_>>();
    let own = if last { own.into_iter().rev().collect() } else { own };
    let own = own.into_iter().skip_while(|&(a, b)| {
        left -= distance(a, b);
        left > 0.0
    });
    if others.chain(own.skip(1)).any(|(a, b)| from_line(at, a, b) < TOUCHES) {
        return End::Held;
    }
    let mut back: Box<dyn Iterator<Item = &Point>> = if last { Box::new(stroke.iter().rev()) } else { Box::new(stroke.iter()) };
    let before = back.find(|&&p| distance(p, at) > 0.12).copied().unwrap_or(other);
    let far = distance(at, before).max(1e-9);
    End::Free { along: Point::new((at.x - before.x) / far, (at.y - before.y) / far) }
}

/// The straight pieces of a stroke; a dot is one without length.
fn pairs(stroke: &[Point]) -> impl DoubleEndedIterator<Item = (Point, Point)> + '_ {
    let dot = (stroke.len() == 1).then(|| (stroke[0], stroke[0]));
    dot.into_iter().chain(stroke.windows(2).map(|w| (w[0], w[1])))
}

fn from_line(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let long = dx * dx + dy * dy;
    let t = if long > 0.0 { (((p.x - a.x) * dx + (p.y - a.y) * dy) / long).clamp(0.0, 1.0) } else { 0.0 };
    distance(p, Point::new(a.x + dx * t, a.y + dy * t))
}

/// Strokes that touch have the same number.
fn groups(strokes: &[Stroke]) -> Vec<usize> {
    let mut group: Vec<usize> = (0..strokes.len()).collect();
    for i in 0..strokes.len() {
        for j in i + 1..strokes.len() {
            if group[i] != group[j] && touch(&strokes[i], &strokes[j]) {
                let (from, to) = (group[j], group[i]);
                group.iter_mut().filter(|g| **g == from).for_each(|g| *g = to);
            }
        }
    }
    group
}

fn touch(a: &[Point], b: &[Point]) -> bool {
    let near = |points: &[Point], line: &[Point]| points.iter().any(|&p| pairs(line).any(|(a, b)| from_line(p, a, b) < TOUCHES));
    near(a, b) || near(b, a) || pairs(a).any(|(p, q)| pairs(b).any(|(r, s)| cross(p, q, r, s)))
}

fn cross(p: Point, q: Point, r: Point, s: Point) -> bool {
    let side = |a: Point, b: Point, c: Point| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    side(p, q, r) * side(p, q, s) < 0.0 && side(r, s, p) * side(r, s, q) < 0.0
}

/// What moves within one letter: a [`Move`] for each of its strokes, or nothing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Moves(Vec<Move>);

#[derive(Debug, Clone, Copy, PartialEq)]
struct Move {
    first: Point,
    last: Point,
    whole: Point,
}

impl Moves {
    /// Where a point of a stroke goes; `p` is where it is after the bending of the letter.
    pub(crate) fn at(&self, build: &Build, stroke: usize, point: usize, p: Point) -> Point {
        let (Some(by), Some(part)) = (self.0.get(stroke), build.parts.get(stroke)) else { return p };
        let long = part.way[part.way.len() - 1];
        let reach = (0.5 * long).clamp(1e-9, REACH);
        let share = |way: f64| (1.0 - way / reach).max(0.0).powi(2);
        let (first, last) = if long > 0.0 { (share(part.way[point]), share(long - part.way[point])) } else { (0.0, 0.0) };
        Point::new(
            p.x + by.whole.x + first * by.first.x + last * by.last.x,
            p.y + by.whole.y + first * by.first.y + last * by.last.y,
        )
    }
}

/// How a letter written another way fills the room of the first: so many times as wide, and moved to the right by this.
pub(crate) fn fitted(room: f64, width: f64) -> (f64, f64) {
    let wide = width.clamp(room - WIDER, room + WIDER);
    let k = if width > 0.0 { wide / width } else { 1.0 };
    (k, (room - width * k) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stroke(points: &[(f64, f64)]) -> Stroke {
        points.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    #[test]
    fn ends_are_free_only_where_nothing_is() {
        // "ё" of straight lines: a stem, a bar on it, two dots
        let stem = stroke(&[(0.0, -1.0), (0.0, 0.0)]);
        let bar = stroke(&[(0.0, -0.5), (0.6, -0.5)]);
        let build = Build::of(&[stem, bar, stroke(&[(0.1, -1.3)]), stroke(&[(0.4, -1.3)])]);
        let free = |i: usize| build.parts[i].ends.map(|e| matches!(e, End::Free { .. }));
        assert_eq!((free(0), free(1), free(2)), ([true, true], [false, true], [false, false]));
        assert!(matches!(build.parts[1].stands, Stands::Bar { .. }));
        assert_eq!((build.parts[2].stands, build.parts[3].stands), (Stands::Apart, Stands::Apart));
        let ring: Stroke = (0..=24).map(|i| f64::from(i) * PI / 12.0).map(|a| Point::new(a.cos() / 2.0, a.sin() / 2.0)).collect();
        assert_eq!(Build::of(&[ring]).parts[0].ends, [End::Ring, End::Ring]);
    }

    #[test]
    fn a_held_end_stays_and_a_free_one_moves_within_its_bounds() {
        let strokes = [stroke(&[(0.0, -1.0), (0.0, 0.0)]), stroke(&[(0.0, -0.5), (0.2, -0.5), (0.4, -0.5), (0.6, -1.0)])];
        let build = Build::of(&strokes);
        let mut hand = Alive::new(1, 2.0);
        let mut far: f64 = 0.0;
        for _ in 0..200 {
            let moves = hand.within(&build, 1.0);
            let held = moves.at(&build, 1, 0, strokes[1][0]);
            assert!(distance(held, strokes[1][0]) < 0.01, "{held:?}");
            far = far.max(distance(moves.at(&build, 1, 3, strokes[1][3]), strokes[1][3]));
        }
        assert!((0.1..0.5).contains(&far), "{far}");
    }

    #[test]
    fn a_letter_is_never_written_the_same_way_twice_running() {
        let mut hand = Alive::new(3, 1.0);
        let ways: Vec<usize> = (0..60).map(|_| hand.way('а', 3)).collect();
        assert!(ways.windows(2).all(|w| w[0] != w[1]));
        assert!((0..3).all(|way| ways.contains(&way)));
        assert_eq!((hand.way('б', 1), Alive::new(3, 0.0).way('а', 3)), (0, 0));
    }

    #[test]
    fn letters_go_together_and_gaps_do_not_make_a_line_longer() {
        let mut hand = Alive::new(5, 1.0);
        let stands: Vec<Stand> = (0..400).map(|_| hand.letter(0.0)).collect();
        let step = stands.windows(2).map(|w| (w[1].lean - w[0].lean).abs()).sum::<f64>() / 399.0;
        let spread = stands.iter().map(|s| s.lean.abs()).sum::<f64>() / 400.0;
        assert!(step < spread, "the slant jumps: {step} {spread}");
        assert!(stands.iter().all(|s| s.dy.abs() < 0.2 && s.dx.abs() < 0.2 && (s.size - 1.0).abs() < 0.08));
        assert!(hand.line(9).iter().sum::<f64>().abs() < 1e-12);
        assert_eq!(Alive::new(5, 0.0).letter(3.0), Stand::STILL);
    }
}
