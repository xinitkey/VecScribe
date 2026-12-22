//! A drawing in progress: pause, cancel, emergency stop, and a safe end (`device/job.py`).
//!
//! A pause finishes the stroke, lifts the pen and leaves the controller idle, so everything can be adjusted before
//! the rest is drawn. The rest may then be a new program (other pen heights, speeds or axes): a job is a chain of
//! parts. A program that fits into the controller as a whole, like the outline, can only be held where it is.
//!
//! A sheet written with several pens is such a chain too: the part of one pen ends with the pen raised over the zero,
//! and the job pauses by itself until somebody says that the next pen is in the holder.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::awake::KeepAwake;
use crate::grbl::{ControllerError, Grbl, StreamControls, StreamResult};

/// The planner still holds a few moves when the last line is taken.
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// Bytes in the controller of a job held on the spot: it takes none back.
const HOLD_BUDGET: usize = 24;

/// The pen a job waits for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PenChange {
    /// Its number, from 1.
    pub pen: u8,
    /// What the person calls it; may be empty.
    pub name: String,
    /// How many changes follow this one.
    pub more: usize,
}

/// Where a job is.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JobStatus {
    /// idle running pausing paused held cancelling finishing done cancelled stopped failed
    pub state: &'static str,
    /// Lines acknowledged, of all parts.
    pub sent: usize,
    /// Lines of all parts so far, and of those that wait for another pen.
    pub total: usize,
    /// What the window calls it.
    pub label: String,
    /// Seconds.
    pub estimate: Option<u64>,
    /// Seconds, without the pauses.
    pub elapsed: f64,
    /// Why it failed.
    pub error: Option<String>,
    /// What may be wrong although it ended.
    pub warning: Option<String>,
    /// Of the job.
    pub id: u64,
    /// Strokes on the paper.
    pub drawn: usize,
    /// Strokes of the job.
    pub strokes: usize,
    /// Paused by itself for this pen.
    pub change: Option<PenChange>,
}

impl JobStatus {
    /// Whether it still has the plotter.
    #[must_use]
    pub fn running(&self) -> bool {
        matches!(self.state, "running" | "pausing" | "paused" | "held" | "cancelling" | "finishing")
    }
}

/// One program and where it may be interrupted.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JobPart {
    /// The program.
    pub gcode: String,
    /// After each line: is the pen up and settled?
    pub pen_up: Vec<bool>,
    /// The last line of each stroke, from 1.
    pub ink_ends: Vec<usize>,
    /// How long it takes.
    pub seconds: u64,
    /// The pen it is followed by; none when it is the last part.
    pub change: Option<PenChange>,
    /// All that comes after that change.
    pub later: Later,
}

/// What a part leaves for other pens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Later {
    /// Lines of the program.
    pub lines: usize,
    /// Strokes.
    pub strokes: usize,
    /// How long it takes, without the changes.
    pub seconds: u64,
}

impl JobPart {
    /// How many lines to run, at least `sent`, so that the pen ends up raised.
    #[must_use]
    pub fn stop_after(&self, sent: usize) -> usize {
        (sent.max(1)..=self.pen_up.len()).find(|&n| self.pen_up[n - 1]).unwrap_or(self.pen_up.len())
    }

    /// Strokes done after so many lines.
    #[must_use]
    pub fn strokes_after(&self, lines: usize) -> usize {
        self.ink_ends.partition_point(|&end| end <= lines)
    }
}

/// Run before each part and after the job; what it says when it fails.
type Hook = Box<dyn Fn() -> Result<(), String> + Send + Sync>;
type Tell<T> = Box<dyn Fn(T) + Send + Sync>;
/// Told the last state of a job.
pub type Ended = Box<dyn Fn(&str) + Send + Sync>;

