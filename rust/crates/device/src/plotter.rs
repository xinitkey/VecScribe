//! The plotter's half of `studio.py`: one connection, its guard and its job, for the window.
//!
//! Every movement waits for the device lock and is refused while a job moves; the emergency stop waits for nobody.
//! A sheet that ends early is kept (`unfinished.rs`) and can be gone on with; a buffering bridge is told before a job
//! what lifts the pen should the window vanish (`Guard`, `;vecscribe:safe=`).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::json;
use vecscribe_machine::gcode::{ProgramReport, check_program, pen_stops, pen_up_lines, trace_program, until_stop};
use vecscribe_machine::geometry::{Order, Point, Stroke, travel_envelope};
use vecscribe_machine::pens::{SheetPens, UNKNOWN_PEN, USUAL_PEN};
use vecscribe_machine::plotting::{Program, make_program, make_program_with_pens, program_to_sheet, rest_of_sheet_with_pens};
use vecscribe_machine::profile::{Direction, MachineProfile, PenMechanism, ProfileStore};

use crate::awake::KeepAwake;
use crate::grbl::{Grbl, Info, Status};
use crate::guard::{Guard, GuardError};
use crate::guardian::{Guardian, Lift, Orders};
use crate::job::{Job, JobPart, JobSpec, JobStatus, Later, PenChange};
use crate::ports::{PortInfo, listed};
use crate::transport::is_simulator;
use crate::unfinished::{Left, SheetPlan, Unfinished};

/// Why the plotter did not do it; `code` is for the window's translations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlotterError {
    /// In English.
    pub message: String,
    /// `no_device`, `busy`, a code of the guard or of the port.
    pub code: Option<String>,
}

impl std::fmt::Display for PlotterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for PlotterError {}

impl From<GuardError> for PlotterError {
    fn from(e: GuardError) -> Self {
        let code = match &e {
            GuardError::NotReady { code, .. } => Some((*code).to_owned()),
            GuardError::Controller(c) => c.code.map(str::to_owned),
            GuardError::Unsafe(_) => Some("unsafe".to_owned()),
            GuardError::Store(_) => None,
        };
        Self { message: e.to_string(), code }
    }
}

/// The motors are not held longer than this with nobody at the plotter, whatever was chosen. A paused sheet gets all of
/// it: without the motors it loses its place.
pub const LONGEST_REST: Duration = Duration::from_secs(90 * 60);

/// The plotter falls asleep after so long, unless told otherwise.
pub const USUAL_REST: Duration = Duration::from_secs(15 * 60);

/// After a refusal it is told to sleep again so much later.
const TRY_AGAIN: Duration = Duration::from_secs(60);

/// When the motors are let go by themselves.
struct Rest {
    after: Duration,
    /// Used last, by hand or by a job.
    used: Instant,
    /// It refused: not before then.
    not_before: Option<Instant>,
}

fn busy() -> PlotterError {
    PlotterError { message: "the plotter is drawing".to_owned(), code: Some("busy".to_owned()) }
}

fn no_device() -> PlotterError {
    PlotterError { message: "the plotter is not connected".to_owned(), code: Some("no_device".to_owned()) }
}

fn nothing_left() -> PlotterError {
    PlotterError { message: "there is no unfinished sheet".to_owned(), code: Some("nothing_left".to_owned()) }
}

fn not_safe(e: impl std::fmt::Display) -> PlotterError {
    PlotterError { message: e.to_string(), code: Some("unsafe".to_owned()) }
}

/// What can be done by hand.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    /// A jog in machine coordinates.
    Jog {
        /// Mm.
        dx: f64,
        /// Mm.
        dy: f64,
        /// Mm.
        dz: f64,
    },
    /// A jog as seen on the sheet.
    JogPage {
        /// Which way.
        direction: Direction,
        /// Mm.
        distance: f64,
    },
    /// Calibration: one slow move along one axis.
    AxisTest {
        /// Mm.
        dx: f64,
        /// Mm.
        dy: f64,
    },
    /// The pen off the paper.
    PenUp,
    /// The pen on the paper.
    PenDown,
    /// Calibration: the pen to a raw value.
    PenProbe {
        /// Z or the spindle output.
        mechanism: PenMechanism,
        /// Mm or S.
        value: f64,
    },
    /// `M5`.
    PenOff,
    /// The carriage is at the sheet corner: zero here.
    Zero,
    /// Calibration: the pen's height now is Z0.
    ZeroZ,
    /// Calibration: the pen is up now.
    PenIsUp,
    /// To the zero.
    GoHome,
    /// After a stop or an alarm.
    Unlock,
    /// Hold the motors between moves.
    KeepMotorsOn,
    /// Release the motors after every move.
    FreeMotors,
    /// G54 as it was before VecScribe.
    RestoreG54,
}

