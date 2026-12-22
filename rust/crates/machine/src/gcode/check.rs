//! The safety check of a program.
//!
//! The controller has no soft limits, no limit switches and no homing, so nothing stops a bad program except this check.
//! It reads the program the way Grbl would, modal state included, and accepts only a few commands; anything it cannot
//! reason about is refused rather than let through.

use std::borrow::Cow;
use std::fmt;

use super::pen::PenState;
use super::stop::pen_stops;
use crate::geometry::{Envelope, Point, distance};
use crate::numbers::{general, greater, leading_number, lesser};
use crate::profile::{MachineProfile, PenMechanism};

const ALLOWED_G: [f64; 8] = [0.0, 1.0, 4.0, 17.0, 21.0, 54.0, 90.0, 94.0];
const ALLOWED_M: [f64; 5] = [3.0, 5.0, 7.0, 8.0, 9.0];
/// More than these are not listed; one is enough to refuse a program.
const MOST_VIOLATIONS: usize = 20;
/// Bytes of a line with its end that surely fit the controller's buffer.
const LONGEST_LINE: usize = 100;
/// The speed of Z when the program gives none, and the fastest one, mm/min.
const Z_FEED: f64 = 8000.0;
/// The longest wait, seconds.
const LONGEST_DWELL: f64 = 10.0;
/// Z this near to the raised pen counts as raised, mm.
const SAME_Z: f64 = 1e-6;

/// What is wrong with a line.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Fault {
    /// Longer than the buffer of the controller.
    TooLong,
    /// Not letters and numbers.
    NotPlain,
    /// A letter that may not be there, or not twice.
    Word(char),
    /// Commands that are not allowed.
    Commands(Vec<String>),
    /// A dwell without a length, or a long one.
    Dwell,
    /// A dwell with coordinates.
    DwellMoves,
    /// A feed of zero or above the limit.
    Feed(f64),
    /// S out of its range.
    Spindle(i64),
    /// `M3` without S.
    NoSpindle,
    /// A move before the units and the kind of coordinates are known.
    BeforeUnits,
    /// Coordinates without `G0` or `G1`.
    NoMotion,
    /// `G1` without a feed.
    NoFeed,
    /// Z together with X or Y.
    ZWithOthers,
    /// Z out of its range.
    ZRange(f64),
    /// A move before it is known where the pen is.
    PenUnknown,
    /// The first move lacks X or Y.
    FirstMove,
    /// Outside of what may be gone to.
    Outside(Envelope),
    /// `G0` with the pen down.
    RapidDown,
    /// Nothing in it.
    Empty,
    /// The pen stays down.
    EndsDown,
    /// A stop for another pen with this one on the paper.
    StopDown,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the line is longer than the controller's buffer"),
            Self::NotPlain => write!(f, "not a plain g-code line"),
            Self::Word(letter) => write!(f, "word {letter} is not allowed here"),
            Self::Commands(commands) => write!(f, "{} is not allowed", commands.join(", ")),
            Self::Dwell => write!(f, "a dwell must be within 0..{LONGEST_DWELL} s"),
            Self::DwellMoves => write!(f, "a dwell cannot carry coordinates"),
            Self::Feed(limit) => write!(f, "feed must be within 1..{} mm/min", general(*limit)),
            Self::Spindle(limit) => write!(f, "S must be within 0..{limit}"),
            Self::NoSpindle => write!(f, "M3 needs an S value"),
            Self::BeforeUnits => write!(f, "motion before G21 and G90"),
            Self::NoMotion => write!(f, "motion without G0 or G1"),
            Self::NoFeed => write!(f, "G1 without a feed rate"),
            Self::ZWithOthers => write!(f, "Z must move on its own"),
            Self::ZRange(limit) => write!(f, "Z must be within +-{} mm", general(*limit)),
            Self::PenUnknown => write!(f, "XY motion before the pen was raised"),
            Self::FirstMove => write!(f, "the first move must give both X and Y"),
            Self::Outside(envelope) => write!(f, "outside the allowed area ({envelope})"),
            Self::RapidDown => write!(f, "rapid move with the pen down"),
            Self::Empty => write!(f, "the program is empty"),
            Self::EndsDown => write!(f, "the program does not end with the pen up"),
            Self::StopDown => write!(f, "a stop to change the pen before it was raised"),
        }
    }
}

