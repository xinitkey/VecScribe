//! The rules of safety: `device/guard.py`.
//!
//! The plotter has no homing and no limits, so software is the only thing between a wrong coordinate and a crashed
//! carriage. Every movement goes through here.

use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;

use serde_json::{Value, json};
use vecscribe_machine::gcode::{PenState, ProgramReport, pen_move, require_safe};
use vecscribe_machine::geometry::{Envelope, Orientation, Point, jog_vector, travel_envelope};
use vecscribe_machine::numbers::{coordinate as fmt, rounded, whole};
use vecscribe_machine::profile::{Direction, MachineProfile, Pen, PenMechanism, ProfileStore};

use crate::grbl::{ControllerError, Grbl};

const MAX_JOG_XY: f64 = 50.0;
const MAX_JOG_Z: f64 = 2.0;
/// From the middle of the sheet. Python allows 60 mm; the window offers 8 and 10 cm as well, at the user's word
/// (2026-12-08), and 4 inches when it counts in inches: the pen is up, and the person confirms the room first.
const MAX_AXIS_TEST: f64 = 101.6;
/// Mm/min: slow enough to see it and hit the stop button.
const AXIS_TEST_FEED: f64 = 1000.0;
const FRAME_FEED: f64 = 1000.0;
/// Mm of the outline the controller knows ahead: that much runs after a cancel.
const FRAME_STEP: f64 = 20.0;
/// A long travel may run before the reply.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// `$1`: the motors are never released.
const ALWAYS_ON: f64 = 255.0;
/// `$1` of Grbl out of the box.
const USUAL_IDLE_DELAY: i64 = 25;
/// The first lines of every program.
pub const PROLOGUE: [&str; 5] = ["G21", "G90", "G94", "G17", "G54"];

/// Why something may not be done now.
#[derive(Debug, Clone, PartialEq)]
pub enum GuardError {
    /// A precondition is missing; the code is stable for the window.
    NotReady {
        /// For the window.
        code: &'static str,
        /// In English.
        message: String,
    },
    /// The controller refused or did not answer.
    Controller(ControllerError),
    /// The program breaks a rule.
    Unsafe(String),
    /// The profile could not be written.
    Store(String),
}