/// What a job is to do, and whom it tells.
pub struct JobSpec {
    /// The first part.
    pub part: JobPart,
    /// Lifts the pen and goes home after a cancel or failure.
    pub finish: Box<dyn Fn() -> Vec<String> + Send + Sync>,
    /// What the window calls it.
    pub label: String,
    /// Of the job.
    pub id: u64,
    /// Pause on the spot instead of after the stroke.
    pub hold: bool,
    /// Around every part.
    pub before: Option<Hook>,
    /// Around every part.
    pub after: Option<Hook>,
    /// Strokes on the paper before it begins.
    pub drawn: usize,
    /// Strokes on the paper now.
    pub progress: Option<Tell<usize>>,
    /// The carriage rests, and from now on the pen may be taken out.
    pub changing: Option<Box<dyn Fn() + Send + Sync>>,
    /// With the last state.
    pub ended: Option<Ended>,
    /// Keep the computer awake while it runs, in its thread; not worth it for the simulator.
    pub awake: bool,
}

struct Shared {
    c: Grbl,
    spec: JobSpec,
    status: Mutex<JobStatus>,
    cancelled: AtomicBool,
    stopped: AtomicBool,
    pause: AtomicBool,
    resumed: Mutex<Option<JobPart>>,
    part: Mutex<JobPart>,
    /// Lines and strokes done in earlier parts.
    before: Mutex<(usize, usize)>,
    clock: Mutex<Clock>,
}

#[derive(Debug, Clone, Copy)]
struct Clock {
    started: Instant,
    ended: Option<Instant>,
    paused_at: Option<Instant>,
}

impl Clock {
    fn elapsed(&self) -> f64 {
        self.ended.or(self.paused_at).unwrap_or_else(Instant::now).duration_since(self.started).as_secs_f64()
    }
}

/// One drawing running in its own thread, independent of the window.
pub struct Job {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Job {
    /// Starts drawing.
    pub fn start(controller: Grbl, spec: JobSpec) -> Self {
        let status = JobStatus {
            state: "running",
            label: spec.label.clone(),
            id: spec.id,
            estimate: Some(spec.part.seconds + spec.part.later.seconds),
            drawn: spec.drawn,
            strokes: spec.drawn + spec.part.ink_ends.len() + spec.part.later.strokes,
            ..JobStatus::default()
        };
        let shared = Arc::new(Shared {
            c: controller,
            part: Mutex::new(spec.part.clone()),
            before: Mutex::new((0, spec.drawn)),
            spec,
            status: Mutex::new(status),
            cancelled: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            pause: AtomicBool::new(false),
            resumed: Mutex::new(None),
            clock: Mutex::new(Clock { started: Instant::now(), ended: None, paused_at: None }),
        });
        let worker = Arc::clone(&shared);
        let thread = std::thread::Builder::new().name("plotter-job".to_owned()).spawn(move || work(&worker)).ok();
        Self { shared, thread: Mutex::new(thread) }
    }