/// A fault and the line it was found in.
#[derive(Debug, Clone, PartialEq)]
pub struct Violation {
    /// Its number, from one, and its text; none for a program without lines.
    pub line: Option<(usize, String)>,
    /// What is wrong.
    pub fault: Fault,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some((number, text)) = &self.line {
            write!(f, "line {number} ({text}): ")?;
        }
        self.fault.fmt(f)
    }
}

/// The smallest box around the ink, mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds {
    /// Its corner of least coordinates.
    pub least: Point,
    /// Its corner of greatest coordinates.
    pub greatest: Point,
}

/// What a program does, as far as it was understood.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ProgramReport {
    /// Lines without comments and blank ones.
    pub lines: usize,
    /// How often the pen goes down.
    pub strokes: usize,
    /// Way with the pen down, mm.
    pub draw_mm: f64,
    /// Way with the pen up, mm.
    pub travel_mm: f64,
    /// How long it takes, without the waiting for another pen.
    pub seconds: f64,
    /// How often it stops for another pen.
    pub stops: usize,
    /// Where the ink is; none without any.
    pub bounds: Option<Bounds>,
    /// What is wrong, the first twenty.
    pub violations: Vec<Violation>,
}

impl ProgramReport {
    /// Whether the program may be sent.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.violations.is_empty()
    }
}

/// The program must not be sent.
#[derive(Debug, Clone, PartialEq)]
#[must_use]
pub struct UnsafeProgramError {
    /// What was found.
    pub report: Box<ProgramReport>,
}

