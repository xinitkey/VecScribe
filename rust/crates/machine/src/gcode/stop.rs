//! The stop at which a person changes the pen.
//!
//! In a program it is `M0` with a comment that names the pen: `M0 (pen 2: blue)`. Other software sends the `M0` and the
//! controller holds until it is told to go on. Our own does not send it, because a controller that holds takes neither
//! a jog nor a new height for the pen: the job ends its part of the program there and goes on with a new one.

use super::check::{clean, ends_line, split_lines};
use crate::pens::MOST_PENS;

/// What every stop begins with; an `M0` without it is refused as any other command we do not write.
const OPENING: &str = "M0 (pen ";
/// The longest name that is written into a program.
const LONGEST_NAME: usize = 30;

/// Names a pen in a comment. A name with anything but plain letters and digits is left out: the controller takes some
/// signs for commands even there, and a bracket would end the comment.
pub(super) fn pen_comment(pen: u8, name: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '-');
    if name.trim().is_empty() || name.len() > LONGEST_NAME || !name.chars().all(plain) {
        format!("(pen {pen})")
    } else {
        format!("(pen {pen}: {name})")
    }
}

/// The line that stops for this pen.
pub(super) fn stop_line(pen: u8, name: &str) -> String {
    format!("M0 {}", pen_comment(pen, name))
}

/// A stop in a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PenStop {
    /// Which line it is, from one, comments and blank lines not counted.
    pub line: usize,
    /// The pen that is to be put in.
    pub pen: u8,
}

/// Where a program stops for another pen: only stops exactly as we write them.
#[must_use]
pub fn pen_stops(gcode: &str) -> Vec<PenStop> {
    if !gcode.contains(OPENING) {
        return Vec::new();
    }
    let commands = split_lines(gcode).filter(|raw| !matches!(clean(raw).as_str(), "" | "%"));
    commands.zip(1..).filter_map(|(raw, line)| Some(PenStop { line, pen: pen_of(raw)? })).collect()
}

/// The program up to its first stop, without it: what may be sent before the person is asked for the next pen.
#[must_use]
pub fn until_stop(gcode: &str) -> &str {
    let mut at = 0;
    for line in gcode.split_inclusive(ends_line) {
        if pen_of(line.trim_end_matches(ends_line)).is_some() {
            return &gcode[..at];
        }
        at += line.len();
    }
    gcode
}

fn pen_of(raw: &str) -> Option<u8> {
    let said = raw.strip_prefix(OPENING)?.strip_suffix(')')?;
    let (number, name) = said.split_once(": ").unwrap_or((said, ""));
    let pen = number.parse().ok().filter(|pen| (1..=MOST_PENS).contains(pen))?;
    (stop_line(pen, name) == raw).then_some(pen)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_names_its_pen_in_plain_letters() {
        assert_eq!(stop_line(2, "blue 0.5"), "M0 (pen 2: blue 0.5)");
        // `?`, `!` and `~` are commands to the controller wherever they stand
        for name in ["", "  ", "синяя", "a)G0X9", "why?", "stop!", "~", "a;b", "a\nG0X9", &"x".repeat(31)] {
            assert_eq!(stop_line(3, name), "M0 (pen 3)", "{name:?}");
        }
    }

    #[test]
    fn stops_are_found_by_the_numbers_of_their_lines() {
        let gcode = "(pen 1: black)\nG21\n\n; a note\nG90\r\nM0 (pen 2: blue)\n%\nG0X1Y1\nM0 (pen 4)\n";
        assert_eq!(pen_stops(gcode), [PenStop { line: 3, pen: 2 }, PenStop { line: 5, pen: 4 }]);
        assert!(pen_stops("G21\nG90\n").is_empty());
        assert_eq!(until_stop(gcode), "(pen 1: black)\nG21\n\n; a note\nG90\r\n");
        assert_eq!(until_stop("G21\nG90"), "G21\nG90");
        assert_eq!(until_stop("G21\rM0 (pen 2)\rG90"), "G21\r");
    }

    #[test]
    fn only_a_stop_as_we_write_it_is_one() {
        for raw in
            ["M0", "M0 (pen 0)", "M0 (pen 5)", "M0 (pen +2)", "M0 (pen 2) G0X1", "M0 (pen 2:)", "M0 (pen 2: a)b)", "M00 (pen 2)"]
        {
            assert_eq!(pen_of(raw), None, "{raw}");
        }
        assert_eq!((pen_of("M0 (pen 2)"), pen_of("M0 (pen 2: a b)")), (Some(2), Some(2)));
    }
}
