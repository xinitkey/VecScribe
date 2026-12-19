//! Pen commands.

use crate::numbers::{coordinate, whole};
use crate::profile::{MachineProfile, Pen, PenMechanism};

/// Whether the pen touches the paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PenState {
    /// Off the paper.
    Up,
    /// On the paper.
    Down,
}

/// Moves the pen and waits for it, so that the next move starts with it settled.
#[must_use]
pub fn pen_move(pen: &Pen, to: PenState) -> Vec<String> {
    let (z, s, delay) = match to {
        PenState::Down => (pen.z_down, pen.s_down, pen.delay_down),
        PenState::Up => (pen.z_up, pen.s_up, pen.delay_up),
    };
    let mut out = vec![match pen.mechanism {
        PenMechanism::Z => format!("G1Z{}F{}", coordinate(z), whole(pen.z_feed)),
        PenMechanism::Spindle => format!("M3S{s}"),
    }];
    if delay > 0.0 {
        out.push(format!("G4P{}", coordinate(delay)));
    }
    out
}

/// Leaves the machine safe from any state: the pen off the paper, then zero if the profile says so.
///
/// `M5` comes last: on a pen driven by the spindle output it drops the signal to S0, which may be the position with the
/// pen down, so the pen must not cross the sheet after it. Where the pen stays above the sheet it must not come at all.
#[must_use]
pub fn safe_finish(profile: &MachineProfile) -> Vec<String> {
    let pen = &profile.pen;
    let falls = pen.mechanism == PenMechanism::Spindle && pen.s_down < pen.s_up;
    let mut out = vec!["G90".to_owned()];
    out.extend(pen_move(pen, PenState::Up));
    if profile.go_home {
        out.push("G0X0Y0".to_owned());
    }
    if profile.go_home || !falls {
        out.push("M5".to_owned());
    }
    out.push("G4P0.01".to_owned());
    out
}
