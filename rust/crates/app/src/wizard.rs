//! The calibration step by step, as `web/wizard.js` of the Python version: the plotter moves a little, the person
//! says what they saw. Nothing is saved before the answers agree with each other.
//!
//! What is pressed runs away from the window: [`Wizard::press`] gets a copy of the wizard, does it with the plotter,
//! shows how it goes through `show`, and the window takes the copy back when it is over.

mod screens;

pub use screens::{Msg, Seen};

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::json;
use vecscribe_device::plotter::{Command, Plotter, PlotterError, PlotterStatus};
use vecscribe_machine::profile::{Corner, Direction, MachineProfile, PenMechanism};

use crate::i18n::Lang;
use crate::units::Units;

/// Mm kept from the far stop.
const MARGIN: f64 = 2.0;
/// Mm: the first move that shows which way the pen goes.
const PEN_TRY: f64 = 1.0;
/// Mm.
const LEAST_FIELD: f64 = 20.0;
/// Mm a press moves on the arrows check. Python moves 1 cm; 3 cm at the user's word (2026-12-08): a 1 cm move is
/// sometimes hard to see.
const ARROW_STEP: f64 = 30.0;
/// A new screen ignores clicks that long: the buttons of two screens lie on top of each other.
pub const SETTLE: Duration = Duration::from_millis(600);

/// The axis tests in their order: X+, X−, Y+, Y−.
const TESTS: [(Axis, f64); 4] = [(Axis::X, 1.0), (Axis::X, -1.0), (Axis::Y, 1.0), (Axis::Y, -1.0)];

/// The four answers in the order of the page.
pub const DIRECTIONS: [Direction; 4] = [Direction::Up, Direction::Left, Direction::Right, Direction::Down];
pub const CORNERS: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];

/// Every opening, and every stop, gets a number of its own: what was begun under another one is over.
static OPENINGS: AtomicU64 = AtomicU64::new(1);

fn fresh() -> u64 {
    OPENINGS.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Axis {
    X,
    Y,
}

pub fn arrow(d: Direction) -> &'static str {
    match d {
        Direction::Up => "↑",
        Direction::Left => "←",
        Direction::Right => "→",
        Direction::Down => "↓",
    }
}

fn opposite(d: Direction) -> Direction {
    match d {
        Direction::Up => Direction::Down,
        Direction::Down => Direction::Up,
        Direction::Left => Direction::Right,
        Direction::Right => Direction::Left,
    }
}

/// As the profile names it.
pub fn direction_name(d: Direction) -> &'static str {
    match d {
        Direction::Right => "right",
        Direction::Left => "left",
        Direction::Up => "up",
        Direction::Down => "down",
    }
}

/// The key of its text.
pub fn direction_key(d: Direction) -> &'static str {
    match d {
        Direction::Right => "dirRight",
        Direction::Left => "dirLeft",
        Direction::Up => "dirUp",
        Direction::Down => "dirDown",
    }
}

/// As the profile names it.
pub fn corner_name(c: Corner) -> &'static str {
    match c {
        Corner::TopLeft => "top-left",
        Corner::TopRight => "top-right",
        Corner::BottomLeft => "bottom-left",
        Corner::BottomRight => "bottom-right",
    }
}

/// The key of its text.
pub fn corner_key(c: Corner) -> &'static str {
    match c {
        Corner::TopLeft => "topLeft",
        Corner::TopRight => "topRight",
        Corner::BottomLeft => "bottomLeft",
        Corner::BottomRight => "bottomRight",
    }
}

fn far_corner(c: Corner) -> Corner {
    match c {
        Corner::TopLeft => Corner::BottomRight,
        Corner::TopRight => Corner::BottomLeft,
        Corner::BottomLeft => Corner::TopRight,
        Corner::BottomRight => Corner::TopLeft,
    }
}

/// `Math.round` of JavaScript: halves go up.
pub fn js_round(v: f64) -> f64 {
    let floor = v.floor();
    if v - floor >= 0.5 { floor + 1.0 } else { floor }
}

/// To a tenth, as the page rounds heights.
pub fn tenth(v: f64) -> f64 {
    js_round(v * 10.0) / 10.0
}

/// A number as JavaScript writes it.
pub fn js_number(v: f64) -> String {
    format!("{v}")
}

/// What the wizard is set up for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Pen,
    Axes,
    /// The directions are known, only the area is wrong.
    Field,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    PenKind,
    PenUp,
    PenWay,
    PenDead,
    PenDown,
    PenLift,
    Servo,
    PenDone,
    Middle,
    Tests,
    Trouble,
    Arrows,
    Corner,
    Far,
    Typed,
    Park,
    AxesDone,
    Outline,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Phase {
    #[default]
    None,
    Ask,
    Moving,
    Back,
    Problem,
    Running,
}