/// What the window shows of the plotter.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlotterStatus {
    /// To a plotter that answers.
    pub connected: bool,
    /// Its port.
    pub port: String,
    /// Its last report.
    pub machine: Status,
    /// What it said last.
    pub message: String,
    /// Pen, axes, zero.
    pub readiness: [(&'static str, bool); 3],
    /// After an emergency stop, until unlocked.
    pub stopped: bool,
    /// The simulated plotter.
    pub simulated: bool,
    /// "released", "held", "always" or "asleep".
    pub motors: &'static str,
    /// Of its firmware.
    pub version: String,
    /// The motors may still be held after a disconnect that failed.
    pub motors_left_on: bool,
    /// The last job.
    pub job: JobStatus,
    /// A sheet that ended early, while nothing is drawn.
    pub unfinished: Option<Left>,
}

struct Device {
    controller: Option<Grbl>,
    guard: Option<Guard>,
    port: String,
    baudrate: u32,
    motors_left: bool,
    closing: bool,
}

/// Who leaves the plotter in order should this program vanish.
#[derive(Default)]
struct Post {
    /// The program that can; without one nobody stands there.
    program: Option<PathBuf>,
    port: String,
    baudrate: u32,
    /// What would have to be done now.
    orders: Orders,
    /// Who stands there, for which port, and what it was told.
    there: Option<(Guardian, String, Orders)>,
}

impl Post {
    /// Somebody stands there, told of the orders as they are, exactly while there are any.
    fn settle(&mut self) {
        if let Some((mut guardian, port, told)) = self.there.take() {
            if self.orders.nothing() || port != self.port {
                guardian.dismiss();
            } else if told == self.orders || guardian.tell(&self.orders) {
                self.there = Some((guardian, port, self.orders.clone()));
            } else {
                guardian.dismiss(); // it is gone itself: another one below
            }
        }
        if self.there.is_none()
            && !self.orders.nothing()
            && let Some(program) = &self.program
            && let Some(mut guardian) = Guardian::begin(program, &self.port, self.baudrate)
        {
            if guardian.tell(&self.orders) {
                self.there = Some((guardian, self.port.clone(), self.orders.clone()));
            } else {
                guardian.dismiss();
            }
        }
    }

    fn lift(&mut self, lift: Option<Lift>) {
        self.orders.lift = lift;
        self.settle();
    }
}

/// Copies of what the device has, for the window: it never waits for a command that waits for the machine.
#[derive(Default)]
struct Seen {
    controller: Option<Grbl>,
    guard: Option<Guard>,
    port: String,
    motors_left: bool,
}

/// The plotter of the window.
pub struct Plotter {
    profiles: Arc<ProfileStore>,
    /// Held by every command for as long as it lasts.
    device: Mutex<Device>,
    seen: Mutex<Seen>,
    job: Mutex<Option<Arc<Job>>>,
    /// The sheet of the job, whole, also when it was gone on with from the middle.
    plan: Mutex<Option<SheetPlan>>,
    unfinished: Arc<Unfinished>,
    jobs: AtomicU64,
    rest: Mutex<Rest>,
    /// Shared with the job, which knows when the pen may be down.
    post: Arc<Mutex<Post>>,
    /// Which pen is in the holder, as far as this program knows; shared with the job, which asks for another.
    in_holder: Arc<AtomicU8>,
}

/// The controller and its guard of a plotter that answers.
fn ready(device: &Device) -> Result<(Grbl, &Guard), PlotterError> {
    let connected = device.controller.as_ref().is_some_and(Grbl::connected);
    match (device.controller.clone().filter(|_| connected), device.guard.as_ref()) {
        (Some(c), Some(g)) => Ok((c, g)),
        _ => Err(no_device()),
    }
}

/// A job's part from a checked program: where it may pause, where its strokes end, how long it takes. It ends where the
/// program stops for another pen. The stop itself is never sent: a controller that holds takes no jog and no new height
/// for the pen, so the job waits instead, with the controller idle.
fn job_part(gcode: &str, report: &ProgramReport, pens: &SheetPens, profile: &MachineProfile) -> JobPart {
    let envelope = travel_envelope(&profile.axes, profile.travel_x, profile.travel_y);
    let ends = |gcode| trace_program(gcode, profile, envelope).iter().map(|s| s.last).collect::<Vec<usize>>();
    let seconds = |report: &ProgramReport| report.seconds.round_ties_even() as u64;
    let (stops, mine) = (pen_stops(gcode), until_stop(gcode));
    let (mine_report, ink_ends) = (check_program(mine, profile, envelope), ends(mine));
    JobPart {
        gcode: mine.to_owned(),
        pen_up: pen_up_lines(mine, profile, envelope),
        seconds: seconds(&mine_report),
        change: stops.first().map(|stop| PenChange {
            pen: stop.pen,
            name: pens.name(stop.pen).to_owned(),
            more: stops.len() - 1,
        }),
        later: Later {
            lines: report.lines - mine_report.lines,
            strokes: ends(gcode).len() - ink_ends.len(),
            seconds: seconds(report).saturating_sub(seconds(&mine_report)),
        },
        ink_ends,
    }
}

/// The program of a sheet from a stroke on.
fn rest_of_plan(plan: &SheetPlan, first: usize, in_holder: u8, profile: &MachineProfile) -> Result<Program, PlotterError> {
    let pens = plan.pens.rest(first);
    rest_of_sheet_with_pens(&plan.strokes[first..], &pens, Some(in_holder), plan.width, plan.height, profile).map_err(not_safe)
}

/// A hand that changes the pen pushes a carriage whose motors are off, and the next pen would write beside the first.
fn may_change_pens(g: &Guard, report: &ProgramReport) -> Result<(), PlotterError> {
    if report.stops > 0 && g.motors() == "released" {
        let message = "hold the motors first: changing the pen would move the carriage".to_owned();
        return Err(PlotterError { message, code: Some("motors".to_owned()) });
    }
    Ok(())
}

impl Plotter {
    /// Over the profile in `profile.json`.
    pub fn new(profiles: Arc<ProfileStore>) -> Self {
        let folder = profiles.path().parent().map(std::path::Path::to_path_buf).unwrap_or_default();
        Self {
            unfinished: Arc::new(Unfinished::new(&folder)),
            profiles,
            device: Mutex::new(Device {
                controller: None,
                guard: None,
                port: String::new(),
                baudrate: 0,
                motors_left: false,
                closing: false,
            }),
            post: Arc::default(),
            seen: Mutex::default(),
            job: Mutex::new(None),
            plan: Mutex::new(None),
            jobs: AtomicU64::new(0),
            rest: Mutex::new(Rest { after: USUAL_REST, used: Instant::now(), not_before: None }),
            in_holder: Arc::new(AtomicU8::new(USUAL_PEN)),
        }
    }

    /// While the motors are held or something is drawn, `program` waits beside this one to lift the pen and let the
    /// motors go should it vanish (see [`crate::guardian`]).
    pub fn leave_guard_to(&self, program: PathBuf) {
        self.post.lock().program = Some(program);
    }

    /// The guardian knows whether the motors are held.
    fn keep_post(&self, device: &Device) {
        let mut post = self.post.lock();
        let held = device.guard.as_ref().filter(|g| g.holding() && !is_simulator(&device.port));
        if let Some(g) = held {
            post.port.clone_from(&device.port);
            post.baudrate = device.baudrate;
            post.orders.idle_delay = Some(g.idle_delay());
        } else if !device.motors_left {
            // those that could not be let go are still tried at the end of the program
            post.orders.idle_delay = None;
        }
        post.settle();
    }

    /// The motors are let go when the plotter is not used for so long: from a minute to [`LONGEST_REST`].
    pub fn sleep_after(&self, limit: Duration) {
        self.rest.lock().after = limit.clamp(Duration::from_secs(60), LONGEST_REST);
    }

    /// Somebody is here: the time till the sleep begins anew.
    pub fn touch(&self) {
        self.used_at(Instant::now());
    }

    fn used_at(&self, now: Instant) {
        let mut rest = self.rest.lock();
        (rest.used, rest.not_before) = (now, None);
    }

    /// Puts the plotter to sleep when its time has come, from a thread of its own that ends with this plotter. Until
    /// then the computer does not fall asleep by itself: the board would go on holding the motors, with nobody left to
    /// tell it.
    pub fn watch_idle(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        let _ = std::thread::Builder::new().name("plotter-idle".to_owned()).spawn(move || {
            let mut awake: Option<KeepAwake> = None;
            while let Some(plotter) = me.upgrade() {
                plotter.sleep_if_idle(Instant::now());
                match (plotter.motors_wait(), awake.is_some()) {
                    (true, false) => awake = Some(KeepAwake::begin()),
                    (false, true) => awake = None,
                    _ => {}
                }
                drop(plotter);
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }

    /// Whether a real plotter holds its motors with no job that keeps the computer awake itself.
    fn motors_wait(&self) -> bool {
        if self.drawing() {
            return false;
        }
        let seen = self.seen.lock();
        !is_simulator(&seen.port)
            && seen.controller.as_ref().is_some_and(Grbl::connected)
            && seen.guard.as_ref().is_some_and(|g| matches!(g.motors(), "held" | "always"))
    }

    /// Whether the plotter was put to sleep now. A paused sheet is ended first, without a move, and can be gone on with
    /// later.
    fn sleep_if_idle(&self, now: Instant) -> bool {
        let job = self.job.lock().clone().filter(|j| j.running());
        if job.as_ref().is_some_and(|j| !j.waiting()) {
            self.used_at(now);
            return false;
        }
        let due = || {
            let rest = self.rest.lock();
            let limit = if job.is_some() { LONGEST_REST } else { rest.after };
            now.saturating_duration_since(rest.used) >= limit && rest.not_before.is_none_or(|t| now >= t)
        };
        if !due() {
            return false;
        }
        // what holds the lock uses the plotter
        let Some(mut device) = self.device.try_lock() else { return false };
        let connected = device.controller.as_ref().is_some_and(Grbl::connected);
        let Some(g) = device.guard.as_mut().filter(|_| connected) else { return false };
        // it may have been used, or a sheet begun or gone on with, while this waited
        let changed =
            self.job.lock().as_ref().is_some_and(|j| j.running()) != job.is_some() || job.as_ref().is_some_and(|j| !j.waiting());
        if matches!(g.motors(), "released" | "asleep") || changed || !due() {
            return false;
        }
        if let Some(job) = job {
            job.stop();
            job.join(Duration::from_secs(5));
        }
        let asleep = g.sleep().is_ok();
        self.keep_post(&device);
        if !asleep {
            self.rest.lock().not_before = Some(now + TRY_AGAIN);
        }
        asleep
    }

    /// The profile as it is now.
    pub fn profile(&self) -> MachineProfile {
        self.profiles.get().unwrap_or_default()
    }

    /// Changes the profile; also while a sheet is paused, whose rest is then drawn with the new values. A new corner
    /// or new directions forget the zero.
    ///
    /// # Errors
    ///
    /// While a job moves, and when the change is refused.
    pub fn update_profile(&self, patch: &serde_json::Value) -> Result<MachineProfile, PlotterError> {
        let mut device = self.device.lock();
        if self.moving() {
            return Err(busy());
        }
        let before = self.profile();
        let after = self.profiles.update(patch).map_err(|e| PlotterError { message: e.to_string(), code: None })?;
        if after.axes != before.axes
            && let Some(g) = device.guard.as_mut()
        {
            g.forget_origin(); // the corner may be another one now
        }
        Ok(after)
    }

    /// The file of the profile was written by somebody else: it is read anew. A plotter that is connected goes on with the
    /// values it has.
    ///
    /// # Errors
    ///
    /// While a plotter is connected.
    pub fn read_profile_again(&self) -> Result<(), PlotterError> {
        let device = self.device.lock();
        if device.controller.as_ref().is_some_and(Grbl::connected) {
            return Err(busy());
        }
        self.profiles.read_again();
        Ok(())
    }

    /// What was calibrated becomes unknown again: `pen`, `speed` or `axes`.
    ///
    /// # Errors
    ///
    /// As [`Plotter::update_profile`], and for another part.
    pub fn reset_profile(&self, part: &str) -> Result<MachineProfile, PlotterError> {
        let fresh = MachineProfile::default().to_json();
        let patch = match part {
            "pen" => json!({ "pen": fresh["pen"] }),
            "speed" => json!({ "motion": fresh["motion"] }),
            "axes" => json!({ "axes": fresh["axes"], "travel_x": fresh["travel_x"], "travel_y": fresh["travel_y"] }),
            _ => return Err(PlotterError { message: format!("unknown part: {part}"), code: None }),
        };
        self.update_profile(&patch)
    }

    /// Where the carriage stands once it does (machine X, Y), and the restarts so far: two answers with the same
    /// count can be compared.
    ///
    /// # Errors
    ///
    /// While a job moves, without a plotter, or when it does not come to rest.
    pub fn position(&self) -> Result<(f64, f64, u32), PlotterError> {
        let device = self.device.lock();
        if self.moving() {
            return Err(busy());
        }
        let connected = device.controller.as_ref().is_some_and(Grbl::connected);
        let g = device.guard.as_ref().filter(|_| connected).ok_or_else(no_device)?;
        Ok(g.position()?)
    }

    /// A job has begun and not ended; it may be paused.
    pub fn drawing(&self) -> bool {
        self.job.lock().as_ref().is_some_and(|j| j.running())
    }

    /// The plotter belongs to the job; during a pause it does not.
    pub fn moving(&self) -> bool {
        self.job.lock().as_ref().is_some_and(|j| j.running() && !j.paused())
    }

    /// The saved port, what is plugged in (USB first), and the simulated plotter.
    pub fn ports(&self) -> Vec<PortInfo> {
        let saved = self.profile().link.port.clone();
        let mut found: Vec<PortInfo> = listed()
            .into_iter()
            // macOS has every port twice: as /dev/cu.* and /dev/tty.*; pyserial lists the first
            .filter(|p| !(cfg!(target_os = "macos") && p.port.starts_with("/dev/tty.")))
            .filter(|p| !p.port.ends_with("Bluetooth-Incoming-Port") && !p.port.contains("debug-console"))
            .collect();
        found.sort_by_key(|p| (p.port != saved, !p.usb, p.port.clone()));
        if !saved.is_empty() && !is_simulator(&saved) && !found.iter().any(|p| p.port == saved) {
            found.insert(0, PortInfo { port: saved, ..PortInfo::default() });
        }
        found.push(PortInfo { port: "demo".to_owned(), ..PortInfo::default() });
        found
    }

    /// Connects; `hold` switches the motors on if that was chosen.
    ///
    /// # Errors
    ///
    /// While drawing, and when the port cannot be opened or the plotter does not answer.
    pub fn connect(&self, port: &str, baudrate: u32, hold: bool) -> Result<(), PlotterError> {
        let mut device = self.device.lock();
        if self.drawing() {
            return Err(busy());
        }
        if device.closing {
            return Err(PlotterError { message: "the program is closing".into(), code: Some("restarting".into()) });
        }
        Self::drop_device(&mut device);
        self.publish(&device);
        let profile = self.profile();
        let controller = Grbl::new(usize::try_from(profile.link.rx_budget).unwrap_or(100));
        controller.connect(port, baudrate).map_err(|e| PlotterError { message: e.message, code: e.code.map(str::to_owned) })?;
        let mut guard = Guard::new(controller.clone(), Arc::clone(&self.profiles), is_simulator(port));
        device.port = port.to_owned();
        device.baudrate = baudrate;
        device.motors_left = false;
        if hold {
            guard.hold_motors()?;
        }
        if !is_simulator(port) {
            let _ = self.profiles.update(&json!({ "link": { "port": port, "baudrate": baudrate } }));
        }
        device.controller = Some(controller);
        device.guard = Some(guard);
        self.touch();
        self.publish(&device);
        Ok(())
    }

    /// Disconnects; the motors are let go first.
    ///
    /// # Errors
    ///
    /// While drawing.
    pub fn disconnect(&self) -> Result<(), PlotterError> {
        let mut device = self.device.lock();
        if self.drawing() {
            return Err(busy());
        }
        Self::drop_device(&mut device);
        self.publish(&device);
        Ok(())
    }

    /// What the window sees changes with the device.
    fn publish(&self, device: &Device) {
        self.keep_post(device);
        *self.seen.lock() = Seen {
            controller: device.controller.clone(),
            guard: device.guard.clone(),
            port: device.port.clone(),
            motors_left: device.motors_left,
        };
    }

    fn drop_device(device: &mut Device) {
        if let (Some(c), Some(g)) = (&device.controller, &mut device.guard) {
            device.motors_left = if c.connected() { !g.let_go() } else { g.holding() };
        }
        if let Some(c) = device.controller.take() {
            c.close();
        }
        device.guard = None;
    }

    /// Something done by hand; refused while a job moves.
    ///
    /// # Errors
    ///
    /// While moving, without a plotter, and what the guard refuses.
    pub fn command(&self, command: Command) -> Result<(), PlotterError> {
        let mut device = self.device.lock();
        if self.moving() {
            return Err(busy());
        }
        let connected = device.controller.as_ref().is_some_and(Grbl::connected);
        let g = device.guard.as_mut().filter(|_| connected).ok_or_else(no_device)?;
        self.touch();
        if command != Command::Unlock {
            g.wake()?;
        }
        let done = match command {
            Command::Jog { dx, dy, dz } => g.jog(dx, dy, dz),
            Command::JogPage { direction, distance } => g.jog_page(direction, distance),
            Command::AxisTest { dx, dy } => g.axis_test(dx, dy),
            Command::PenUp => g.pen(false),
            Command::PenDown => g.pen(true),
            Command::PenProbe { mechanism, value } => g.pen_probe(mechanism, value),
            Command::PenOff => g.pen_off(),
            Command::Zero => g.zero(),
            Command::ZeroZ => g.zero_z(),
            Command::PenIsUp => g.pen_is_up(),
            Command::GoHome => g.go_to_origin(),
            Command::Unlock => g.unlock(),
            Command::KeepMotorsOn => g.keep_motors_on(),
            Command::FreeMotors => g.free_motors(),
            Command::RestoreG54 => g.restore_g54(),
        };
        self.touch();
        self.keep_post(&device);
        Ok(done?)
    }

    /// Works in any state, also in the middle of a job, and waits for nobody.
    ///
    /// # Errors
    ///
    /// Without a plotter.
    pub fn emergency_stop(&self) -> Result<(), PlotterError> {
        if let Some(job) = self.job.lock().clone().filter(|j| j.running()) {
            job.stop();
            return Ok(());
        }
        // A command may hold the device lock until a jog ends. Use the same
        // controller as the status display, releasing its lock before writing.
        let controller = self.seen.lock().controller.clone().filter(Grbl::connected).ok_or_else(no_device)?;
        controller.emergency_stop();
        Ok(())
    }

    /// Draws a sheet: strokes from its top left corner, in mm. With the sheet known, pen, speeds and axes can be
    /// changed while it is paused.
    ///
    /// # Errors
    ///
    /// While drawing, without a plotter, when the sheet does not fit, and what the guard refuses.
    pub fn draw_sheet(&self, strokes: &[Stroke], width: f64, height: f64, label: &str) -> Result<(), PlotterError> {
        self.draw_sheet_with_pens(strokes, &SheetPens::default(), width, height, label)
    }

    /// [`Plotter::draw_sheet`] with several pens. It begins with the pen in the holder if the sheet needs it. For every
    /// other one it pauses with [`JobStatus::change`]: the carriage at the zero, the pen raised, the controller idle.
    /// [`Plotter::resume`] then says that the pen is in; cancel and stop work as in any pause.
    ///
    /// # Errors
    ///
    /// As [`Plotter::draw_sheet`]; `motors` when a pen is to be changed and the motors are not held between moves.
    pub fn draw_sheet_with_pens(
        &self,
        strokes: &[Stroke],
        pens: &SheetPens,
        width: f64,
        height: f64,
        label: &str,
    ) -> Result<(), PlotterError> {
        let profile = self.profile();
        let in_holder = Some(self.in_holder.load(Ordering::SeqCst));
        let program = make_program_with_pens(strokes, pens, in_holder, width, height, &profile, Order::Best).map_err(not_safe)?;
        let ink = program_to_sheet(program.gcode(), width, height, &profile)
            .map_err(|e| PlotterError { message: e.to_string(), code: None })?;
        let of = ink.iter().map(|stroke| program.pen_at(stroke.first)).collect();
        let plan = SheetPlan {
            strokes: ink.into_iter().map(|s| s.points).collect(),
            width,
            height,
            label: label.to_owned(),
            pens: SheetPens::new(of, pens.names().to_vec()),
        };
        self.draw(program.gcode(), label, Some(plan))
    }

    /// Follows the sheet's reachable outline with the pen up.
    ///
    /// # Errors
    ///
    /// As [`Plotter::draw_sheet`].
    pub fn outline(&self, width: f64, height: f64) -> Result<(), PlotterError> {
        let program = {
            let device = self.device.lock();
            device.guard.as_ref().ok_or_else(no_device)?.frame_program(width, height)?
        };
        self.draw(&program, "outline", None)
    }

    /// Draws a snake of 2 cm beside the zero, which brings the ink into the tip. `reach` is what the plotter gets to
    /// of the sheet: left, top, right, bottom in mm.
    ///
    /// # Errors
    ///
    /// As [`Plotter::draw_sheet`].
    pub fn scribble(&self, reach: [f64; 4], width: f64, height: f64) -> Result<(), PlotterError> {
        let [x0, y0, x1, y1] = reach;
        let turns = (18.0_f64.min(x1 - x0 - 2.0) / 1.2).floor().max(0.0) as usize;
        let turn = |k: usize| Point::new(x0 + 1.0 + k as f64 * 1.2, y1.min(y0 + 1.0 + if k % 2 == 1 { 4.0 } else { 0.0 }));
        let snake: Stroke = (0..=turns).map(turn).collect();
        let program = make_program(&[snake], width, height, &self.profile(), Order::Best).map_err(not_safe)?;
        self.draw(program.gcode(), "scribble", None)
    }

    fn draw(&self, gcode: &str, label: &str, plan: Option<SheetPlan>) -> Result<(), PlotterError> {
        let device = self.device.lock();
        self.start(&device, gcode, label, plan, 0)
    }

    /// A job of a checked program; a sheet with its size is kept until it is done, on disk unless simulated.
    fn start(
        &self,
        device: &Device,
        gcode: &str,
        label: &str,
        plan: Option<SheetPlan>,
        drawn: usize,
    ) -> Result<(), PlotterError> {
        let (c, g) = ready(device)?;
        if self.drawing() {
            return Err(busy());
        }
        let report = g.authorize(gcode)?;
        may_change_pens(g, &report)?;
        let profile = self.profile();
        let part = job_part(gcode, &report, plan.as_ref().map_or(&SheetPens::default(), |plan| &plan.pens), &profile);
        // A pause can change the pen settings, and a reset invalidates the zero.
        let give_up = g.clone();
        let simulated = is_simulator(&device.port);
        // a buffering bridge is told how to lift the pen if this program vanishes, and forgets it after
        let (arm, disarm) = (g.clone(), g.clone());
        let hold = plan.is_none();
        let mut progress: Option<Box<dyn Fn(usize) + Send + Sync>> = None;
        let mut changing: Option<Box<dyn Fn() + Send + Sync>> = None;
        let kept = plan.as_ref().map(|plan| {
            self.unfinished.begin(plan.clone(), drawn, !simulated);
            let (now, at_change, in_holder) =
                (Arc::clone(&self.unfinished), Arc::clone(&self.unfinished), Arc::clone(&self.in_holder));
            progress = Some(Box::new(move |n| now.progress(n)));
            changing = Some(Box::new(move || {
                // whether the pen was changed is not known before somebody says so
                in_holder.store(UNKNOWN_PEN, Ordering::SeqCst);
                at_change.note();
            }));
            Arc::clone(&self.unfinished)
        });
        // ... and so is the guardian, for a port of our own
        let (on_post, off_post, at_end) = (Arc::clone(&self.post), Arc::clone(&self.post), Arc::clone(&self.post));
        if !simulated {
            let mut post = self.post.lock();
            post.port.clone_from(&device.port);
            post.baudrate = device.baudrate;
        }
        *self.plan.lock() = plan;
        let id = self.jobs.fetch_add(1, Ordering::SeqCst) + 1;
        let spec = JobSpec {
            part,
            finish: Box::new(move || give_up.give_up_lines()),
            label: label.to_owned(),
            id,
            hold,
            before: Some(Box::new(move || {
                if !simulated {
                    on_post.lock().lift(Lift::new(arm.lift_lines(), arm.controller()));
                }
                arm.arm_bridge(true).map_err(|e| e.to_string())
            })),
            after: Some(Box::new(move || {
                off_post.lock().lift(None);
                disarm.arm_bridge(false).map_err(|e| e.to_string())
            })),
            drawn,
            progress,
            changing,
            ended: Some(Box::new(move |state| {
                at_end.lock().lift(None);
                if let Some(sheet) = &kept {
                    sheet.end(state == "done");
                }
            })),
            awake: !simulated,
        };
        *self.job.lock() = Some(Arc::new(Job::start(c, spec)));
        Ok(())
    }

    /// The strokes of the job in drawing order, on the sheet, and their pens, with its number; none for a job without a
    /// sheet.
    pub fn job_ink(&self) -> (u64, Vec<Stroke>, SheetPens) {
        let (strokes, pens) = if self.job.lock().is_some() {
            self.plan.lock().as_ref().map(|p| (p.strokes.clone(), p.pens.clone())).unwrap_or_default()
        } else {
            Default::default()
        };
        (self.jobs.load(Ordering::SeqCst), strokes, pens)
    }

    /// A sheet that ended early, unless one is being drawn.
    pub fn unfinished_sheet(&self) -> Option<Left> {
        if self.drawing() { None } else { self.unfinished.left() }
    }

    /// That sheet whole, and how many of its strokes are on the paper.
    ///
    /// # Errors
    ///
    /// `nothing_left` while drawing or when there is none.
    pub fn unfinished_ink(&self) -> Result<(SheetPlan, usize), PlotterError> {
        if self.drawing() {
            return Err(nothing_left());
        }
        self.unfinished.plan().ok_or_else(nothing_left)
    }

    /// Draws the strokes of that sheet from `first` on, the way the profile says now. A sheet written with several pens
    /// asks for the right one first: since it was left, anybody may have changed it.
    ///
    /// # Errors
    ///
    /// Without a plotter, while drawing, `nothing_left` without such a stroke, and what the guard refuses.
    pub fn continue_sheet(&self, first: usize) -> Result<(), PlotterError> {
        let device = self.device.lock();
        ready(&device)?;
        if self.drawing() {
            return Err(busy());
        }
        let Some((plan, _)) = self.unfinished.plan().filter(|(p, _)| first < p.strokes.len()) else {
            return Err(nothing_left());
        };
        let in_holder = if plan.pens.list().is_empty() { self.in_holder.load(Ordering::SeqCst) } else { UNKNOWN_PEN };
        let rest = rest_of_plan(&plan, first, in_holder, &self.profile())?;
        let label = plan.label.clone();
        self.start(&device, rest.gcode(), &label, Some(plan), first)
    }

    /// No more offered.
    ///
    /// # Errors
    ///
    /// While drawing.
    pub fn forget_unfinished(&self) -> Result<(), PlotterError> {
        let _device = self.device.lock();
        if self.drawing() {
            return Err(busy());
        }
        self.unfinished.forget();
        Ok(())
    }

    /// Pause after the stroke (or on the spot for the outline).
    pub fn pause(&self) {
        if let Some(job) = self.job.lock().clone() {
            job.pause();
        }
    }

    /// Stop feeding lines, lift the pen, go home.
    pub fn cancel(&self) {
        if let Some(job) = self.job.lock().clone() {
            job.cancel();
        }
    }

    /// Draws what is left, the way the profile says now. In a pause for another pen it means that this pen is in the
    /// holder.
    ///
    /// # Errors
    ///
    /// Without a plotter, and what the guard refuses for the rest.
    pub fn resume(&self) -> Result<(), PlotterError> {
        let device = self.device.lock();
        let Some(job) = self.job.lock().clone() else { return Ok(()) };
        job.let_go();
        let plan = self.plan.lock().clone();
        let (Some(plan), true) = (plan, job.paused()) else { return Ok(()) };
        let g = device.guard.as_ref().ok_or_else(no_device)?;
        let profile = self.profile();
        let status = job.status();
        let in_holder = status.change.map_or_else(|| self.in_holder.load(Ordering::SeqCst), |change| change.pen);
        let rest = rest_of_plan(&plan, status.drawn.min(plan.strokes.len()), in_holder, &profile)?;
        let report = g.authorize(rest.gcode())?;
        may_change_pens(g, &report)?;
        self.in_holder.store(in_holder, Ordering::SeqCst);
        job.resume(job_part(rest.gcode(), &report, &plan.pens, &profile));
        Ok(())
    }

    /// The program ends: a job is cancelled, or stopped when there is no time for that; the motors are let go.
    pub fn close(&self, patience: Duration) {
        if let Some(job) = self.job.lock().clone().filter(|j| j.running()) {
            job.cancel();
            let deadline = Instant::now() + patience;
            while job.running() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(50));
            }
            if job.running() {
                job.stop();
            }
        }
        // a command may still hold the lock; motors that stay on are worse than a race
        let mut device = match self.device.try_lock_for(Duration::from_secs(2)) {
            Some(d) => d,
            None => return,
        };
        device.closing = true;
        Self::drop_device(&mut device);
        self.publish(&device);
    }

    /// What the plotter told about itself (firmware, `$$`, `$#`, a bridge); none without one. Never waits for a
    /// command.
    pub fn info(&self) -> Option<Info> {
        let c = self.seen.lock().controller.clone()?;
        c.connected().then(|| c.info())
    }

    /// What the window shows; never waits for a command.
    pub fn status(&self) -> PlotterStatus {
        let job = self.job.lock().as_ref().map(|j| j.status()).unwrap_or_default();
        let unfinished = if job.running() { None } else { self.unfinished.left() };
        let (c, g, port, motors_left) = {
            let seen = self.seen.lock();
            (seen.controller.clone(), seen.guard.clone(), seen.port.clone(), seen.motors_left)
        };
        let connected = c.as_ref().is_some_and(Grbl::connected);
        let message = c.as_ref().map(|c| c.info().last_message).unwrap_or_default();
        match (c, g) {
            (Some(c), Some(g)) if connected => {
                let info = c.info();
                PlotterStatus {
                    connected,
                    machine: info.status,
                    message,
                    readiness: g.readiness(),
                    stopped: c.halted(),
                    simulated: is_simulator(&port),
                    motors: g.motors(),
                    version: info.version,
                    motors_left_on: false,
                    job,
                    port,
                    unfinished,
                }
            }
            (_, g) => PlotterStatus {
                port,
                message,
                motors_left_on: g.map_or(motors_left, |g| g.holding()),
                job,
                unfinished,
                ..PlotterStatus::default()
            },
        }
    }
}

#[cfg(test)]
mod bridge_tests;

#[cfg(test)]
mod pen_tests;

#[cfg(test)]
mod unfinished_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn plotter() -> (Plotter, std::path::PathBuf) {
        let home =
            std::env::temp_dir().join(format!("vecscribe-plotter-{}-{:?}", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a folder");
        (Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json")))), home)
    }

    #[test]
    fn a_sheet_is_drawn_on_the_simulated_plotter() {
        let (p, home) = plotter();
        p.connect("mock", 115_200, true).expect("connected");
        assert!(p.status().connected);
        assert!(
            p.draw_sheet(&[vec![Point::new(10.0, 10.0), Point::new(50.0, 10.0)]], 165.0, 205.0, "1")
                .is_err_and(|e| e.code.as_deref() == Some("origin"))
        );
        p.command(Command::Zero).expect("zero");
        p.draw_sheet(&[vec![Point::new(10.0, 10.0), Point::new(50.0, 10.0)]], 165.0, 205.0, "1").expect("drawing");
        let deadline = Instant::now() + Duration::from_secs(10);
        while p.drawing() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(p.status().job.state, "done");
        p.disconnect().expect("disconnected");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A plotter whose motors are held between moves, with its zero set.
    fn held(port: &str) -> (Plotter, std::path::PathBuf) {
        let (p, home) = plotter();
        p.connect(port, 115_200, true).expect("connected");
        p.command(Command::KeepMotorsOn).expect("held");
        p.command(Command::Zero).expect("zero");
        assert_eq!(p.status().motors, "held");
        (p, home)
    }

    fn minutes(n: u64) -> Instant {
        Instant::now() + Duration::from_secs(n * 60)
    }

    fn origin(p: &Plotter) -> bool {
        p.status().readiness.iter().any(|(what, done)| *what == "origin" && *done)
    }

    fn until(what: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !what() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(what());
    }

    #[test]
    fn a_plotter_nobody_uses_lets_its_motors_go_and_the_next_command_wakes_it() {
        let (p, home) = held("mock");
        assert!(!p.sleep_if_idle(minutes(14)));
        assert!(origin(&p));
        assert!(p.sleep_if_idle(minutes(16)));
        let s = p.status();
        assert!(s.connected && s.motors == "asleep" && !s.motors_left_on);
        assert!(!origin(&p), "the carriage may have been moved by hand");
        assert!(!p.sleep_if_idle(minutes(40)), "it sleeps already");
        assert_eq!(p.info().and_then(|i| i.settings.get(&1).copied()), Some(25.0));

        p.command(Command::Jog { dx: 1.0, dy: 0.0, dz: 0.0 }).expect("it wakes");
        assert_eq!(p.status().motors, "held");
        assert!(!p.sleep_if_idle(minutes(14)), "its time begins anew");
        p.command(Command::Zero).expect("zero");
        assert!(origin(&p));
        assert!(p.sleep_if_idle(minutes(16)), "it falls asleep again");
        p.disconnect().expect("disconnected");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_time_till_the_sleep_is_the_chosen_one_but_never_too_long() {
        let (p, home) = held("mock");
        p.sleep_after(Duration::from_secs(5 * 60));
        assert!(!p.sleep_if_idle(minutes(4)));
        p.sleep_after(Duration::from_secs(24 * 3600));
        assert!(!p.sleep_if_idle(minutes(89)));
        assert!(p.sleep_if_idle(minutes(91)));
        p.command(Command::FreeMotors).expect("released after every move");
        assert!(!p.sleep_if_idle(minutes(91)), "nothing is held");
        p.disconnect().expect("disconnected");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_paused_sheet_waits_longer_and_can_be_gone_on_with_after_the_sleep() {
        let (p, home) = held("demo");
        let line = |y: f64| vec![Point::new(10.0, y), Point::new(16.0, y)];
        let strokes: Vec<Stroke> = (1..40).map(|n| line(f64::from(n) * 3.0)).collect();
        p.draw_sheet(&strokes, 165.0, 205.0, "1").expect("drawing");
        until(|| p.status().job.drawn > 0);
        assert!(!p.sleep_if_idle(minutes(200)), "a sheet being drawn is not left");
        p.touch();
        p.pause();
        until(|| p.status().job.state == "paused");
        assert!(!p.sleep_if_idle(minutes(89)));
        assert!(p.sleep_if_idle(minutes(91)));
        let s = p.status();
        assert!(!s.job.running() && s.motors == "asleep" && !s.stopped);
        assert!(s.unfinished.is_some(), "the rest of the sheet is offered");
        p.disconnect().expect("disconnected");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_stop_while_it_sleeps_can_be_unlocked() {
        let (p, home) = held("mock");
        assert!(p.sleep_if_idle(minutes(16)));
        p.emergency_stop().expect("stopped");
        assert!(p.command(Command::Jog { dx: 1.0, dy: 0.0, dz: 0.0 }).is_err());
        p.command(Command::Unlock).expect("unlocked");
        p.command(Command::Jog { dx: 1.0, dy: 0.0, dz: 0.0 }).expect("it wakes");
        assert_eq!(p.status().motors, "held");
        p.disconnect().expect("disconnected");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_axis_test_goes_up_to_four_inches() {
        let (p, home) = plotter();
        p.connect("mock", 115_200, true).expect("connected");
        p.command(Command::AxisTest { dx: 101.6, dy: 0.0 }).expect("4 inches");
        assert_eq!(p.position().expect("still").0, 101.6);
        assert!(p.command(Command::AxisTest { dx: 0.0, dy: -102.0 }).is_err_and(|e| e.code.as_deref() == Some("jog")));
        p.disconnect().expect("disconnected");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn nothing_moves_without_a_plotter_and_a_stop_needs_one() {
        let (p, home) = plotter();
        assert_eq!(p.command(Command::PenUp).err().and_then(|e| e.code), Some("no_device".to_owned()));
        assert!(p.emergency_stop().is_err());
        assert!(p.ports().last().is_some_and(|d| d.port == "demo"));
        let _ = std::fs::remove_dir_all(&home);
    }
}
