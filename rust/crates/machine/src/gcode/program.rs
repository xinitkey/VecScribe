//! Writing a program.
//!
//! Lines are kept short (modal `G1`, 0.01 mm) because every byte has to fit the controller's buffer of 127 bytes and may
//! cross a slow link.

use std::ops::Range;

use super::pen::{PenState, pen_move, safe_finish};
use super::stop::{pen_comment, stop_line};
use crate::geometry::{Point, Stroke};
use crate::numbers::{push_coordinate, whole};
use crate::pens::USUAL_PEN;
use crate::profile::MachineProfile;

/// Millimetres, absolute, feed per minute, the XY plane, the first coordinate system.
const PROLOGUE: [&str; 5] = ["G21", "G90", "G94", "G17", "G54"];

/// Strokes that are written with the same pen, one after another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenGroup<'s> {
    /// The pen, from 1.
    pub pen: u8,
    /// What the person calls it.
    pub name: &'s str,
    /// In coordinates of the machine.
    pub strokes: &'s [Stroke],
}

struct Builder<'p> {
    profile: &'p MachineProfile,
    /// In ASCII.
    text: Vec<u8>,
    /// `G1` with the drawing feed is modal right now.
    drawing: bool,
    /// What raises and what lowers the pen, the same every time.
    up: String,
    down: String,
}

/// Makes strokes in coordinates of the machine into a complete program; it has not been checked yet.
///
/// # Panics
///
/// Never: all it writes is ASCII.
#[must_use]
pub fn build_program(strokes: &[Stroke], profile: &MachineProfile) -> String {
    build_program_with_pens(&[PenGroup { pen: USUAL_PEN, name: "", strokes }], profile)
}

/// [`build_program`] for several pens: between two groups the raised pen goes to the zero, the corner where the person
/// parked the carriage by hand, and the program stops there for the next one. With one group nothing of this is seen. A
/// first group without strokes asks for the pen of the second before anything is drawn.
///
/// # Panics
///
/// Never: all it writes is ASCII.
#[must_use]
pub fn build_program_with_pens(groups: &[PenGroup<'_>], profile: &MachineProfile) -> String {
    let pen = |to| lines(&pen_move(&profile.pen, to));
    // whoever sends a saved program has to know which pen to begin with
    let first = groups.first().filter(|first| groups.len() > 1 && !first.strokes.is_empty());
    let begin = first.map(|first| pen_comment(first.pen, first.name));
    let mut text = lines(begin.as_slice()).into_bytes();
    text.extend_from_slice(lines(&PROLOGUE).as_bytes());
    let mut builder = Builder { profile, text, drawing: false, up: pen(PenState::Up), down: pen(PenState::Down) };
    builder.pen(PenState::Up);
    for (n, group) in groups.iter().enumerate() {
        if n > 0 {
            builder.change_pen(group);
        }
        for stroke in group.strokes {
            builder.stroke(stroke);
        }
    }
    builder.put(&lines(&safe_finish(profile)));
    String::from_utf8(builder.text).expect("a program is ASCII")
}

impl Builder<'_> {
    fn stroke(&mut self, stroke: &[Point]) {
        let Some((&first, rest)) = stroke.split_first() else { return };
        let mut last = self.travel(first);
        self.pen(PenState::Down);
        for &p in rest {
            last = self.draw(p, last);
        }
        self.pen(PenState::Up);
    }

    /// The pen was raised after the last stroke. The dwell is answered only when the carriage has come to the zero, and
    /// the new pen is raised before anything else.
    fn change_pen(&mut self, to: &PenGroup<'_>) {
        self.put("G0X0Y0\nG4P0.01\n");
        self.put(&stop_line(to.pen, to.name));
        self.put("\n");
        self.pen(PenState::Up);
    }

    /// Tells where the coordinates stand in the text.
    fn travel(&mut self, to: Point) -> Range<usize> {
        let motion = &self.profile.motion;
        // G0 always runs at $110 and $111, a slower travel needs G1 and a feed
        let rapid = motion.travel_feed >= motion.max_feed;
        self.put(if rapid { "G0" } else { "G1" });
        let words = self.words(to);
        if !rapid {
            self.feed(motion.travel_feed);
        }
        self.put("\n");
        self.drawing = false;
        words
    }

    /// As [`Builder::travel`], from the coordinates of the last point.
    fn draw(&mut self, to: Point, last: Range<usize>) -> Range<usize> {
        let line = self.text.len();
        if !self.drawing {
            self.put("G1");
        }
        let words = self.words(to);
        // nothing to draw below the resolution of the program
        if self.text[words.clone()] == self.text[last.clone()] {
            self.text.truncate(line);
            return last;
        }
        if !self.drawing {
            self.feed(self.profile.motion.draw_feed);
        }
        self.put("\n");
        self.drawing = true;
        words
    }

    fn pen(&mut self, to: PenState) {
        self.text.extend_from_slice(if to == PenState::Up { &self.up } else { &self.down }.as_bytes());
        self.drawing = false;
    }

    fn words(&mut self, p: Point) -> Range<usize> {
        let start = self.text.len();
        self.text.push(b'X');
        push_coordinate(&mut self.text, p.x);
        self.text.push(b'Y');
        push_coordinate(&mut self.text, p.y);
        start..self.text.len()
    }

    fn feed(&mut self, feed: f64) {
        self.put("F");
        self.put(&whole(feed));
    }

    fn put(&mut self, text: &str) {
        self.text.extend_from_slice(text.as_bytes());
    }
}

/// Every line with its end.
fn lines(lines: &[impl AsRef<str>]) -> String {
    lines.iter().flat_map(|line| [line.as_ref(), "\n"]).collect()
}