/// Where the carriage stood, and the restarts so far.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub x: f64,
    pub y: f64,
    pub resets: u32,
}

/// A value of a text: given, or a text of its own.
#[derive(Debug, Clone, PartialEq)]
pub enum Filled {
    Text(String),
    Key(&'static str),
    /// Mm, told in these units.
    Length(f64, Units),
    /// Width by height, mm.
    Area(f64, f64, Units),
}

/// A text of the page with its values, told in the language of the moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    pub key: &'static str,
    pub values: Vec<(&'static str, Filled)>,
}

impl Said {
    fn new(key: &'static str, values: Vec<(&'static str, Filled)>) -> Self {
        Self { key, values }
    }

    pub fn text(&self, lang: Lang) -> String {
        let values: Vec<(&str, String)> = self
            .values
            .iter()
            .map(|(name, v)| {
                let v = match v {
                    Filled::Text(t) => t.clone(),
                    Filled::Key(k) => lang.t(k),
                    Filled::Length(mm, units) => units.length(*mm, lang),
                    Filled::Area(w, h, units) => units.area(*w, *h, lang),
                };
                (*name, v)
            })
            .collect();
        lang.tf(self.key, &values)
    }
}

fn text(v: impl Into<String>) -> Filled {
    Filled::Text(v.into())
}

/// Why a step did not go through.
#[derive(Debug, Clone, PartialEq)]
pub enum Trouble {
    Plotter(PlotterError),
    Said(Said),
}

impl From<PlotterError> for Trouble {
    fn from(e: PlotterError) -> Self {
        Self::Plotter(e)
    }
}

/// How a step of the wizard goes.
#[derive(Debug, Clone)]
pub enum Progress {
    /// The wizard while the step goes on.
    Shown(Wizard),
    /// When it is over, and why it failed.
    Done(Wizard, Option<Trouble>),
}

/// The heights found.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Found {
    Z { up: f64, down: f64 },
    Servo { up: i64, down: i64 },
}

/// The area measured so far, the margin taken off.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FieldNow {
    pub width: f64,
    pub height: f64,
    pub ok: bool,
}

/// A button of the wizard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    ChoosePen(PenMechanism),
    JogZ(f64),
    IsUp,
    WayTry,
    WayDown,
    WayUp,
    WayNone,
    Again,
    /// Negative: higher.
    Lower(f64),
    Writes,
    LiftNo,
    LiftAgain,
    LiftYes,
    Servo(i64),
    TakeUp,
    TakeDown,
    SaveServo,
    ToAxes,
    KeepMotors,
    RawJog {
        dx: f64,
        dy: f64,
    },
    Start,
    Answer(Direction),
    Trouble,
    Repeat,
    FromMiddle,
    RepeatPair,
    Restart,
    Nudge(Direction),
    ArrowsYes,
    TypeField,
    Next,
    FarHere,
    Measure,
    TypedNext,
    ToFar,
    ParkHere,
    ToPen,
    Outline {
        width: f64,
        height: f64,
    },
    Unlock,
    Finish,
}

/// A choice on a screen that moves nothing.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    Distance(f64),
    Agree(bool),
    Step(f64),
    Corner(Corner),
    Width(String),
    Height(String),
    /// The question before the motors are kept on.
    AskMotors(bool),
}

/// The state of the wizard; the window keeps one while it is open.
#[derive(Debug, Clone, PartialEq)]
pub struct Wizard {
    pub stage: Stage,
    pub screen: Screen,
    pub phase: Phase,
    pub problem: Option<Said>,
    /// Something is being done: the buttons wait.
    pub busy: bool,
    pub opened: u64,
    /// How lengths are told and which steps are offered.
    pub units: Units,
    /// Mm of an axis test: 8 cm (3 inches) unless chosen otherwise.
    pub distance: f64,
    pub agreed: bool,
    /// Mm of a nudge.
    pub step: f64,
    /// The pen was lowered by the wizard and not raised again.
    pub probing: bool,
    pub z: f64,
    /// Which way of Z lowers the pen.
    pub sign: f64,
    pub pen: Option<Found>,
    pub s: i64,
    pub servo_up: Option<i64>,
    pub servo_down: Option<i64>,
    /// Where the axis tests began.
    pub centre: Option<Spot>,
    pub at: usize,
    pub answers: Vec<Direction>,
    pub x_dir: Direction,
    pub y_dir: Direction,
    pub corner: Corner,
    /// Typed instead of measured.
    pub field: Option<(f64, f64)>,
    pub far: Option<Spot>,
    pub here: Option<Spot>,
    pub result: (f64, f64),
    pub width: String,
    pub height: String,
    pub asking_motors: bool,
    /// The profile was saved: the window says so and lays the note out again.
    pub saved: bool,
    /// The wizard is over.
    pub close: bool,
}