    /// Waits for the end, at most so long.
    pub fn join(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while self.thread.lock().as_ref().is_some_and(|t| !t.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let finished = self.thread.lock().as_ref().is_none_or(JoinHandle::is_finished);
        if finished && let Some(t) = self.thread.lock().take() {
            let _ = t.join();
        }
        finished
    }

    /// Whether it still has the plotter.
    pub fn running(&self) -> bool {
        self.shared.status.lock().running()
    }

    /// Paused, or held on the spot: nothing moves until somebody lets it go on.
    pub fn waiting(&self) -> bool {
        matches!(self.shared.status.lock().state, "paused" | "held")
    }

    /// Idle with the pen up: the plotter may be used for something else.
    pub fn paused(&self) -> bool {
        self.shared.status.lock().state == "paused"
    }

    /// Where a paused job stands: its part, the lines of it done, and the strokes of the whole job.
    pub fn position(&self) -> (JobPart, usize, usize) {
        let status = self.shared.status.lock().clone();
        let lines_before = self.shared.before.lock().0;
        (self.shared.part.lock().clone(), status.sent - lines_before, status.drawn)
    }

    /// Where it is now.
    pub fn status(&self) -> JobStatus {
        let mut s = self.shared.status.lock().clone();
        s.elapsed = vecscribe_machine::numbers::rounded(self.shared.clock.lock().elapsed(), 1);
        s
    }

    /// After the stroke, or on the spot for a held job.
    pub fn pause(&self) {
        let mut status = self.shared.status.lock();
        if status.state != "running" {
            return;
        }
        if self.shared.spec.hold {
            self.shared.c.hold();
            status.state = "held";
            return;
        }
        status.state = "pausing";
        self.shared.pause.store(true, Ordering::SeqCst);
    }

    /// Goes on from a hold.
    pub fn let_go(&self) {
        let mut status = self.shared.status.lock();
        if status.state == "held" {
            self.shared.c.resume();
            status.state = "running";
        }
    }

    /// Goes on from a pause with the rest, which may be a new program.
    pub fn resume(&self, rest: JobPart) {
        let mut status = self.shared.status.lock();
        if status.state != "paused" {
            return;
        }
        status.state = "running";
        status.change = None;
        *self.shared.part.lock() = rest.clone();
        self.shared.pause.store(false, Ordering::SeqCst);
        *self.shared.resumed.lock() = Some(rest);
    }

    /// Stops feeding lines, then lifts the pen and goes home.
    pub fn cancel(&self) {
        let mut status = self.shared.status.lock();
        if matches!(status.state, "running" | "pausing" | "paused" | "held") {
            status.state = "cancelling";
            self.shared.cancelled.store(true, Ordering::SeqCst);
        }
    }

    /// Emergency: resets the controller; nothing moves afterwards. The flag goes first: whatever the worker does
    /// next, it must not send the finishing moves of an ordinary cancel.
    pub fn stop(&self) {
        self.shared.stopped.store(true, Ordering::SeqCst);
        self.shared.c.emergency_stop();
        self.shared.cancelled.store(true, Ordering::SeqCst);
    }
}

fn set(s: &Shared, change: impl FnOnce(&mut JobStatus)) {
    change(&mut s.status.lock());
}

fn work(s: &Arc<Shared>) {
    let _awake = s.spec.awake.then(KeepAwake::begin);
    let mut result: Option<StreamResult> = None;
    let drawn = catch_unwind(AssertUnwindSafe(|| -> Result<StreamResult, ControllerError> {
        let mut part = s.part.lock().clone();
        loop {
            let result = draw(s, &part)?;
            let change = part.change.take().filter(|_| !result.paused);
            if result.error.is_some() || result.cancelled || !(result.paused || change.is_some()) {
                return Ok(result);
            }
            part = match wait_for_resume(s, change)? {
                Some(rest) => rest,
                None => return Ok(StreamResult { cancelled: true, ..StreamResult::default() }),
            };
        }
    }));
    // the pen must still be lifted
    let error = match drawn {
        Ok(Ok(r)) => {
            let e = r.error.clone();
            result = Some(r);
            e
        }
        Ok(Err(e)) => Some(e.message),
        Err(panic) => Some(format!(
            "panic: {}",
            panic
                .downcast_ref::<&str>()
                .map(|t| (*t).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_default()
        )),
    };
    let ending = catch_unwind(AssertUnwindSafe(|| {
        let cancelled = result.as_ref().is_some_and(|r| r.cancelled);
        if (error.is_some() || cancelled) && !s.stopped.load(Ordering::SeqCst) {
            make_safe(s);
        }
        if let Err(e) = after(s) {
            set(s, |st| st.warning = st.warning.clone().or(Some(e)));
        }
    }));
    if ending.is_err() {
        set(s, |st| st.warning = st.warning.clone().or_else(|| Some("the end of the job failed".to_owned())));
    }
    end(s, result.as_ref(), error);
}

fn draw(s: &Arc<Shared>, part: &JobPart) -> Result<StreamResult, ControllerError> {
    if let Some(before) = &s.spec.before {
        before().map_err(|message| ControllerError { message, code: None })?;
    }
    let mut on_progress = |sent: usize, total: usize| progress(s, sent, total);
    let cancelled = || s.cancelled.load(Ordering::SeqCst);
    let pausing = || s.pause.load(Ordering::SeqCst);
    let mut stop_after = |sent: usize| part.stop_after(sent);
    let mut controls = StreamControls {
        on_progress: &mut on_progress,
        should_cancel: &cancelled,
        should_pause: &pausing,
        stop_after: Some(&mut stop_after),
    };
    let result = s.c.stream(&part.gcode, &mut controls, if s.spec.hold { Some(HOLD_BUDGET) } else { None });
    progress(s, result.sent, result.total);
    Ok(result)
}

fn progress(s: &Shared, sent: usize, total: usize) {
    let (lines, drawn_before) = *s.before.lock();
    let (drawn, later) = {
        let part = s.part.lock();
        (drawn_before + part.strokes_after(sent), part.later.lines)
    };
    set(s, |st| {
        st.sent = lines + sent;
        st.total = lines + total + later;
        st.drawn = drawn;
    });
    if let Some(tell) = &s.spec.progress {
        tell(drawn);
    }
}

/// Lets the last moves run out, then waits, for another pen if there is one to put in; none when cancelled.
fn wait_for_resume(s: &Arc<Shared>, change: Option<PenChange>) -> Result<Option<JobPart>, ControllerError> {
    let deadline = Instant::now() + IDLE_TIMEOUT;
    while !s.c.wait_idle(Duration::from_secs(2)) {
        if s.cancelled.load(Ordering::SeqCst) {
            return Ok(None);
        }
        if Instant::now() > deadline || !s.c.connected() {
            return Err(ControllerError { message: "the plotter did not come to rest".into(), code: None });
        }
    }
    after(s).map_err(|message| ControllerError { message, code: None })?; // during the pause the window may vanish
    if change.is_some()
        && let Some(changing) = &s.spec.changing
    {
        changing();
    }
    set(s, |st| {
        // for another pen it pauses without being told; a cancel in the meantime stays one
        if st.state == "pausing" || (change.is_some() && st.state == "running") {
            st.state = "paused";
            st.change = change;
        }
    });
    s.clock.lock().paused_at = Some(Instant::now());
    let rest = loop {
        if let Some(rest) = s.resumed.lock().take() {
            break rest;
        }
        if s.cancelled.load(Ordering::SeqCst) {
            return Ok(None);
        }
        if !s.c.connected() {
            return Err(ControllerError { message: "the connection was lost during the pause".into(), code: None });
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    {
        let mut clock = s.clock.lock();
        if let Some(paused) = clock.paused_at.take() {
            clock.started += paused.elapsed();
        }
    }
    let status = s.status.lock().clone();
    *s.before.lock() = (status.sent, status.drawn);
    let elapsed = s.clock.lock().elapsed().round_ties_even() as u64;
    set(s, |st| {
        st.estimate = Some(elapsed + rest.seconds + rest.later.seconds);
        st.strokes = status.drawn + rest.ink_ends.len() + rest.later.strokes;
    });
    Ok(Some(rest))
}

fn after(s: &Shared) -> Result<(), String> {
    match &s.spec.after {
        Some(after) if !s.stopped.load(Ordering::SeqCst) => after(),
        _ => Ok(()),
    }
}

fn make_safe(s: &Shared) {
    set(s, |st| st.state = "finishing");
    let resets = s.c.info().reset_count;
    let lines = (s.spec.finish)();
    if lines.is_empty() {
        set(s, |st| st.warning = Some("its height is no longer known".to_owned()));
    }
    for line in lines {
        if s.stopped.load(Ordering::SeqCst) {
            return;
        }
        if let Err(e) = s.c.run_checked(&line, Duration::from_secs(30), Some(resets)) {
            if !s.stopped.load(Ordering::SeqCst) {
                set(s, |st| st.warning = Some(format!("the pen may still be down: {line} failed ({e})")));
            }
            return;
        }
    }
}

fn end(s: &Shared, result: Option<&StreamResult>, error: Option<String>) {
    {
        let mut clock = s.clock.lock();
        clock.ended = Some(clock.paused_at.unwrap_or_else(Instant::now));
    }
    let state = if s.stopped.load(Ordering::SeqCst) {
        "stopped"
    } else if error.is_some() {
        "failed"
    } else if result.is_some_and(|r| r.cancelled) {
        "cancelled"
    } else {
        "done"
    };
    if let Some(ended) = &s.spec.ended {
        ended(state);
    }
    set(s, |st| {
        st.state = state;
        st.change = None;
        st.error = if state == "failed" { error } else { None };
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(gcode: &str) -> JobSpec {
        let lines = gcode.lines().count();
        JobSpec {
            part: JobPart {
                gcode: gcode.to_owned(),
                pen_up: vec![true; lines],
                ink_ends: vec![lines],
                seconds: 1,
                ..JobPart::default()
            },
            finish: Box::new(|| vec!["G90".to_owned(), "G1Z3F500".to_owned()]),
            label: "test".to_owned(),
            id: 1,
            hold: false,
            before: None,
            after: None,
            drawn: 0,
            progress: None,
            changing: None,
            ended: None,
            awake: false,
        }
    }

    #[test]
    fn a_job_runs_to_its_end() {
        let grbl = Grbl::new(100);
        grbl.connect("mock", 115_200).expect("connected");
        let job = Job::start(grbl.clone(), spec("G1X1Y1F1000\nG1X2Y2\nG1X3Y3\n"));
        assert!(job.join(Duration::from_secs(10)));
        let status = job.status();
        assert_eq!((status.state, status.sent, status.total, status.drawn), ("done", 3, 3, 1));
        grbl.close();
    }

    #[test]
    fn a_failed_job_lifts_the_pen() {
        let grbl = Grbl::new(100);
        grbl.connect("mock", 115_200).expect("connected");
        let job = Job::start(grbl.clone(), spec("G1X1Y1F1000\nG2X5Y5\nG1X3Y3\n"));
        assert!(job.join(Duration::from_secs(10)));
        assert_eq!(job.status().state, "failed");
        let lines = grbl.transport().and_then(|t| t.board().map(|b| b.board().received_lines.clone())).unwrap_or_default();
        assert_eq!(lines.last().map(String::as_str), Some("G1Z3F500"), "{lines:?}");
        grbl.close();
    }

    #[test]
    fn a_hook_that_fails_before_fails_the_job_and_one_after_leaves_a_warning() {
        let grbl = Grbl::new(100);
        grbl.connect("mock", 115_200).expect("connected");
        let refused =
            JobSpec { before: Some(Box::new(|| Err("the bridge did not take it".to_owned()))), ..spec("G1X1Y1F1000\n") };
        let job = Job::start(grbl.clone(), refused);
        assert!(job.join(Duration::from_secs(10)));
        let status = job.status();
        assert_eq!((status.state, status.sent), ("failed", 0));
        assert_eq!(status.error.as_deref(), Some("the bridge did not take it"));
        let late = JobSpec { after: Some(Box::new(|| Err("could not disarm".to_owned()))), ..spec("G1X1Y1F1000\n") };
        let job = Job::start(grbl.clone(), late);
        assert!(job.join(Duration::from_secs(10)));
        let status = job.status();
        assert_eq!((status.state, status.warning.as_deref()), ("done", Some("could not disarm")));
        grbl.close();
    }

    #[test]
    fn where_to_stop_is_after_the_pen_is_up() {
        let part = JobPart { pen_up: vec![false, true, false, false, true], ink_ends: vec![2, 5], ..JobPart::default() };
        assert_eq!((part.stop_after(0), part.stop_after(3), part.stop_after(5)), (2, 5, 5));
        assert_eq!((part.strokes_after(1), part.strokes_after(2), part.strokes_after(5)), (0, 1, 2));
    }
}
