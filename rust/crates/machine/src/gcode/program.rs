//! Writing a program.
//!
//! Lines are kept short (modal `G1`, 0.01 mm) because every byte has to fit the controller's buffer of 127 bytes and may
//! cross a slow link.

use super::pen::{PenState, pen_move, safe_finish};
use crate::geometry::{Point, Stroke};
use crate::numbers::{coordinate, whole};
use crate::profile::MachineProfile;

/// Millimetres, absolute, feed per minute, the XY plane, the first coordinate system.
const PROLOGUE: [&str; 5] = ["G21", "G90", "G94", "G17", "G54"];

struct Builder<'p> {
    profile: &'p MachineProfile,
    lines: Vec<String>,
    /// `G1` with the drawing feed is modal right now.
    drawing: bool,
}

/// Makes strokes in coordinates of the machine into a complete program; it has not been checked yet.
#[must_use]
pub fn build_program(strokes: &[Stroke], profile: &MachineProfile) -> String {
    let mut builder = Builder { profile, lines: PROLOGUE.map(str::to_owned).to_vec(), drawing: false };
    builder.pen(PenState::Up);
    for stroke in strokes {
        builder.stroke(stroke);
    }
    builder.lines.extend(safe_finish(profile));
    let mut text = builder.lines.join("\n");
    text.push('\n');
    text
}

impl Builder<'_> {
    fn stroke(&mut self, stroke: &[Point]) {
        let Some((&first, rest)) = stroke.split_first() else { return };
        let mut last = words(first);
        self.travel(&last);
        self.pen(PenState::Down);
        for &p in rest {
            let next = words(p);
            // nothing to draw below the resolution of the program
            if next != last {
                self.draw(&next);
                last = next;
            }
        }
        self.pen(PenState::Up);
    }

    fn travel(&mut self, words: &str) {
        let motion = &self.profile.motion;
        // G0 always runs at $110 and $111, a slower travel needs G1 and a feed
        self.lines.push(if motion.travel_feed >= motion.max_feed {
            format!("G0{words}")
        } else {
            format!("G1{words}F{}", whole(motion.travel_feed))
        });
        self.drawing = false;
    }

    fn draw(&mut self, words: &str) {
        self.lines.push(if self.drawing {
            words.to_owned()
        } else {
            format!("G1{words}F{}", whole(self.profile.motion.draw_feed))
        });
        self.drawing = true;
    }

    fn pen(&mut self, to: PenState) {
        self.lines.extend(pen_move(&self.profile.pen, to));
        self.drawing = false;
    }
}

fn words(p: Point) -> String {
    format!("X{}Y{}", coordinate(p.x), coordinate(p.y))
}