impl Wizard {
    /// Opens it for a stage, over the profile of the moment.
    pub fn open(stage: Stage, profile: &MachineProfile, units: Units) -> Self {
        let axes = &profile.axes;
        let mut w = Self {
            stage,
            screen: Screen::PenKind,
            phase: Phase::None,
            problem: None,
            busy: false,
            opened: fresh(),
            units,
            distance: units.distances().1,
            agreed: false,
            step: units.wizard_steps()[2],
            probing: false,
            z: profile.pen.z_up,
            sign: 1.0,
            pen: None,
            s: profile.pen.s_up,
            servo_up: None,
            servo_down: None,
            centre: None,
            at: 0,
            answers: Vec::new(),
            x_dir: axes.x_dir,
            y_dir: axes.y_dir,
            corner: axes.corner,
            field: None,
            far: None,
            here: None,
            result: (0.0, 0.0),
            width: String::new(),
            height: String::new(),
            asking_motors: false,
            saved: false,
            close: false,
        };
        w.go(match stage {
            Stage::Field => Screen::Corner,
            Stage::Pen => Screen::PenKind,
            Stage::Axes => Screen::Middle,
        });
        w
    }

    /// The title's key.
    pub fn title(&self) -> &'static str {
        match self.stage {
            Stage::Pen => "wPen",
            Stage::Axes => "wAxes",
            Stage::Field => "wReach",
        }
    }

    /// What tells one screen from another: a new one ignores clicks for a moment.
    pub fn key(&self) -> (u64, Screen, bool, usize) {
        (self.opened, self.screen, self.phase == Phase::Ask, self.at)
    }

    fn go(&mut self, screen: Screen) {
        self.phase = Phase::None;
        self.problem = None;
        self.asking_motors = false;
        self.screen = screen;
    }

    /// A choice that moves nothing.
    pub fn edit(&mut self, edit: Edit) {
        match edit {
            Edit::Distance(d) => self.distance = d,
            Edit::Agree(on) => self.agreed = on,
            Edit::Step(s) => self.step = s,
            Edit::Corner(c) => self.corner = c,
            Edit::Width(t) => self.width = t,
            Edit::Height(t) => self.height = t,
            Edit::AskMotors(on) => self.asking_motors = on,
        }
    }

    /// With every status report: a stop ends whatever was going on; an outline that ends is asked about. True when
    /// the plotter is gone and the wizard has to close.
    pub fn status(&mut self, s: &PlotterStatus) -> bool {
        if !s.connected {
            return true;
        }
        let stopped = s.stopped || s.machine.state == "Alarm";
        if stopped && self.screen != Screen::Stopped {
            self.probing = false;
            self.go(Screen::Stopped);
            self.opened = fresh();
            self.busy = false;
            return false;
        }
        if self.screen == Screen::Outline && self.phase == Phase::Running && !s.job.running() {
            self.phase = if s.job.state == "done" { Phase::Ask } else { Phase::None };
        }
        false
    }

    /// Closed with the pen lowered: it is raised again.
    pub fn closing(&mut self, s: &PlotterStatus, profile: &MachineProfile) -> Option<Command> {
        let raise = self.probing && s.connected && !s.stopped;
        self.probing = false;
        raise.then_some(Command::PenProbe { mechanism: PenMechanism::Z, value: profile.pen.z_up })
    }

    // -- the pen ------------------------------------------------------------- //

    fn depth(&self, profile: &MachineProfile) -> f64 {
        self.sign * (self.z - profile.pen.z_up)
    }

    /// How far the pen is lowered, for the screen.
    pub fn depth_now(&self, profile: &MachineProfile) -> f64 {
        self.depth(profile)
    }

    fn probe_to(&mut self, p: &Plotter, z: f64) -> Result<(), Trouble> {
        self.probing = z != p.profile().pen.z_up;
        let value = tenth(z);
        p.command(Command::PenProbe { mechanism: PenMechanism::Z, value })?;
        self.z = value;
        Ok(())
    }

    fn lower(&mut self, p: &Plotter, by: f64) -> Result<(), Trouble> {
        let profile = p.profile();
        let pen = &profile.pen;
        let z = pen.z_up + self.sign * (self.depth(&profile) + by).max(0.0);
        if z.abs() > pen.z_limit {
            return Err(Trouble::Said(Said::new("wPenLimit", vec![("n", Filled::Length(pen.z_limit, self.units))])));
        }
        self.probe_to(p, z)
    }

    fn choose_pen(&mut self, p: &Plotter, mechanism: PenMechanism) -> Result<(), Trouble> {
        if p.profile().pen.mechanism != mechanism {
            let name = if mechanism == PenMechanism::Z { "z" } else { "spindle" };
            p.update_profile(&json!({ "pen": { "mechanism": name, "calibrated": false } }))?;
        }
        self.go(if mechanism == PenMechanism::Z { Screen::PenUp } else { Screen::Servo });
        (self.s, self.servo_up, self.servo_down) = (p.profile().pen.s_up, None, None);
        Ok(())
    }

    fn save(&mut self, p: &Plotter, patch: &serde_json::Value) -> Result<(), Trouble> {
        p.update_profile(patch)?;
        self.saved = true;
        Ok(())
    }

    fn pen_finished(&mut self, p: &Plotter) -> Result<(), Trouble> {
        self.probing = false;
        let patch = match self.pen {
            Some(Found::Z { up, down }) => json!({ "pen": { "z_up": up, "z_down": down, "calibrated": true } }),
            Some(Found::Servo { up, down }) => json!({ "pen": { "s_up": up, "s_down": down, "calibrated": true } }),
            None => json!({ "pen": { "calibrated": true } }),
        };
        self.save(p, &patch)?;
        let s = p.status();
        if s.simulated || ready(&s, "axes") {
            self.go(Screen::PenDone);
        } else {
            self.stage = Stage::Axes;
            self.go(Screen::Middle);
        }
        Ok(())
    }

    // -- the axes ------------------------------------------------------------ //

    fn shift(&self, p: &Plotter, axis: Axis, distance: f64) -> Result<Spot, Trouble> {
        let (dx, dy) = if axis == Axis::X { (distance, 0.0) } else { (0.0, distance) };
        p.command(Command::AxisTest { dx, dy })?;
        settled(p)
    }

    fn run_test(&mut self, p: &Plotter, show: &dyn Fn(&Self)) -> Result<(), Trouble> {
        let (axis, sign) = TESTS[self.at];
        self.phase = Phase::Moving;
        show(self);
        self.shift(p, axis, sign * self.distance)?;
        self.phase = Phase::Ask;
        Ok(())
    }

    fn go_back(&mut self, p: &Plotter, show: &dyn Fn(&Self)) -> Result<(), Trouble> {
        let (axis, sign) = TESTS[self.at];
        self.phase = Phase::Back;
        show(self);
        self.shift(p, axis, -sign * self.distance)?;
        Ok(())
    }

    fn answer(&mut self, p: &Plotter, show: &dyn Fn(&Self), direction: Direction) -> Result<(), Trouble> {
        self.answers.truncate(self.at);
        self.answers.push(direction);
        self.problem = None;
        self.go_back(p, show)?;
        if let Some((said, from)) = contradiction(&self.answers) {
            self.at = from;
            self.answers.truncate(from);
            self.phase = Phase::Problem;
            self.problem = Some(said);
            return Ok(());
        }
        if self.at < TESTS.len() - 1 {
            self.at += 1;
            return self.run_test(p, show);
        }
        (self.x_dir, self.y_dir) = (self.answers[0], self.answers[2]);
        self.go(Screen::Arrows);
        self.step = self.step.min(self.units.wizard_steps()[2]); // the page: at most 10 mm
        Ok(())
    }

    /// The machine move for a direction seen on the sheet, as in `geometry/orientation.py`.
    pub fn machine_move(&self, direction: Direction, distance: f64) -> (f64, f64) {
        let (pv, ux, uy) = (direction.vector(), self.x_dir.vector(), self.y_dir.vector());
        ((pv.x * ux.x + pv.y * ux.y) * distance, (pv.x * uy.x + pv.y * uy.y) * distance)
    }

    fn nudge(&mut self, p: &Plotter, direction: Direction) -> Result<(), Trouble> {
        let step = if self.screen == Screen::Arrows { ARROW_STEP } else { self.step };
        let (dx, dy) = self.machine_move(direction, step);
        p.command(Command::Jog { dx, dy, dz: 0.0 })?;
        self.here = Some(settled(p)?);
        Ok(())
    }

    /// From the parking corner to the far one, as seen on the sheet.
    fn measured_field(&self, park: Spot, far: Spot) -> (f64, f64) {
        let (dx, dy) = (far.x - park.x, far.y - park.y);
        let (ux, uy) = (self.x_dir.vector(), self.y_dir.vector());
        let inward_x = if self.corner.is_right() { -1.0 } else { 1.0 };
        let inward_y = if self.corner.is_bottom() { -1.0 } else { 1.0 };
        ((dx * ux.x + dy * uy.x) * inward_x, (dx * ux.y + dy * uy.y) * inward_y)
    }

    /// What has been measured so far, with the margin taken off.
    pub fn field_now(&self) -> FieldNow {
        if let Some((width, height)) = self.field {
            return FieldNow { width, height, ok: true };
        }
        let (Some(here), Some(far)) = (self.here, self.far) else {
            return FieldNow { width: 0.0, height: 0.0, ok: false };
        };
        let (w, h) = self.measured_field(here, far);
        let (width, height) = ((w - MARGIN).floor(), (h - MARGIN).floor());
        FieldNow { width, height, ok: width >= LEAST_FIELD && height >= LEAST_FIELD }
    }

    pub fn field_text(&self, field: FieldNow) -> Said {
        if field.ok {
            return Said::new("wField", vec![("size", Filled::Area(field.width, field.height, self.units))]);
        }
        if field.width < -MARGIN || field.height < -MARGIN {
            return Said::new("wFieldWrong", vec![("corner", Filled::Key(corner_key(self.corner)))]);
        }
        Said::new("wFieldNone", Vec::new())
    }

    fn parked(&mut self, p: &Plotter) -> Result<(), Trouble> {
        if self.field.is_none() {
            let here = settled(p)?;
            self.here = Some(here);
            if Some(here.resets) != self.far.map(|f| f.resets) {
                self.go(Screen::Far);
                return Err(Trouble::Said(Said::new("wLostPlace", Vec::new())));
            }
        }
        let field = self.field_now();
        if !field.ok {
            return Err(Trouble::Said(self.field_text(field)));
        }
        let along_x = self.x_dir.is_horizontal();
        self.result = (field.width, field.height);
        let (tx, ty) = if along_x { (field.width, field.height) } else { (field.height, field.width) };
        self.save(
            p,
            &json!({
                "axes": { "x_dir": direction_name(self.x_dir), "y_dir": direction_name(self.y_dir),
                          "corner": corner_name(self.corner), "calibrated": true },
                "travel_x": plain(tx), "travel_y": plain(ty),
            }),
        )?;
        p.command(Command::Zero)?;
        self.go(Screen::AxesDone);
        Ok(())
    }

    // -- pressing ------------------------------------------------------------ //

    /// Does what was pressed. What it changed stays also when it fails, as on the page.
    ///
    /// # Errors
    ///
    /// What the plotter refused, or what the answers do not allow.
    pub fn press(&mut self, act: Act, p: &Plotter, show: &dyn Fn(&Self)) -> Result<(), Trouble> {
        match act {
            Act::ChoosePen(m) => self.choose_pen(p, m)?,
            Act::JogZ(dz) => p.command(Command::Jog { dx: 0.0, dy: 0.0, dz })?,
            Act::IsUp => {
                p.command(Command::PenIsUp)?;
                self.go(Screen::PenWay);
                self.z = p.profile().pen.z_up;
            }
            Act::WayTry => {
                let pen = p.profile().pen.clone();
                self.probe_to(p, if pen.z_up + PEN_TRY > pen.z_limit { pen.z_up - PEN_TRY } else { pen.z_up + PEN_TRY })?;
                settled(p)?;
                self.phase = Phase::Ask;
            }
            Act::WayDown => {
                let tried = (self.z - p.profile().pen.z_up).signum0();
                self.go(Screen::PenDown);
                self.sign = tried;
            }
            Act::WayUp | Act::WayNone => {
                let up = p.profile().pen.z_up;
                let tried = (self.z - up).signum0();
                self.probe_to(p, up)?;
                if act == Act::WayUp {
                    self.go(Screen::PenDown);
                    self.sign = -tried;
                } else {
                    self.go(Screen::PenDead);
                }
            }
            Act::Again | Act::LiftNo => self.go(Screen::PenUp),
            Act::Lower(by) => self.lower(p, by)?,
            Act::Writes => {
                let up = p.profile().pen.z_up;
                let found = Found::Z { up, down: self.z };
                self.probe_to(p, up)?;
                settled(p)?;
                self.go(Screen::PenLift);
                self.pen = Some(found);
            }
            Act::LiftAgain => {
                if let Some(Found::Z { up, down }) = self.pen {
                    self.probe_to(p, down)?;
                    settled(p)?;
                    self.probe_to(p, up)?;
                    settled(p)?;
                }
            }
            Act::LiftYes => self.pen_finished(p)?,
            Act::Servo(by) => {
                let s = (self.s + by).max(0).min(p.profile().pen.s_max);
                p.command(Command::PenProbe { mechanism: PenMechanism::Spindle, value: s as f64 })?;
                self.s = s;
            }
            Act::TakeUp => self.servo_up = Some(self.s),
            Act::TakeDown => self.servo_down = Some(self.s),
            Act::SaveServo => {
                if let (Some(up), Some(down)) = (self.servo_up, self.servo_down) {
                    self.pen = Some(Found::Servo { up, down });
                    p.command(Command::PenProbe { mechanism: PenMechanism::Spindle, value: up as f64 })?;
                    self.pen_finished(p)?;
                }
            }
            Act::ToAxes => {
                self.stage = Stage::Axes;
                self.go(Screen::Middle);
            }
            Act::KeepMotors => {
                self.asking_motors = false;
                p.command(Command::KeepMotorsOn)?;
            }
            Act::RawJog { dx, dy } => {
                p.command(Command::Jog { dx, dy, dz: 0.0 })?;
                settled(p)?;
            }
            Act::Start => {
                self.centre = Some(settled(p)?);
                self.go(Screen::Tests);
                (self.at, self.phase) = (0, Phase::Moving);
                self.answers.clear();
                show(self);
                self.run_test(p, show)?;
            }
            Act::Answer(direction) => self.answer(p, show, direction)?,
            Act::Trouble => self.go(Screen::Trouble),
            Act::Repeat => {
                self.go_back(p, show)?;
                self.run_test(p, show)?;
            }
            Act::FromMiddle => self.go(Screen::Middle),
            Act::RepeatPair => self.run_test(p, show)?,
            Act::Restart => {
                self.go(Screen::Middle);
                self.agreed = false;
            }
            Act::Nudge(direction) => self.nudge(p, direction)?,
            Act::ArrowsYes => {
                self.go(Screen::Corner);
                (self.corner, self.field) = (p.profile().axes.corner, None);
            }
            Act::TypeField => self.go(Screen::Typed),
            Act::Next | Act::Measure => self.go(Screen::Far),
            Act::FarHere => {
                let far = settled(p)?;
                self.go(Screen::Park);
                (self.far, self.here, self.field) = (Some(far), Some(far), None);
            }
            Act::TypedNext => {
                let (w, h) = (self.units.parse(&self.width), self.units.parse(&self.height));
                if !(w >= LEAST_FIELD && h >= LEAST_FIELD) {
                    return Err(Trouble::Said(Said::new("wTypedBad", vec![("n", text(self.units.number(LEAST_FIELD)))])));
                }
                self.go(Screen::Park);
                self.field = Some((w, h));
            }
            Act::ToFar => self.go(if self.field.is_some() { Screen::Typed } else { Screen::Far }),
            Act::ParkHere => self.parked(p)?,
            Act::ToPen => {
                self.stage = Stage::Pen;
                self.go(Screen::PenKind);
            }
            Act::Outline { width, height } => {
                p.outline(width, height)?;
                self.go(Screen::Outline);
                self.phase = Phase::Running;
            }
            Act::Unlock => {
                p.command(Command::Unlock)?;
                self.go(if self.stage == Stage::Pen { Screen::PenKind } else { Screen::Middle });
                self.agreed = false;
            }
            Act::Finish => self.close = true,
        }
        Ok(())
    }
}

