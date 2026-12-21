//! Writing a program.
//!
//! Lines are kept short (modal `G1`, 0.01 mm) because every byte has to fit the controller's buffer of 127 bytes and may
//! cross a slow link.

use std::ops::Range;

use super::pen::{PenState, pen_move, safe_finish};
use crate::geometry::{Point, Stroke};
use crate::numbers::{push_coordinate, whole};
use crate::profile::MachineProfile;

/// Millimetres, absolute, feed per minute, the XY plane, the first coordinate system.
const PROLOGUE: [&str; 5] = ["G21", "G90", "G94", "G17", "G54"];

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
    let pen = |to| lines(&pen_move(&profile.pen, to));
    let text = lines(&PROLOGUE).into_bytes();
    let mut builder = Builder { profile, text, drawing: false, up: pen(PenState::Up), down: pen(PenState::Down) };
    builder.pen(PenState::Up);
    for stroke in strokes {
        builder.stroke(stroke);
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