impl fmt::Display for UnsafeProgramError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const SHOWN: usize = 3;
        let violations = &self.report.violations;
        let shown: Vec<String> = violations.iter().take(SHOWN).map(Violation::to_string).collect();
        f.write_str(&shown.join("; "))?;
        match violations.len().checked_sub(SHOWN) {
            Some(more @ 1..) => write!(f, "; and {more} more"),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for UnsafeProgramError {}

/// A line drawn with the pen down, and the lines of the program that draw it, from one.
#[derive(Debug, Clone, PartialEq)]
pub struct InkStroke {
    /// The line that lowers the pen.
    pub first: usize,
    /// The last line that moves it.
    pub last: usize,
    /// What it goes through.
    pub points: Vec<Point>,
}

/// The commands of a program: no comments, blank lines and spaces, upper case.
#[must_use]
pub fn clean_lines(gcode: &str) -> Vec<String> {
    commands(gcode).map(Cow::into_owned).collect()
}

fn commands(gcode: &str) -> impl Iterator<Item = Cow<'_, str>> {
    let mut rest = Some(gcode);
    let lines = std::iter::from_fn(move || {
        let text = rest?;
        // the lines of our own programs are as they should be, which is seen at once; any others are cleaned
        let plain = text.bytes().position(|b| !matches!(b, b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-'));
        let end = match plain {
            Some(at) if text.as_bytes()[at] != b'\n' => text[at..].find('\n').map(|more| at + more),
            end => end,
        };
        let line = end.map_or(text, |end| &text[..end]);
        rest = end.map(|end| &text[end + 1..]);
        let as_it_is = plain == end;
        let cleaned = (!as_it_is).then(|| split_lines(line).map(clean).map(Cow::Owned));
        Some(as_it_is.then_some(Cow::Borrowed(line)).into_iter().chain(cleaned.into_iter().flatten()))
    });
    lines.flatten().filter(|line| !line.is_empty() && line != "%")
}

pub(super) fn split_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(ends_line) // an empty line more or less makes no difference
}

pub(super) fn ends_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

pub(super) fn clean(raw: &str) -> String {
    let mut line = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        match c {
            ';' => break,
            '(' if let Some(end) = rest.find(')') => rest = &rest[end + 1..],
            _ => {
                if !(c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)) {
                    line.push(c);
                }
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    line.to_uppercase()
}

/// A letter and its number.
type Word = (char, f64);

/// Fills in the letters and numbers of a line; none when there is anything else in it.
fn split_words(line: &str, words: &mut Vec<Word>) -> Option<()> {
    words.clear();
    let mut rest = line;
    while let Some(letter) = rest.chars().next() {
        if !letter.is_ascii_uppercase() {
            return None;
        }
        let (number, end) = leading_number(&rest[1..])?;
        words.push((letter, number));
        rest = &rest[1 + end..];
    }
    Some(())
}

/// Whether a command is among the words.
fn has(words: &[Word], letter: char, code: f64) -> bool {
    words.contains(&(letter, code))
}

/// The values of a line.
#[derive(Debug, Clone, Copy, Default)]
struct Values {
    x: Option<f64>,
    y: Option<f64>,
    z: Option<f64>,
    f: Option<f64>,
    s: Option<f64>,
    p: Option<f64>,
}

impl Values {
    fn slot(&mut self, letter: char) -> Option<&mut Option<f64>> {
        Some(match letter {
            'X' => &mut self.x,
            'Y' => &mut self.y,
            'Z' => &mut self.z,
            'F' => &mut self.f,
            'S' => &mut self.s,
            'P' => &mut self.p,
            _ => return None,
        })
    }

    fn moves(&self) -> bool {
        self.x.is_some() || self.y.is_some() || self.z.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Motion {
    Rapid,
    Linear,
}

struct Checker<'p, 'l> {
    profile: &'p MachineProfile,
    envelope: Envelope,
    report: ProgramReport,
    /// Unknown until the first move in X and Y.
    at: Option<Point>,
    z: f64,
    /// None: not commanded yet.
    pen: Option<PenState>,
    motion: Option<Motion>,
    feed: f64,
    millimetres: bool,
    absolute: bool,
    /// None: nobody asks what is drawn.
    ink: Option<Vec<InkStroke>>,
    /// Whether the pen is up after each line.
    up: Vec<bool>,
    /// The lines that stop for another pen.
    stops: Vec<usize>,
    number: usize,
    line: Cow<'l, str>,
    /// Of the line, kept here so that not every line needs memory of its own.
    words: Vec<Word>,
}

impl<'p, 'l> Checker<'p, 'l> {
    fn run(profile: &'p MachineProfile, envelope: Envelope, gcode: &'l str, ink: Option<Vec<InkStroke>>) -> Self {
        let mut c = Self {
            profile,
            envelope,
            report: ProgramReport::default(),
            at: None,
            z: 0.0,
            pen: None,
            motion: None,
            feed: 0.0,
            millimetres: false,
            absolute: false,
            ink,
            up: Vec::new(),
            stops: pen_stops(gcode).iter().map(|stop| stop.line).collect(),
            number: 0,
            line: Cow::Borrowed(""),
            words: Vec::new(),
        };
        for (n, line) in commands(gcode).enumerate() {
            c.number = n + 1;
            c.line = line;
            if let Err(fault) = c.check_line() {
                c.bad(fault);
            }
            c.up.push(c.pen == Some(PenState::Up));
        }
        c.report.lines = c.number;
        if c.number == 0 {
            c.bad(Fault::Empty);
        } else if c.pen != Some(PenState::Up) {
            c.bad(Fault::EndsDown);
        }
        c
    }

    fn bad(&mut self, fault: Fault) {
        if self.report.violations.len() < MOST_VIOLATIONS {
            let line = (self.number > 0).then(|| (self.number, self.line.to_string()));
            self.report.violations.push(Violation { line, fault });
        }
    }

    /// An error ends the line; what is noted with `bad` does not.
    fn check_line(&mut self) -> Result<(), Fault> {
        if self.line.len() >= LONGEST_LINE && self.line.chars().count() + 1 > LONGEST_LINE {
            return Err(Fault::TooLong);
        }
        if self.line == "M0" && self.stops.contains(&self.number) {
            return self.stop();
        }
        let mut words = std::mem::take(&mut self.words);
        let done = split_words(&self.line, &mut words).ok_or(Fault::NotPlain).and_then(|()| self.check_words(&words));
        self.words = words;
        done
    }

    /// A person takes the pen out and puts another one in. Where that one is, nobody knows before it is raised.
    fn stop(&mut self) -> Result<(), Fault> {
        self.report.stops += 1;
        match self.pen.take() {
            Some(PenState::Up) => Ok(()),
            _ => Err(Fault::StopDown),
        }
    }

    fn check_words(&mut self, words: &[Word]) -> Result<(), Fault> {
        let mut values = Values::default();
        for &(letter, number) in words.iter().filter(|(letter, _)| !matches!(letter, 'G' | 'M')) {
            match values.slot(letter) {
                Some(slot @ None) => *slot = Some(number),
                _ => return Err(Fault::Word(letter)),
            }
        }
        let refused = |letter: char, allowed: &'static [f64]| {
            let bad = words.iter().filter(move |(l, code)| *l == letter && !allowed.contains(code));
            bad.map(|(letter, code)| format!("{letter}{}", general(*code)))
        };
        let bad: Vec<String> = refused('G', &ALLOWED_G).chain(refused('M', &ALLOWED_M)).collect();
        if !bad.is_empty() {
            return Err(Fault::Commands(bad));
        }
        self.apply(words, &values)
    }

    fn apply(&mut self, words: &[Word], v: &Values) -> Result<(), Fault> {
        self.millimetres |= has(words, 'G', 21.0);
        self.absolute |= has(words, 'G', 90.0);
        if let Some(feed) = v.f {
            self.set_feed(feed, if v.z.is_some() { Z_FEED } else { self.profile.motion.max_feed });
        }
        if has(words, 'G', 4.0) {
            match v.p {
                Some(seconds) if (0.0..=LONGEST_DWELL).contains(&seconds) => self.report.seconds += seconds,
                _ => self.bad(Fault::Dwell),
            }
            return if v.moves() { Err(Fault::DwellMoves) } else { Ok(()) };
        }
        for &(_, code) in words.iter().filter(|(letter, _)| *letter == 'G') {
            if code == 0.0 {
                self.motion = Some(Motion::Rapid);
            } else if code == 1.0 {
                self.motion = Some(Motion::Linear);
            }
        }
        if let Err(fault) = self.spindle(words, v) {
            self.bad(fault);
        }
        if v.moves() { self.go(v) } else { Ok(()) }
    }

    fn set_feed(&mut self, feed: f64, limit: f64) {
        if !(0.0 < feed && feed <= limit) {
            self.bad(Fault::Feed(limit));
        }
        self.feed = feed;
    }

    fn spindle(&mut self, words: &[Word], v: &Values) -> Result<(), Fault> {
        let profile = self.profile;
        let pen = &profile.pen;
        if v.s.is_some_and(|s| !(0.0..=pen.s_max as f64).contains(&s)) {
            self.bad(Fault::Spindle(pen.s_max));
        }
        if pen.mechanism != PenMechanism::Spindle {
            return Ok(());
        }
        let off = has(words, 'M', 5.0);
        if has(words, 'M', 3.0) || (v.s.is_some() && !off) {
            let s = v.s.ok_or(Fault::NoSpindle)?;
            self.set_pen(if s == pen.s_up as f64 { PenState::Up } else { PenState::Down });
        } else if off && self.pen == Some(PenState::Down) && pen.s_down != 0 {
            self.set_pen(PenState::Up);
        }
        Ok(())
    }

    fn set_pen(&mut self, to: PenState) {
        if to == PenState::Down && self.pen != Some(PenState::Down) {
            self.report.strokes += 1;
            if let Some(ink) = &mut self.ink {
                ink.push(InkStroke { first: self.number, last: self.number, points: self.at.into_iter().collect() });
            }
            if let Some(at) = self.at {
                self.extend_bounds(at);
            }
        }
        self.pen = Some(to);
    }

    fn go(&mut self, v: &Values) -> Result<(), Fault> {
        if !(self.millimetres && self.absolute) {
            return Err(Fault::BeforeUnits);
        }
        let motion = self.motion.ok_or(Fault::NoMotion)?;
        if motion == Motion::Linear && self.feed <= 0.0 {
            return Err(Fault::NoFeed);
        }
        match v.z {
            Some(_) if v.x.is_some() || v.y.is_some() => Err(Fault::ZWithOthers),
            Some(z) => self.go_z(z, motion),
            None => self.go_xy(v, motion),
        }
    }

    fn go_z(&mut self, z: f64, motion: Motion) -> Result<(), Fault> {
        let profile = self.profile;
        let pen = &profile.pen;
        if z.abs() > pen.z_limit {
            return Err(Fault::ZRange(pen.z_limit));
        }
        let feed = if motion == Motion::Linear { self.feed } else { Z_FEED };
        self.report.seconds += (z - self.z).abs() / feed * 60.0;
        self.z = z;
        if pen.mechanism == PenMechanism::Z {
            self.set_pen(if (z - pen.z_up).abs() > SAME_Z { PenState::Down } else { PenState::Up });
        }
        Ok(())
    }

    fn go_xy(&mut self, v: &Values, motion: Motion) -> Result<(), Fault> {
        let pen = self.pen.ok_or(Fault::PenUnknown)?;
        let to = match (v.x, v.y, self.at) {
            (Some(x), Some(y), _) => Point::new(x, y),
            (x, y, Some(at)) => Point::new(x.unwrap_or(at.x), y.unwrap_or(at.y)),
            _ => return Err(Fault::FirstMove),
        };
        if !self.envelope.contains(to) {
            self.bad(Fault::Outside(self.envelope));
        }
        if pen == PenState::Down && motion == Motion::Rapid {
            self.bad(Fault::RapidDown);
        }
        let length = self.at.map_or(0.0, |at| distance(at, to));
        let feed = if motion == Motion::Linear { self.feed } else { self.profile.motion.max_feed };
        self.report.seconds += self.move_seconds(length, feed, pen);
        match pen {
            PenState::Down => {
                self.report.draw_mm += length;
                if let Some(stroke) = self.ink.as_mut().and_then(|ink| ink.last_mut()) {
                    stroke.points.push(to);
                    stroke.last = self.number;
                }
                self.extend_bounds(to);
            }
            PenState::Up => self.report.travel_mm += length,
        }
        self.at = Some(to);
        Ok(())
    }

    /// A straight move; only travel is long enough for acceleration to matter.
    fn move_seconds(&self, length: f64, feed: f64, pen: PenState) -> f64 {
        let accel = self.profile.motion.max_accel;
        let speed = feed / 60.0;
        match pen {
            PenState::Down => length / speed,
            PenState::Up if length >= speed * speed / accel => length / speed + speed / accel,
            PenState::Up => 2.0 * (length / accel).sqrt(),
        }
    }

    fn extend_bounds(&mut self, p: Point) {
        let b = self.report.bounds.unwrap_or(Bounds { least: p, greatest: p });
        self.report.bounds = Some(Bounds {
            least: Point::new(lesser(b.least.x, p.x), lesser(b.least.y, p.y)),
            greatest: Point::new(greater(b.greatest.x, p.x), greater(b.greatest.y, p.y)),
        });
    }
}

/// Looks at a program; [`ProgramReport::is_ok`] tells whether it may be sent.
#[must_use]
pub fn check_program(gcode: &str, profile: &MachineProfile, envelope: Envelope) -> ProgramReport {
    Checker::run(profile, envelope, gcode, None).report
}

/// What the program draws, in coordinates of the machine.
#[must_use]
pub fn trace_program(gcode: &str, profile: &MachineProfile, envelope: Envelope) -> Vec<InkStroke> {
    let mut ink = Checker::run(profile, envelope, gcode, Some(Vec::new())).ink.unwrap_or_default();
    ink.retain(|s| !s.points.is_empty());
    ink
}

/// After each line: is the pen up, with its dwell over?
#[must_use]
pub fn pen_up_lines(gcode: &str, profile: &MachineProfile, envelope: Envelope) -> Vec<bool> {
    let settled = commands(gcode).skip(1).map(|line| !line.starts_with("G4")).chain([true]);
    let up = Checker::run(profile, envelope, gcode, None).up;
    up.into_iter().zip(settled).map(|(up, settled)| up && settled).collect()
}

/// Looks at a program, and gives its report back only when it may be sent.
///
/// # Errors
///
/// When anything in it is wrong.
pub fn require_safe(gcode: &str, profile: &MachineProfile, envelope: Envelope) -> Result<ProgramReport, UnsafeProgramError> {
    let report = check_program(gcode, profile, envelope);
    if report.is_ok() { Ok(report) } else { Err(UnsafeProgramError { report: Box::new(report) }) }
}