impl std::fmt::Display for GuardError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReady { message, .. } | Self::Unsafe(message) | Self::Store(message) => f.write_str(message),
            Self::Controller(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for GuardError {}

impl From<ControllerError> for GuardError {
    fn from(e: ControllerError) -> Self {
        Self::Controller(e)
    }
}

fn not_ready(code: &'static str, message: impl Into<String>) -> GuardError {
    GuardError::NotReady { code, message: message.into() }
}

/// `format(v, "g")` of Python for the few numbers in messages.
fn g(v: f64) -> String {
    vecscribe_machine::numbers::general(v)
}

/// `safe_finish(pen, home)`: the pen off the paper, then zero if `home`; `M5` last, and not at all where it would
/// drop a pen driven by the spindle output onto the sheet.
#[must_use]
pub fn safe_finish(pen: &Pen, home: bool) -> Vec<String> {
    let falls = pen.mechanism == PenMechanism::Spindle && pen.s_down < pen.s_up;
    let mut out = vec!["G90".to_owned()];
    out.extend(pen_move(pen, PenState::Up));
    if home {
        out.push("G0X0Y0".to_owned());
    }
    if !(falls && !home) {
        out.push("M5".to_owned());
    }
    out.push("G4P0.01".to_owned());
    out
}

/// What the guard has learnt while connected; shared by its copies.
#[derive(Debug, Default)]
struct Marks {
    /// The reset counter when the zero was set.
    origin_resets: Option<u32>,
    /// ... when the pen height was set.
    z_resets: Option<u32>,
    /// The motors, until `let_go`.
    holding: bool,
    /// Let go because nobody used the plotter; whether they were held by us till then.
    asleep: Option<bool>,
}

/// The rules, over one controller and the profile. Its copies share what it has learnt, so one of them can tell the
/// window how things stand while another waits for the machine.
#[derive(Clone)]
pub struct Guard {
    c: Grbl,
    store: Arc<ProfileStore>,
    simulated: bool,
    marks: Arc<Mutex<Marks>>,
}

impl Guard {
    /// Learns what other software relies on from a controller that was just connected.
    pub fn new(controller: Grbl, store: Arc<ProfileStore>, simulated: bool) -> Self {
        let mut guard = Self { c: controller, store, simulated, marks: Arc::default() };
        guard.learn();
        guard
    }

    /// The motors are held until `let_go`.
    pub fn holding(&self) -> bool {
        self.marks.lock().holding
    }

    /// The controller it guards.
    pub fn controller(&self) -> &Grbl {
        &self.c
    }

    /// The profile as it is now.
    pub fn profile(&self) -> MachineProfile {
        self.store.get().unwrap_or_default()
    }

    fn update(&self, patch: &Value) -> Result<MachineProfile, GuardError> {
        self.store.update(patch).map_err(|e| GuardError::Store(e.to_string()))
    }

    // -- readiness ----------------------------------------------------------- //

    /// Not after a stop either, whose reset the board may not have reported yet.
    pub fn origin_set(&self) -> bool {
        let mark = self.marks.lock().origin_resets;
        !self.c.halted() && mark.is_some_and(|r| r == self.c.info().reset_count)
    }

    /// Whether the height of a pen moved along Z is set and not lost by a restart.
    pub fn height_known(&self) -> bool {
        let mark = self.marks.lock().z_resets;
        self.profile().pen.mechanism != PenMechanism::Z || mark.is_some_and(|r| r == self.c.info().reset_count)
    }

    /// The zero no longer holds.
    pub fn forget_origin(&mut self) {
        self.marks.lock().origin_resets = None;
    }

    /// Pen, axes and zero.
    pub fn readiness(&self) -> [(&'static str, bool); 3] {
        let p = self.profile();
        [
            ("pen", p.pen.calibrated || self.simulated),
            ("axes", p.axes.calibrated || self.simulated),
            ("origin", self.origin_set() && self.height_known()),
        ]
    }

    fn require_unlocked(&self) -> Result<(), GuardError> {
        if self.c.halted() {
            return Err(not_ready("stopped", "stopped: press Unlock first"));
        }
        let state = self.c.status().state;
        match if state.is_empty() { "Idle" } else { state.as_str() } {
            "Alarm" => Err(not_ready("alarm", "the controller is in alarm: unlock it first")),
            "Hold" | "Door" => Err(not_ready("hold", "the machine is paused")),
            _ => Ok(()),
        }
    }

    /// Refuses in alarm or hold; otherwise waits for a move to finish.
    ///
    /// # Errors
    ///
    /// Stopped, in alarm, held, or still moving.
    pub fn require_still(&self) -> Result<(), GuardError> {
        if !self.c.halted() && matches!(self.c.status().state.as_str(), "Alarm" | "Hold" | "Door") {
            self.c.refresh(Duration::from_secs(1)); // it may be over
        }
        self.require_unlocked()?;
        let moving = !self.c.wait_idle(Duration::from_secs(15));
        self.require_unlocked()?;
        if moving {
            return Err(not_ready("moving", "the machine is still moving or does not answer"));
        }
        Ok(())
    }

    /// Still, calibrated, with a zero, and the carriage where the zero says.
    ///
    /// # Errors
    ///
    /// What is missing first.
    pub fn require_ready(&self) -> Result<(), GuardError> {
        self.require_still()?;
        if let Some((missing, _)) = self.readiness().into_iter().find(|(_, ok)| !ok) {
            let message = match missing {
                "pen" => "calibrate the pen heights first",
                "axes" => "calibrate the axis directions first",
                _ => "park the carriage at the sheet corner and set the zero first",
            };
            return Err(not_ready(missing, message));
        }
        if let Some(wpos) = self.c.status().wpos.filter(|w| w.len() >= 2) {
            let t = self.travel();
            let inside = (t.x_min - 2.0..=t.x_max + 2.0).contains(&wpos[0]) && (t.y_min - 2.0..=t.y_max + 2.0).contains(&wpos[1]);
            if !inside {
                return Err(not_ready(
                    "position",
                    format!(
                        "the carriage is at X{} Y{}, outside X{}..{} Y{}..{}: set the zero again",
                        g(wpos[0]),
                        g(wpos[1]),
                        g(t.x_min),
                        g(t.x_max),
                        g(t.y_min),
                        g(t.y_max)
                    ),
                ));
            }
        }
        Ok(())
    }

    /// Where the carriage may go.
    pub fn travel(&self) -> Envelope {
        let p = self.profile();
        travel_envelope(&p.axes, p.travel_x, p.travel_y)
    }

    // -- programs ------------------------------------------------------------ //

    /// Refuses unless this exact program may run on this machine right now.
    ///
    /// # Errors
    ///
    /// When the machine is not ready or the program breaks a rule.
    pub fn authorize(&self, gcode: &str) -> Result<ProgramReport, GuardError> {
        self.require_ready()?;
        require_safe(gcode, &self.profile(), self.travel()).map_err(|e| GuardError::Unsafe(e.to_string()))
    }

    /// The pen up, then home if asked.
    pub fn finish_lines(&self, home: bool) -> Vec<String> {
        safe_finish(&self.profile().pen, home)
    }

    /// The end of a cancelled job. Without a zero nobody knows the way home: only the pen is lifted.
    pub fn give_up_lines(&self) -> Vec<String> {
        if self.origin_set() {
            return self.finish_lines(self.profile().go_home);
        }
        if self.height_known() {
            let mut out = vec!["G90".to_owned()];
            out.extend(pen_move(&self.profile().pen, PenState::Up));
            return out;
        }
        Vec::new()
    }

    /// Tells a buffering bridge how to lift the pen if this client vanishes.
    ///
    /// # Errors
    ///
    /// When the bridge does not take it.
    pub fn arm_bridge(&self, armed: bool) -> Result<(), GuardError> {
        if self.c.info().bridge_rx.is_some_and(|rx| rx > 0) {
            let lines = if armed {
                let mut l = vec!["G90".to_owned()];
                l.extend(pen_move(&self.profile().pen, PenState::Up));
                l.join("|")
            } else {
                String::new()
            };
            self.c.run(&format!(";vecscribe:safe={lines}"), Duration::from_secs(5))?;
        }
        Ok(())
    }

    /// Traces the sheet's reachable outline with the pen up, to check the alignment.
    ///
    /// # Errors
    ///
    /// When the sheet does not fit the plotter.
    pub fn frame_program(&self, width: f64, height: f64) -> Result<String, GuardError> {
        let p = self.profile();
        let o = Orientation::new(&p, width, height).map_err(|e| not_ready("sheet", e.to_string()))?;
        let reach = o.reach_on_sheet();
        let (x0, y0, x1, y1) = (reach.left, reach.top, reach.right, reach.bottom);
        let feed = if FRAME_FEED < p.motion.travel_feed { FRAME_FEED } else { p.motion.travel_feed }; // time to hit stop
        let area = self.travel();
        let mut here = self.c.status().wpos.filter(|w| w.len() >= 2).map(|w| {
            // it may be a little outside, where nothing may go
            let clamp = |v: f64, lo: f64, hi: f64| {
                if v > hi {
                    hi
                } else if v < lo {
                    lo
                } else {
                    v
                }
            };
            (clamp(w[0], area.x_min, area.x_max), clamp(w[1], area.y_min, area.y_max))
        });
        let mut moves = Vec::new();
        for corner in [(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)] {
            let m = o.to_machine(Point::new(corner.0, corner.1));
            let (x, y) = (m.x, m.y);
            let parts = here.map_or(1, |h| {
                ((vecscribe_machine::geometry::distance(Point::new(h.0, h.1), m) / FRAME_STEP).ceil() as usize).max(1)
            });
            for k in 1..=parts {
                // a dwell lets nothing in before the move is over
                let at = match here {
                    Some(h) if k < parts => {
                        (h.0 + (x - h.0) * k as f64 / parts as f64, h.1 + (y - h.1) * k as f64 / parts as f64)
                    }
                    _ => (x, y),
                };
                moves.push(format!("G1X{}Y{}F{}", fmt(at.0), fmt(at.1), whole(feed)));
                moves.push("G4P0.01".to_owned());
            }
            here = Some((x, y));
        }
        let mut all: Vec<String> = PROLOGUE.iter().map(|s| (*s).to_owned()).collect();
        all.extend(pen_move(&p.pen, PenState::Up));
        all.extend(moves);
        all.extend(self.finish_lines(true));
        Ok(all.join("\n") + "\n")
    }

    // -- manual control ------------------------------------------------------ //

    fn run(&self, lines: &[String]) -> Result<(), GuardError> {
        for line in lines {
            self.c.run(line, COMMAND_TIMEOUT)?;
        }
        Ok(())
    }

    /// One jog, in machine coordinates.
    ///
    /// # Errors
    ///
    /// Stopped, too far, or beyond the height the pen may have.
    pub fn jog(&self, dx: f64, dy: f64, dz: f64) -> Result<(), GuardError> {
        self.require_unlocked()?;
        // written so that a NaN is refused too
        if !(dx.abs() <= MAX_JOG_XY && dy.abs() <= MAX_JOG_XY && dz.abs() <= MAX_JOG_Z) {
            return Err(not_ready("jog", format!("one jog may move {} mm in X/Y and {} mm in Z", g(MAX_JOG_XY), g(MAX_JOG_Z))));
        }
        let p = self.profile();
        let limit = p.pen.z_limit;
        if let Some(wpos) = self.c.status().wpos.filter(|w| w.len() >= 3)
            && dz != 0.0
            && (wpos[2] + dz).abs() > limit
            && (wpos[2] + dz).abs() > wpos[2].abs()
        {
            return Err(not_ready("jog", format!("Z stays within +-{} mm", g(limit))));
        }
        let feed = if dz != 0.0 {
            p.pen.z_feed
        } else if 2000.0 < p.motion.travel_feed {
            2000.0
        } else {
            p.motion.travel_feed
        };
        let words: String =
            [("X", dx), ("Y", dy), ("Z", dz)].iter().filter(|(_, d)| *d != 0.0).map(|(a, d)| format!("{a}{}", fmt(*d))).collect();
        if !words.is_empty() {
            self.run(&[format!("$J=G21G91{words}F{}", whole(feed))])?;
        }
        Ok(())
    }

    /// A jog as seen on the sheet (needs calibrated axes).
    ///
    /// # Errors
    ///
    /// Without calibrated axes, and what [`Guard::jog`] refuses.
    pub fn jog_page(&self, direction: Direction, distance: f64) -> Result<(), GuardError> {
        if !self.readiness()[1].1 {
            return Err(not_ready("axes", "calibrate the axis directions first"));
        }
        let v = jog_vector(&self.profile().axes, direction, distance);
        self.jog(v.x, v.y, 0.0)
    }

    /// Calibration: one slow move along one machine axis, from the middle of the sheet; a pen whose height is
    /// known is raised first.
    ///
    /// # Errors
    ///
    /// When the machine is not still, or the test is not one short move along one axis.
    pub fn axis_test(&self, dx: f64, dy: f64) -> Result<(), GuardError> {
        self.require_still()?;
        if !(dx.abs() <= MAX_AXIS_TEST && dy.abs() <= MAX_AXIS_TEST) || (dx != 0.0) == (dy != 0.0) {
            return Err(not_ready("jog", format!("a test moves one axis by at most {} mm", g(MAX_AXIS_TEST))));
        }
        let p = self.profile();
        if p.pen.calibrated && self.height_known() {
            let mut lines = vec!["G21".to_owned(), "G90".to_owned(), "G54".to_owned()];
            lines.extend(pen_move(&p.pen, PenState::Up));
            self.run(&lines)?;
        }
        let word = if dx != 0.0 { format!("X{}", fmt(dx)) } else { format!("Y{}", fmt(dy)) };
        self.run(&[format!("$J=G21G91{word}F{}", whole(AXIS_TEST_FEED))])
    }

    /// Where the carriage stands once it does, and how many resets there were.
    ///
    /// # Errors
    ///
    /// When it does not stand still or does not report.
    pub fn position(&self) -> Result<(f64, f64, u32), GuardError> {
        self.require_still()?;
        let mpos = self
            .c
            .status()
            .mpos
            .filter(|m| m.len() >= 2)
            .ok_or_else(|| not_ready("moving", "the machine does not report its position"))?;
        Ok((mpos[0], mpos[1], self.c.info().reset_count))
    }

    /// The pen down or up.
    ///
    /// # Errors
    ///
    /// When the machine is not still or the height is not known.
    pub fn pen(&self, down: bool) -> Result<(), GuardError> {
        self.require_still()?;
        if !self.height_known() {
            return Err(not_ready("height", "set the pen height (Z = 0) or the zero first"));
        }
        let mut lines = vec!["G21".to_owned(), "G90".to_owned()];
        lines.extend(pen_move(&self.profile().pen, if down { PenState::Down } else { PenState::Up }));
        self.run(&lines)
    }

    /// Calibration: the pen to a raw value, within hard limits.
    ///
    /// # Errors
    ///
    /// When the value is not a number or beyond the limits.
    pub fn pen_probe(&self, mechanism: PenMechanism, value: f64) -> Result<(), GuardError> {
        self.require_still()?;
        let pen = self.profile().pen.clone();
        if !value.is_finite() {
            return Err(not_ready("jog", "not a number"));
        }
        if mechanism == PenMechanism::Z {
            if value.abs() > pen.z_limit {
                return Err(not_ready("jog", format!("Z stays within +-{} mm", g(pen.z_limit))));
            }
            let feed = if 500.0 < pen.z_feed { 500.0 } else { pen.z_feed };
            return self.run(&["G21".into(), "G90".into(), "G54".into(), format!("G1Z{}F{}", fmt(value), whole(feed))]);
        }
        let s = value.round_ties_even() as i64;
        if !(0..=pen.s_max).contains(&s) {
            return Err(not_ready("jog", format!("S stays within 0..{}", pen.s_max)));
        }
        self.run(&[format!("M3S{s}")])
    }

    /// `M5`.
    ///
    /// # Errors
    ///
    /// When it is refused.
    pub fn pen_off(&self) -> Result<(), GuardError> {
        self.run(&["M5".to_owned()])
    }

    /// The carriage is parked at the sheet corner with the pen raised. X and Y go to G54; the height goes to G92,
    /// which the controller forgets when it restarts: without power the spring lifts the pen.
    ///
    /// # Errors
    ///
    /// When the machine is not still or a line is refused.
    pub fn zero(&mut self) -> Result<(), GuardError> {
        self.require_still()?;
        let pen = self.profile().pen.clone();
        self.run(&["G21".into(), "G54".into(), "G10L20P1X0Y0".into()])?;
        if pen.mechanism == PenMechanism::Z {
            self.set_height(pen.z_up)?;
        }
        self.refresh_offsets()?;
        let resets = self.c.info().reset_count;
        self.marks.lock().origin_resets = Some(resets);
        Ok(())
    }

    /// Calibration: the pen's present height is Z0.
    ///
    /// # Errors
    ///
    /// When the machine is not still or a line is refused.
    pub fn zero_z(&mut self) -> Result<(), GuardError> {
        self.require_still()?;
        self.run(&["G21".into(), "G54".into()])?;
        self.set_height(0.0)?;
        self.refresh_offsets()
    }

    /// Calibration: the pen is raised now, so this is the profile's "up".
    ///
    /// # Errors
    ///
    /// When the machine is not still or a line is refused.
    pub fn pen_is_up(&mut self) -> Result<(), GuardError> {
        self.require_still()?;
        let pen = self.profile().pen.clone();
        if pen.mechanism == PenMechanism::Z {
            self.run(&["G21".into(), "G54".into()])?;
            self.set_height(pen.z_up)?;
            self.refresh_offsets()?;
        }
        Ok(())
    }

    fn set_height(&mut self, z: f64) -> Result<(), GuardError> {
        self.run(&[format!("G92Z{}", fmt(z))])?;
        let resets = self.c.info().reset_count;
        self.marks.lock().z_resets = Some(resets);
        Ok(())
    }

    /// To the zero, the pen raised first.
    ///
    /// # Errors
    ///
    /// When the machine is not ready.
    pub fn go_to_origin(&self) -> Result<(), GuardError> {
        self.require_ready()?;
        let mut lines = vec!["G21".to_owned(), "G90".to_owned(), "G54".to_owned()];
        lines.extend(pen_move(&self.profile().pen, PenState::Up));
        lines.push("G0X0Y0".to_owned());
        self.run(&lines)
    }

    /// G54 as it was before VecScribe, for other software.
    ///
    /// # Errors
    ///
    /// When it was never recorded, or a line is refused.
    pub fn restore_g54(&mut self) -> Result<(), GuardError> {
        let saved = self.profile().original_g54.clone().ok_or_else(|| not_ready("g54", "the original G54 was never recorded"))?;
        let mut marks = self.marks.lock();
        (marks.origin_resets, marks.z_resets) = (None, None);
        drop(marks);
        let words: String = ["X", "Y", "Z"].iter().zip(&saved).map(|(a, v)| format!("{a}{v:.3}")).collect();
        self.run(&["G92.1".into(), format!("G10L2P1{words}")])?;
        self.refresh_offsets()
    }

    fn refresh_offsets(&self) -> Result<(), GuardError> {
        self.run(&["$#".to_owned()])?;
        let info = self.c.info();
        if let (Some(g54), Some(_)) = (info.offsets.get("G54"), info.status.mpos.as_ref()) {
            // do not wait for the next status report that carries WCO
            let g92 = info.offsets.get("G92").cloned().unwrap_or_else(|| vec![0.0, 0.0, 0.0]);
            self.c.adopt_offset(g54.iter().zip(&g92).map(|(a, b)| a + b).collect());
        }
        Ok(())
    }

    /// Ends a stop or an alarm; the zero is forgotten.
    ///
    /// # Errors
    ///
    /// When `$X` is refused.
    pub fn unlock(&mut self) -> Result<(), GuardError> {
        let mut marks = self.marks.lock();
        (marks.origin_resets, marks.z_resets) = (None, None);
        drop(marks);
        Ok(self.c.unlock()?)
    }

    // -- motors -------------------------------------------------------------- //

    /// Right after connecting: as the person chose; not when it has to wait.
    ///
    /// # Errors
    ///
    /// When the profile cannot be written.
    pub fn hold_motors(&mut self) -> Result<(), GuardError> {
        let now = self.c.info().settings.get(&1).copied();
        let Some(now) = now.filter(|_| !self.simulated) else { return Ok(()) };
        let mut p = self.profile();
        if !p.hold_motors && now == ALWAYS_ON && (p.original_idle_delay.filter(|d| *d != 0).unwrap_or(255) as f64) < ALWAYS_ON {
            p = self.update(&json!({ "hold_motors": true }))?; // an earlier version wrote it for good
        }
        if !p.hold_motors {
            return Ok(());
        }
        self.marks.lock().holding = true;
        if now != ALWAYS_ON && matches!(self.c.status().state.as_str(), "Idle" | "Alarm") {
            let _ = self.write_delay(255); // the window still offers it
        }
        Ok(())
    }

    /// Holds the motors between moves from now on, until `let_go`.
    ///
    /// # Errors
    ///
    /// When the machine is not still, or the setting is refused.
    pub fn keep_motors_on(&mut self) -> Result<(), GuardError> {
        self.require_still()?;
        if !self.simulated {
            self.update(&json!({ "hold_motors": true }))?;
            self.marks.lock().holding = true;
        }
        if self.c.info().settings.get(&1) != Some(&ALWAYS_ON) {
            self.write_delay(255)?;
        }
        Ok(())
    }

    /// Back to releasing them after every move.
    ///
    /// # Errors
    ///
    /// When the machine is not still, or the setting is refused.
    pub fn free_motors(&mut self) -> Result<(), GuardError> {
        self.require_still()?;
        self.write_delay(self.idle_delay())?;
        if !self.simulated {
            self.update(&json!({ "hold_motors": false }))?;
        }
        self.marks.lock().holding = false;
        Ok(())
    }

    /// Nobody uses the plotter: motors off until [`Guard::wake`], and nothing moves. The board restarts for it, so the
    /// zero and the height of the pen are forgotten; with the motors off the carriage may be moved anyway.
    ///
    /// # Errors
    ///
    /// When the board does not do it: the motors may still be on.
    pub fn sleep(&mut self) -> Result<(), GuardError> {
        if self.motors() == "released" || self.asleep() {
            return Ok(());
        }
        let held = self.holding();
        self.c.rest(&format!("$1={}", self.idle_delay()))?;
        {
            let mut marks = self.marks.lock();
            (marks.holding, marks.asleep) = (false, Some(held));
        }
        let _ = self.run(&["$$".to_owned()]); // only to show it
        Ok(())
    }

    /// Whether the motors were let go by [`Guard::sleep`].
    pub fn asleep(&self) -> bool {
        self.marks.lock().asleep.is_some()
    }

    /// The motors hold again from the next move on, as before the sleep.
    ///
    /// # Errors
    ///
    /// When the setting is refused; it still sleeps then.
    pub fn wake(&mut self) -> Result<(), GuardError> {
        let Some(held) = self.marks.lock().asleep else { return Ok(()) };
        self.require_unlocked()?;
        self.write_delay(255)?;
        let mut marks = self.marks.lock();
        (marks.holding, marks.asleep) = (held, None);
        Ok(())
    }

    /// Before disconnecting: the old setting, motors off. False if they may still be on.
    pub fn let_go(&mut self) -> bool {
        if self.marks.lock().asleep.take() == Some(false) {
            // the board held them by itself: so it does again after the next move
            let _ = self.write_delay(255);
        }
        if !self.holding() {
            return true;
        }
        if self.c.power_down(&format!("$1={}", self.idle_delay())).is_err() {
            return false;
        }
        self.marks.lock().holding = false;
        true
    }

    /// The `$1` that lets the motors go after a move, as the board had it.
    pub fn idle_delay(&self) -> i64 {
        match self.profile().original_idle_delay {
            Some(original) if original < 255 => original,
            _ => USUAL_IDLE_DELAY,
        }
    }

    fn write_delay(&self, value: i64) -> Result<(), GuardError> {
        self.run(&[format!("$1={value}"), "$$".to_owned()])
    }

    /// "released" after each move, "held" until disconnecting, "always" on, or "asleep".
    pub fn motors(&self) -> &'static str {
        if self.asleep() {
            return "asleep";
        }
        if self.c.info().settings.get(&1).copied().unwrap_or(ALWAYS_ON) < ALWAYS_ON {
            return "released";
        }
        if self.holding() || self.simulated { "held" } else { "always" }
    }

    /// Remembers what other software relies on; takes limits from a new machine.
    fn learn(&mut self) {
        if self.simulated {
            return;
        }
        let (info, p) = (self.c.info(), self.profile());
        let mut patch = serde_json::Map::new();
        if p.original_g54.is_none()
            && let Some(g54) = info.offsets.get("G54")
        {
            patch.insert("original_g54".into(), json!(g54));
        }
        if p.original_idle_delay.is_none()
            && let Some(delay) = info.settings.get(&1)
        {
            patch.insert("original_idle_delay".into(), json!(delay.trunc() as i64));
        }
        if !p.pen.calibrated && !p.axes.calibrated {
            let feeds: Vec<f64> = [110, 111].iter().filter_map(|k| info.settings.get(k).copied()).filter(|f| *f > 0.0).collect();
            if let Some(least) = feeds.iter().copied().reduce(|a, b| if b < a { b } else { a })
                && least >= p.motion.travel_feed
                && least <= 20000.0
            {
                patch.insert("motion".into(), json!({ "max_feed": least }));
            }
            let s30 = info.settings.get(&30).copied().unwrap_or(0.0);
            if (1.0..=1000.0).contains(&s30) {
                let s_max = s30.trunc() as i64;
                patch.insert("pen".into(), json!({ "s_max": s_max, "s_down": p.pen.s_down.min(s_max) }));
            }
        }
        if !patch.is_empty() {
            let _ = self.update(&Value::Object(patch));
        }
    }

    /// Readiness, bridge, version, stop, simulation and motors, for the window.
    pub fn status(&self) -> Value {
        let info = self.c.info();
        let ready: serde_json::Map<String, Value> = self.readiness().iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect();
        json!({ "readiness": ready, "bridge": info.bridge_rx.is_some_and(|rx| rx > 0), "version": info.version,
                "stopped": self.c.halted(), "simulated": self.simulated, "motors": self.motors() })
    }
}

/// `round(v, 3)` of Python, for positions.
#[must_use]
pub fn round3(v: f64) -> f64 {
    rounded(v, 3)
}