/// `Math.sign` that keeps zero.
trait Signum0 {
    fn signum0(self) -> f64;
}

impl Signum0 for f64 {
    fn signum0(self) -> f64 {
        if self == 0.0 { 0.0 } else { self.signum() }
    }
}

/// `Number(text)` of JavaScript, near enough: an empty field is 0, what is no number is NaN.
pub fn js_number_of(t: &str) -> f64 {
    let t = t.trim();
    if t.is_empty() { 0.0 } else { t.parse().unwrap_or(f64::NAN) }
}

/// A whole number as JSON writes it from JavaScript: without `.0`.
pub fn plain(v: f64) -> serde_json::Value {
    if v.is_finite() && v.fract() == 0.0 && v.abs() < 1e15 {
        json!(v as i64)
    } else if v.is_finite() {
        json!(v)
    } else {
        serde_json::Value::Null
    }
}

fn settled(p: &Plotter) -> Result<Spot, Trouble> {
    let (x, y, resets) = p.position()?;
    Ok(Spot { x, y, resets })
}

/// Whether a part is ready, as the status tells.
pub fn ready(s: &PlotterStatus, part: &str) -> bool {
    s.readiness.iter().any(|(what, ok)| *what == part && *ok)
}

/// The answers have to agree: X− runs against X+, Y across X. The text, and where to start again.
fn contradiction(answers: &[Direction]) -> Option<(Said, usize)> {
    let get = |i: usize| answers.get(i).copied();
    let a = get(0)?;
    if let Some(b) = get(1)
        && b != opposite(a)
    {
        return Some((Said::new("wDiffer", vec![("axis", text("X")), ("a", text(arrow(a))), ("b", text(arrow(b)))]), 0));
    }
    let c = get(2)?;
    if c.is_horizontal() == a.is_horizontal() {
        return Some((Said::new("wSameEdge", vec![("a", text(arrow(a))), ("b", text(arrow(c)))]), 0));
    }
    if let Some(d) = get(3)
        && d != opposite(c)
    {
        return Some((Said::new("wDiffer", vec![("axis", text("Y")), ("a", text(arrow(c))), ("b", text(arrow(d)))]), 2));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Instant;
    use vecscribe_machine::profile::ProfileStore;

    fn plotter(name: &str) -> (Plotter, std::path::PathBuf) {
        let home = std::env::temp_dir().join(format!("vecscribe-wizard-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a folder");
        (Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json")))), home)
    }

    #[test]
    fn rounding_and_numbers_are_those_of_the_page() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(tenth(0.25), 0.3);
        assert_eq!(tenth(-1.05), -1.0);
        assert_eq!(js_number(5.0), "5");
        assert_eq!(js_number(2.5), "2.5");
        assert_eq!(js_number_of(" 150 "), 150.0);
        assert_eq!(js_number_of(""), 0.0);
        assert!(js_number_of("abc").is_nan());
        assert_eq!(plain(150.0), json!(150));
        assert_eq!(plain(0.25), json!(0.25));
    }

    #[test]
    fn answers_have_to_agree() {
        use Direction::{Down, Left, Right, Up};
        assert_eq!(contradiction(&[Right]), None);
        assert_eq!(contradiction(&[Right, Left, Down, Up]), None);
        let (said, from) = contradiction(&[Right, Right]).expect("X+ and X− the same way");
        assert_eq!((said.key, from), ("wDiffer", 0));
        assert!(said.text(Lang::En).contains('→'));
        let (said, from) = contradiction(&[Right, Left, Left]).expect("Y along X");
        assert_eq!((said.key, from), ("wSameEdge", 0));
        let (said, from) = contradiction(&[Up, Down, Left, Left]).expect("Y− not against Y+");
        assert_eq!((said.key, from), ("wDiffer", 2));
    }

    #[test]
    fn a_move_on_the_sheet_becomes_a_machine_move() {
        let mut w = Wizard::open(Stage::Axes, &MachineProfile::default(), Units::Mm);
        (w.x_dir, w.y_dir) = (Direction::Down, Direction::Right);
        assert_eq!(w.machine_move(Direction::Right, 10.0), (0.0, 10.0));
        assert_eq!(w.machine_move(Direction::Up, 5.0), (-5.0, 0.0));
    }

    #[test]
    fn the_area_is_measured_from_the_corner() {
        let mut w = Wizard::open(Stage::Field, &MachineProfile::default(), Units::Mm);
        (w.x_dir, w.y_dir, w.corner) = (Direction::Right, Direction::Down, Corner::TopLeft);
        w.far = Some(Spot { x: 200.0, y: 150.5, resets: 0 });
        w.here = Some(Spot { x: 0.0, y: 0.0, resets: 0 });
        assert_eq!(w.field_now(), FieldNow { width: 198.0, height: 148.0, ok: true });
        assert_eq!(w.field_text(w.field_now()).text(Lang::En), "Measured area 198 × 148 mm");
        w.corner = Corner::BottomRight; // the far corner was the wrong one
        let f = w.field_now();
        assert!(!f.ok);
        assert_eq!(w.field_text(f).key, "wFieldWrong");
        w.here = Some(Spot { x: 190.0, y: 140.0, resets: 0 });
        w.corner = Corner::TopLeft;
        assert_eq!(w.field_text(w.field_now()).key, "wFieldNone");
    }

    #[test]
    fn in_inches_the_wizard_offers_round_inches_and_tells_them() {
        let w = Wizard::open(Stage::Axes, &MachineProfile::default(), Units::Inches);
        assert_eq!((w.distance, w.step), (Units::Inches.distances().1, Units::Inches.wizard_steps()[2]));
        let f = FieldNow { width: 25.0, height: 38.0, ok: true };
        assert_eq!(w.field_text(f).text(Lang::Ru), "Измерено поле 0.984 × 1.496″");
        let limit = Said::new("wPenLimit", vec![("n", Filled::Length(10.0, Units::Inches))]);
        assert!(limit.text(Lang::En).starts_with("Not beyond 0.394″."));
        let mm = Wizard::open(Stage::Axes, &MachineProfile::default(), Units::Mm);
        assert_eq!(mm.field_text(f).text(Lang::Ru), "Измерено поле 25 × 38 мм", "as the page says it");
    }

    /// The axes, the area and the zero on the simulated plotter, from the first screen to the outline.
    #[test]
    fn the_axes_are_set_up_on_the_simulated_plotter() {
        let (p, home) = plotter("axes");
        p.connect("mock", 115_200, true).expect("connected");
        let quiet = |_: &Wizard| {};
        let mut w = Wizard::open(Stage::Axes, &p.profile(), Units::Mm);
        assert_eq!(w.screen, Screen::Middle);
        w.edit(Edit::Distance(10.0));
        w.press(Act::Start, &p, &quiet).expect("started");
        assert_eq!((w.screen, w.phase, w.at), (Screen::Tests, Phase::Ask, 0));
        // a wrong answer is caught at once
        w.press(Act::Answer(Direction::Right), &p, &quiet).expect("X+");
        w.press(Act::Answer(Direction::Right), &p, &quiet).expect("X−");
        assert_eq!((w.phase, w.at, w.answers.len()), (Phase::Problem, 0, 0));
        w.press(Act::RepeatPair, &p, &quiet).expect("again");
        for d in [Direction::Right, Direction::Left, Direction::Down, Direction::Up] {
            w.press(Act::Answer(d), &p, &quiet).expect("answered");
        }
        assert_eq!(w.screen, Screen::Arrows);
        let before = settled(&p).expect("still");
        w.press(Act::Nudge(Direction::Right), &p, &quiet).expect("nudged");
        let after = w.here.expect("measured");
        assert_eq!((after.x - before.x, after.y - before.y), (ARROW_STEP, 0.0), "one press, 3 cm");
        w.press(Act::ArrowsYes, &p, &quiet).expect("corner");
        w.press(Act::Next, &p, &quiet).expect("far");
        for _ in 0..3 {
            w.press(Act::Nudge(Direction::Right), &p, &quiet).expect("nudged");
            w.press(Act::Nudge(Direction::Down), &p, &quiet).expect("nudged");
        }
        w.press(Act::FarHere, &p, &quiet).expect("far corner");
        assert_eq!(w.screen, Screen::Park);
        assert!(!w.field_now().ok, "nothing measured yet");
        w.edit(Edit::Step(50.0));
        for _ in 0..4 {
            w.press(Act::Nudge(Direction::Left), &p, &quiet).expect("nudged");
            w.press(Act::Nudge(Direction::Up), &p, &quiet).expect("nudged");
        }
        // back past the far corner: 4 × 50 = 200 mm each way, less the margin
        assert_eq!(w.field_now(), FieldNow { width: 198.0, height: 198.0, ok: true });
        w.press(Act::ParkHere, &p, &quiet).expect("parked");
        assert!(w.saved);
        assert_eq!(w.screen, Screen::AxesDone);
        let profile = p.profile();
        assert!(profile.axes.calibrated);
        assert_eq!((profile.travel_x, profile.travel_y), (198.0, 198.0));
        assert!(ready(&p.status(), "origin"));
        w.press(Act::Outline { width: 165.0, height: 205.0 }, &p, &quiet).expect("outline");
        assert_eq!((w.screen, w.phase), (Screen::Outline, Phase::Running));
        let deadline = Instant::now() + Duration::from_secs(20);
        while p.drawing() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!w.status(&p.status()));
        assert_eq!(w.phase, Phase::Ask);
        p.disconnect().expect("disconnected");
        assert!(w.status(&p.status()), "gone with the plotter");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// The pen heights on the simulated plotter, and a stop in the middle.
    #[test]
    fn the_pen_is_set_up_and_a_stop_ends_it() {
        let (p, home) = plotter("pen");
        p.connect("mock", 115_200, true).expect("connected");
        let quiet = |_: &Wizard| {};
        let mut w = Wizard::open(Stage::Pen, &p.profile(), Units::Mm);
        w.press(Act::ChoosePen(PenMechanism::Z), &p, &quiet).expect("by Z");
        w.press(Act::IsUp, &p, &quiet).expect("up");
        w.press(Act::WayTry, &p, &quiet).expect("tried");
        assert_eq!(w.phase, Phase::Ask);
        assert!(w.probing);
        w.press(Act::WayDown, &p, &quiet).expect("it went down");
        assert_eq!((w.screen, w.sign), (Screen::PenDown, 1.0));
        w.press(Act::Lower(0.5), &p, &quiet).expect("lower");
        w.press(Act::Lower(-0.1), &p, &quiet).expect("higher");
        assert_eq!(w.depth_now(&p.profile()), 1.4);
        assert!(matches!(w.press(Act::Lower(20.0), &p, &quiet), Err(Trouble::Said(s)) if s.key == "wPenLimit"));
        w.press(Act::Writes, &p, &quiet).expect("writes");
        assert_eq!(w.screen, Screen::PenLift);
        assert!(!w.probing, "raised again");
        w.press(Act::LiftYes, &p, &quiet).expect("saved");
        assert_eq!(w.screen, Screen::PenDone, "the simulated plotter needs no axes");
        let pen = p.profile().pen.clone();
        assert!(pen.calibrated);
        assert_eq!(pen.z_down, pen.z_up + 1.4);
        // a stop ends whatever was going on, and what was begun before it is over
        let before = w.opened;
        p.emergency_stop().expect("stopped");
        assert!(!w.status(&p.status()));
        assert_eq!(w.screen, Screen::Stopped);
        assert_ne!(w.opened, before);
        w.press(Act::Unlock, &p, &quiet).expect("unlocked");
        assert_eq!(w.screen, Screen::PenKind);
        p.disconnect().expect("disconnected");
        let _ = std::fs::remove_dir_all(&home);
    }
}
