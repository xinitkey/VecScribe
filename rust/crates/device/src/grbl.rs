//! The Grbl controller: acknowledgements, status and character-counting streaming (`device/grbl.py`).
//!
//! Two facts shape it. Grbl answers every line strictly in order with "ok" or "error:N", so a queue of unanswered
//! lines always tells which line a reply belongs to. And it treats CR and LF as separate line ends, answering CRLF
//! with two "ok", so lines end with a single LF.
//!
//! Locks: Python's `_cond` and `_sender` may be taken twice by one thread. Here the queue lock is never held while
//! the loss of the link is reported (the writer reports it after letting go), and the sender lock is reentrant.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex, ReentrantMutex};
use vecscribe_machine::gcode::clean_lines;

use crate::codes::explain;
use crate::link::{Link, Written};
use crate::transport::is_network_url;

const POLL_INTERVAL: Duration = Duration::from_millis(500);
/// Longer than any dwell of a pen.
const SURELY_STILL: Duration = Duration::from_secs(5);
/// An ESP32 that was reset by the open needs about 2 s.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
/// Silence while streaming: the link is dead.
const LINK_TIMEOUT: Duration = Duration::from_secs(10);
/// Idle but lines unacknowledged: bytes were lost.
const STALL_TIMEOUT: Duration = Duration::from_secs(8);
/// A write that takes longer hangs; a stop does not wait for it.
const STOP_PATIENCE: Duration = Duration::from_millis(250);
/// States in which nothing is acknowledged.
const WAITING: [&str; 3] = ["Hold", "Door", "Home"];

/// The controller did not answer, or refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ControllerError {
    /// In English.
    pub message: String,
    /// For the page: `silent`, `bridge_busy`, `port_busy` and so on.
    pub code: Option<&'static str>,
}

impl ControllerError {
    fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), code: None }
    }
}

impl std::fmt::Display for ControllerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ControllerError {}

/// How a stream ended.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StreamResult {
    /// Lines acknowledged.
    pub sent: usize,
    /// Lines of the program.
    pub total: usize,
    /// Ended by a cancel.
    pub cancelled: bool,
    /// Ended at a place to pause, before the end.
    pub paused: bool,
    /// What ended it otherwise.
    pub error: Option<String>,
}

impl StreamResult {
    fn failed(sent: usize, total: usize, error: impl Into<String>) -> Self {
        Self { sent, total, error: Some(error.into()), ..Self::default() }
    }
}

/// The last status report.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Status {
    /// Idle, Run, Hold, Jog, Alarm, Door, Home…; empty before the first report.
    pub state: String,
    /// Machine position.
    pub mpos: Option<Vec<f64>>,
    /// Work position.
    pub wpos: Option<Vec<f64>>,
    /// Work offset.
    pub wco: Option<Vec<f64>>,
}

/// What the controller told about itself.
#[derive(Debug, Clone, Default)]
pub struct Info {
    /// Of its firmware.
    pub version: String,
    /// `$$`.
    pub settings: HashMap<u32, f64>,
    /// `$#`: G54, G92 and the rest.
    pub offsets: HashMap<String, Vec<f64>>,
    /// The last report.
    pub status: Status,
    /// Set by a buffering bridge.
    pub bridge_rx: Option<usize>,
    /// Restarts seen since connecting.
    pub reset_count: u32,
    /// The last thing it said that a person may want to read.
    pub last_message: String,
}

/// A flag that can be waited for.
#[derive(Default)]
struct Event {
    set: Mutex<bool>,
    cond: Condvar,
}

impl Event {
    fn set(&self) {
        *self.set.lock() = true;
        self.cond.notify_all();
    }

    fn clear(&self) {
        *self.set.lock() = false;
    }

    fn wait(&self, timeout: Duration) -> bool {
        let mut set = self.set.lock();
        if !*set {
            self.cond.wait_for(&mut set, timeout);
        }
        *set
    }
}

/// The lines on the wire that have not been acknowledged, in wire order, and how those that were came back.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<u64>,
    /// Line number -> its error, once it is answered.
    answered: HashMap<u64, Option<String>>,
    next: u64,
    /// An alarm, a reset or a lost link.
    fault: Option<String>,
}

impl Queue {
    fn fail_all(&mut self, reason: &str) {
        while let Some(id) = self.waiting.pop_front() {
            self.answered.insert(id, Some(reason.to_owned()));
        }
    }

    fn done(&self, id: u64) -> bool {
        self.answered.contains_key(&id)
    }
}

struct Shared {
    queue: Mutex<Queue>,
    cond: Condvar,
    /// One sender at a time; `power_down` holds it and calls `run`.
    sender: ReentrantMutex<()>,
    info: Mutex<Info>,
    status_seen: Event,
    flushed: Event,
    polling: Mutex<Arc<AtomicBool>>,
    network: AtomicBool,
    busy: AtomicBool,
    /// The bridge dropped lines.
    needs_flush: AtomicBool,
    /// An error came that no line of ours was waiting for.
    refused: AtomicBool,
    connected: AtomicBool,
    /// Emergency stop: send nothing until unlocked.
    halted: AtomicBool,
    /// A stop did not wait for the write before it.
    overtaken: AtomicBool,
    hold_asked: AtomicBool,
    rx_budget: usize,
    link: Mutex<Option<Link>>,
    generation: AtomicU32,
}

/// The controller of a Grbl board.
#[derive(Clone)]
pub struct Grbl(Arc<Shared>);

impl Grbl {
    /// `rx_budget`: bytes on the wire without an answer; the board has room for 127.
    pub fn new(rx_budget: usize) -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue::default()),
            cond: Condvar::new(),
            sender: ReentrantMutex::new(()),
            info: Mutex::new(Info::default()),
            status_seen: Event::default(),
            flushed: Event::default(),
            polling: Mutex::new(Arc::new(AtomicBool::new(true))),
            network: AtomicBool::new(false),
            busy: AtomicBool::new(false),
            needs_flush: AtomicBool::new(false),
            refused: AtomicBool::new(false),
            connected: AtomicBool::new(false),
            halted: AtomicBool::new(false),
            overtaken: AtomicBool::new(false),
            hold_asked: AtomicBool::new(false),
            rx_budget,
            link: Mutex::new(None),
            generation: AtomicU32::new(0),
        });
        let (on_line, on_lost) = (Arc::downgrade(&shared), Arc::downgrade(&shared));
        let link = Link::new(
            move |lines| {
                if let Some(s) = on_line.upgrade() {
                    Grbl(s).on_lines(lines);
                }
            },
            move |reason| {
                if let Some(s) = on_lost.upgrade() {
                    Grbl(s).on_lost(reason);
                }
            },
        );
        *shared.link.lock() = Some(link);
        Self(shared)
    }

    fn link(&self) -> Link {
        self.0.link.lock().clone().expect("the link is made with the controller")
    }

    /// What the controller told about itself.
    pub fn info(&self) -> Info {
        self.0.info.lock().clone()
    }

    /// The last status report.
    pub fn status(&self) -> Status {
        self.0.info.lock().status.clone()
    }

    /// The work offset as `$#` told it, before a status report carries it: the work position follows.
    pub fn adopt_offset(&self, wco: Vec<f64>) {
        let mut info = self.0.info.lock();
        if let Some(mpos) = info.status.mpos.clone() {
            info.status.wpos = Some(mpos.iter().zip(&wco).map(|(m, w)| vecscribe_machine::numbers::rounded(m - w, 3)).collect());
        }
        info.status.wco = Some(wco);
    }

    /// Whether an emergency stop holds every line back.
    pub fn halted(&self) -> bool {
        self.0.halted.load(Ordering::SeqCst)
    }

    /// Whether it is connected and the link is open.
    pub fn connected(&self) -> bool {
        self.0.connected.load(Ordering::SeqCst) && self.link().is_open()
    }

    /// The transport, for tests that look at the simulated board.
    pub fn transport(&self) -> Option<Arc<dyn crate::transport::Transport>> {
        self.link().transport()
    }

    fn forget(&self) {
        *self.0.info.lock() = Info::default();
    }

    // -- connection ---------------------------------------------------------- //

    /// Opens the port and talks to the controller; reads only, moves nothing.
    ///
    /// # Errors
    ///
    /// When the port cannot be opened or the controller does not answer.
    pub fn connect(&self, url: &str, baudrate: u32) -> Result<(), ControllerError> {
        self.open(url, baudrate)?;
        if let Err(e) = self.introduce() {
            self.link().close();
            return Err(e);
        }
        self.0.connected.store(true, Ordering::SeqCst);
        self.poll();
        Ok(())
    }

    /// Opens the port of a board that may still write what another program sent it, and waits till it is through, for
    /// `patience` at most. Until then it is asked for its state only: Grbl answers nothing else on the way. Then it is at
    /// rest, held or in alarm; its settings and offsets were not asked for.
    ///
    /// # Errors
    ///
    /// When the port cannot be opened, the controller does not answer, or it goes on moving.
    pub fn take_over(&self, url: &str, baudrate: u32, patience: Duration) -> Result<(), ControllerError> {
        self.open(url, baudrate)?;
        let came_to_rest = self.end_foreign_line().and_then(|()| {
            self.0.connected.store(true, Ordering::SeqCst);
            let deadline = Instant::now() + patience;
            let mut still_since: Option<Instant> = None;
            loop {
                // During a dwell the board can say Idle with more moves pending. Only
                // trust a single report if we asked for it after the final refusal.
                let through = self.0.refused.load(Ordering::SeqCst) || self.info().reset_count > 0;
                if !self.refresh(CONNECT_TIMEOUT) {
                    break;
                }
                match self.status().state.as_str() {
                    "Run" | "Jog" => still_since = None,
                    "Idle" if !through && still_since.get_or_insert_with(Instant::now).elapsed() < SURELY_STILL => {}
                    _ => return Ok(()),
                }
                if Instant::now() > deadline {
                    return Err(ControllerError { message: "the plotter did not come to rest".into(), code: None });
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            Err(ControllerError { message: "the plotter does not answer any more".into(), code: Some("silent") })
        });
        if came_to_rest.is_err() {
            self.close();
        }
        came_to_rest
    }

    fn open(&self, url: &str, baudrate: u32) -> Result<(), ControllerError> {
        self.forget();
        self.0.network.store(is_network_url(url), Ordering::SeqCst);
        for flag in [&self.0.busy, &self.0.needs_flush, &self.0.refused, &self.0.halted, &self.0.hold_asked, &self.0.overtaken] {
            flag.store(false, Ordering::SeqCst);
        }
        {
            let mut q = self.0.queue.lock();
            q.waiting.clear();
            q.answered.clear();
            q.fault = None;
        }
        self.link().open(url, baudrate).map_err(|e| ControllerError { message: e.message, code: e.code })
    }

    /// Asks for the status from now on, until told not to or disconnected.
    fn poll(&self) {
        let stop = Arc::new(AtomicBool::new(false));
        std::mem::replace(&mut *self.0.polling.lock(), Arc::clone(&stop)).store(true, Ordering::SeqCst);
        let me = self.clone();
        let _ = std::thread::Builder::new().name("plotter-status".to_owned()).spawn(move || {
            loop {
                std::thread::sleep(POLL_INTERVAL);
                if stop.load(Ordering::SeqCst) || !me.connected() {
                    return;
                }
                me.write_or_report(b"?"); // a real-time byte: no line end, no "ok"
            }
        });
    }

    /// Closes the port; every line waiting fails.
    pub fn close(&self) {
        self.0.connected.store(false, Ordering::SeqCst);
        self.0.polling.lock().store(true, Ordering::SeqCst);
        self.link().close();
        self.fail_all("disconnected");
    }

    /// Whatever another program left on the line is over, and the controller answers.
    fn end_foreign_line(&self) -> Result<(), ControllerError> {
        // A line another client left half-sent must not run: with a sign in it that no line has, Grbl refuses the
        // whole of it; the bracket ends a comment it may be in. Not "$": Grbl_ESP32 drops the bracket, takes a "$"
        // that is left for a jog, and looks for its words in what an earlier line left in the buffer.
        self.write_or_report(b")@\n");
        self.await_status()
    }

    fn introduce(&self) -> Result<(), ControllerError> {
        self.end_foreign_line()?;
        self.await_quiet();
        {
            let mut info = self.0.info.lock();
            info.reset_count = 0;
            info.last_message = String::new(); // of that refusal
        }
        if self.0.network.load(Ordering::SeqCst) {
            self.run(";vecscribe:hello", Duration::from_secs(5))?; // a plain comment for anything but our bridge
        }
        for query in ["$I", "$$", "$#"] {
            self.run(query, Duration::from_secs(5))?;
        }
        Ok(())
    }

    fn await_status(&self) -> Result<(), ControllerError> {
        self.0.status_seen.clear();
        let deadline = Instant::now() + CONNECT_TIMEOUT;
        while Instant::now() < deadline && self.link().is_open() && !self.0.busy.load(Ordering::SeqCst) {
            self.write_or_report(b"?");
            if self.0.status_seen.wait(Duration::from_millis(500)) {
                return Ok(());
            }
        }
        if self.0.busy.load(Ordering::SeqCst) {
            return Err(ControllerError {
                message: "another client is connected to the bridge".into(),
                code: Some("bridge_busy"),
            });
        }
        if self.0.network.load(Ordering::SeqCst) {
            return Err(ControllerError {
                message: "connected to the bridge, but the plotter does not answer: another client holds the bridge, \
                          other software holds the serial port, or the plotter is off"
                    .into(),
                code: Some("bridge_silent"),
            });
        }
        Err(ControllerError {
            message: "the plotter does not answer: is it the right port? Check the power, the cable and the baud rate".into(),
            code: Some("silent"),
        })
    }

    /// Lets stray replies (the boot log, another client's answers) run out.
    fn await_quiet(&self) {
        let quiet = if self.0.network.load(Ordering::SeqCst) { Duration::from_millis(600) } else { Duration::from_millis(200) };
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline && self.link().last_rx().elapsed() < quiet {
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Writes; a write that loses the link reports it.
    fn write_or_report(&self, data: &[u8]) -> bool {
        let link = self.link();
        match link.write(data) {
            Written::Sent => true,
            Written::Closed => false,
            Written::Lost(reason) => {
                link.report_lost(&reason);
                false
            }
        }
    }

    // -- receiving ----------------------------------------------------------- //

    /// The lines of one read, under one hold of the queue: the stream sees all their answers or none.
    fn on_lines(&self, lines: &[String]) {
        let mut q = self.0.queue.lock();
        for line in lines {
            self.on_line(line, &mut q);
        }
        self.0.cond.notify_all();
    }

    fn on_line(&self, line: &str, q: &mut Queue) {
        let low = line.to_lowercase();
        if line.starts_with('<') && line.ends_with('>') {
            let mut info = self.0.info.lock();
            info.status = parse_status(line, &info.status);
            drop(info);
            self.0.status_seen.set();
        } else if low.starts_with("ok") {
            acknowledge(q, None);
        } else if low.starts_with("error") {
            let message = explain(line);
            {
                let mut info = self.0.info.lock();
                self.0.needs_flush.store(info.bridge_rx.is_some_and(|rx| rx > 0), Ordering::SeqCst);
                info.last_message.clone_from(&message);
            }
            if q.waiting.is_empty() {
                self.0.refused.store(true, Ordering::SeqCst);
            }
            acknowledge(q, Some(message));
        } else if low.starts_with("alarm") {
            self.fault_in(q, &explain(line));
        } else if line.starts_with("Grbl ") {
            self.0.info.lock().reset_count += 1;
            if self.0.connected.load(Ordering::SeqCst) {
                self.fault_in(q, "the controller was reset");
            }
        } else if line.starts_with('[') {
            self.on_bracket(line);
        } else if let Some((number, value)) = setting(line) {
            self.0.info.lock().settings.insert(number, value);
        }
    }

    fn on_bracket(&self, line: &str) {
        let mut info = self.0.info.lock();
        if let Some(rx) = bridge(line) {
            info.bridge_rx = Some(rx);
        } else if line == "[VECSCRIBE:busy]" {
            self.0.busy.store(true, Ordering::SeqCst);
        } else if line == "[VECSCRIBE:flushed]" {
            drop(info);
            self.0.flushed.set();
        } else if let Some((name, values)) = vector(line) {
            info.offsets.insert(name, values);
        } else if let Some(rest) = line.strip_prefix("[VER:") {
            info.version = rest.strip_suffix(']').unwrap_or(rest).trim_end_matches(':').to_owned();
        } else if let Some(rest) = line.strip_prefix("[MSG:") {
            info.last_message = rest.strip_suffix(']').unwrap_or(rest).to_owned();
        }
    }

    fn on_lost(&self, reason: &str) {
        self.0.connected.store(false, Ordering::SeqCst);
        self.on_fault(&format!("connection lost: {reason}"));
    }

    fn on_fault(&self, reason: &str) {
        let mut q = self.0.queue.lock();
        self.fault_in(&mut q, reason);
        self.0.cond.notify_all();
    }

    /// An alarm, a reset or a lost link: every line waiting fails; the queue is held by the caller.
    fn fault_in(&self, q: &mut Queue, reason: &str) {
        {
            let mut info = self.0.info.lock();
            self.0.needs_flush.store(info.bridge_rx.is_some_and(|rx| rx > 0), Ordering::SeqCst);
            info.last_message = reason.to_owned();
        }
        if q.fault.is_none() {
            q.fault = Some(reason.to_owned());
        }
        q.fail_all(reason);
    }

    fn fail_all(&self, reason: &str) {
        let mut q = self.0.queue.lock();
        q.fail_all(reason);
        self.0.cond.notify_all();
    }

    // -- sending ------------------------------------------------------------- //

    fn rx_budget(&self) -> usize {
        self.0.info.lock().bridge_rx.filter(|rx| *rx > 0).unwrap_or(self.0.rx_budget)
    }

    /// Puts a line on the wire; queue order equals wire order. None when it was not sent.
    fn post(&self, line: &str, permitted: impl FnOnce(&Queue) -> bool) -> Option<u64> {
        let link = self.link();
        let lost;
        {
            let mut q = self.0.queue.lock();
            // Faults and reset reports take this same lock. Check again here,
            // even when there is room for more than one line in the buffer.
            if self.0.halted.load(Ordering::SeqCst) || !permitted(&q) {
                return None;
            }
            let id = q.next;
            q.next += 1;
            q.waiting.push_back(id);
            let mut data = line.as_bytes().to_vec();
            data.push(b'\n');
            let mut written = link.write(&data);
            if self.0.overtaken.swap(false, Ordering::SeqCst) {
                // the end of this line may have come after the reset
                let _ = link.write(b"\x18");
                if written == Written::Sent {
                    written = Written::Closed;
                }
            }
            match written {
                Written::Sent => return Some(id),
                Written::Closed => lost = None,
                Written::Lost(reason) => lost = Some(reason),
            }
            q.waiting.retain(|w| *w != id);
        }
        if let Some(reason) = lost {
            link.report_lost(&reason);
        }
        None
    }

    fn wait_done(&self, id: u64, timeout: Duration) -> Option<Option<String>> {
        let deadline = Instant::now() + timeout;
        let mut q = self.0.queue.lock();
        while !q.done(id) {
            if self.0.cond.wait_until(&mut q, deadline).timed_out() {
                break;
            }
        }
        q.answered.remove(&id)
    }

    /// Sends one line and waits for its "ok".
    ///
    /// # Errors
    ///
    /// When it is not ASCII, cannot be sent, gets no answer in time, or an error.
    pub fn run(&self, line: &str, timeout: Duration) -> Result<(), ControllerError> {
        self.run_checked(line, timeout, None)
    }

    /// A finishing move is valid only while the controller still knows its position.
    pub(crate) fn run_checked(&self, line: &str, timeout: Duration, resets: Option<u32>) -> Result<(), ControllerError> {
        if !line.is_ascii() {
            // any other byte may be a real-time command
            return Err(ControllerError::new(format!("not a command: {line}")));
        }
        let _one = self.0.sender.lock();
        self.resync();
        let unchanged = || resets.is_none_or(|n| n == self.0.info.lock().reset_count);
        let Some(id) = self.post(line, |_| unchanged()) else {
            if !unchanged() {
                return Err(ControllerError::new("the controller was reset"));
            }
            let why = if self.halted() { "stopped: unlock first" } else { "the connection is closed" };
            return Err(ControllerError::new(why));
        };
        match self.wait_done(id, timeout) {
            None => Err(ControllerError::new(format!("no reply to {line}"))),
            Some(Some(error)) => Err(ControllerError::new(error)),
            Some(None) => Ok(()),
        }
    }

    /// After an error the bridge dropped its queue; agrees on what is left.
    fn resync(&self) {
        if !self.0.needs_flush.load(Ordering::SeqCst) {
            return;
        }
        self.0.flushed.clear();
        self.write_or_report(b";vecscribe:flush\n");
        if self.0.flushed.wait(Duration::from_secs(10)) {
            self.0.needs_flush.store(false, Ordering::SeqCst);
            self.fail_all("flushed");
        }
    }

    fn drained(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        let mut q = self.0.queue.lock();
        while !q.waiting.is_empty() {
            if self.0.cond.wait_until(&mut q, deadline).timed_out() {
                return q.waiting.is_empty();
            }
        }
        true
    }

    /// Forgets lines that were sent but not executed, as far as possible: a buffering bridge drops its queue; lines
    /// already inside the controller still run, so their answers are awaited.
    pub fn drop_queue(&self, timeout: Duration) -> bool {
        if self.halted() {
            return true; // the reset dropped them
        }
        // the last report may be older than the hold
        let held = self.0.hold_asked.load(Ordering::SeqCst) || self.status().state == "Hold";
        if self.0.info.lock().bridge_rx.is_none_or(|rx| rx == 0) {
            if held {
                self.resume(); // a held controller acknowledges nothing
            }
            return self.drained(timeout);
        }
        self.0.flushed.clear();
        self.write_or_report(b";vecscribe:flush\n");
        if held {
            self.resume(); // after the flush, so the queue never runs
        }
        let flushed = self.0.flushed.wait(timeout);
        self.0.needs_flush.store(!flushed, Ordering::SeqCst);
        self.fail_all("flushed");
        flushed
    }

    // -- streaming ----------------------------------------------------------- //

    /// Keeps the receive buffer full, never over; with a small `budget` nearly empty. On `should_pause` the stream
    /// runs on to the line `stop_after` names for the number of lines that can no longer be taken back, and ends
    /// there. The first error, alarm, reset or silence ends the stream: a lost or rejected line must not be
    /// skipped, it may be the one lifting the pen.
    pub fn stream(&self, gcode: &str, controls: &mut StreamControls<'_>, budget: Option<usize>) -> StreamResult {
        let lines = clean_lines(gcode);
        let rx_budget = self.rx_budget();
        if let Some(long) = lines.iter().find(|l| l.len() + 1 > rx_budget) {
            let head: String = long.chars().take(40).collect();
            return StreamResult::failed(0, lines.len(), format!("line too long: {head}"));
        }
        if !lines.iter().all(|l| l.is_ascii()) {
            return StreamResult::failed(0, lines.len(), "not a plain g-code program");
        }
        let _one = self.0.sender.lock();
        self.resync();
        if !self.drained(Duration::from_secs(5)) {
            return StreamResult::failed(0, lines.len(), "earlier commands were not acknowledged");
        }
        self.0.queue.lock().fault = None;
        let budget = budget.filter(|b| *b > 0).unwrap_or(rx_budget).min(rx_budget);
        self.stream_lines(&lines, controls, budget)
    }

    /// Drops what a buffering bridge still holds; how many lines of the window ran.
    fn take_back(&self, window: &mut VecDeque<(u64, usize, String)>) -> Result<usize, ControllerError> {
        if !self.drop_queue(Duration::from_secs(10)) {
            return Err(ControllerError::new("the bridge did not drop its queue"));
        }
        let mut ran = 0;
        let mut q = self.0.queue.lock();
        for (id, _, text) in window.drain(..) {
            match q.answered.remove(&id) {
                Some(Some(error)) if error != "flushed" => return Err(ControllerError::new(format!("{error} ({text})"))),
                Some(None) => ran += 1,
                _ => {}
            }
        }
        Ok(ran)
    }

    fn stream_lines(&self, lines: &[String], controls: &mut StreamControls<'_>, budget: usize) -> StreamResult {
        let total = lines.len();
        let mut limit = total;
        let mut pausing = false;
        let mut window: VecDeque<(u64, usize, String)> = VecDeque::new();
        let (mut sent, mut done, mut in_flight) = (0, 0, 0);
        let mut last_progress = Instant::now();
        while done < limit {
            if (controls.should_cancel)() {
                self.drop_queue(Duration::from_secs(10));
                return StreamResult { sent: done, total, cancelled: true, ..StreamResult::default() };
            }
            if !pausing && controls.stop_after.is_some() && (controls.should_pause)() {
                pausing = true;
                if self.0.info.lock().bridge_rx.is_some_and(|rx| rx > 0) && !window.is_empty() {
                    match self.take_back(&mut window) {
                        Ok(ran) => done += ran,
                        Err(e) => return StreamResult::failed(done, total, e.message),
                    }
                    (sent, in_flight) = (done, 0);
                }
                let stop = controls.stop_after.as_mut().map_or(sent, |f| f(sent));
                limit = total.min(sent.max(stop));
                continue;
            }
            while sent < limit && (window.is_empty() || in_flight + lines[sent].len() < budget) {
                let Some(id) = self.post(&lines[sent], |q| q.fault.is_none()) else {
                    let fault = self.0.queue.lock().fault.clone();
                    return StreamResult::failed(done, total, fault.unwrap_or_else(|| "the connection is closed".into()));
                };
                let cost = lines[sent].len() + 1;
                window.push_back((id, cost, lines[sent].clone()));
                in_flight += cost;
                sent += 1;
            }
            let fault = {
                let mut q = self.0.queue.lock();
                let first = window.front().map(|w| w.0);
                if !(first.is_some_and(|id| q.done(id)) || q.fault.is_some()) {
                    self.0.cond.wait_for(&mut q, Duration::from_millis(100));
                }
                q.fault.clone()
            };
            if let Some(fault) = fault {
                return StreamResult::failed(done, total, fault);
            }
            let before = done;
            loop {
                let answered = {
                    let mut q = self.0.queue.lock();
                    match window.front() {
                        Some((id, ..)) if q.done(*id) => q.answered.remove(id),
                        _ => None,
                    }
                };
                let Some(error) = answered else { break };
                let (_, cost, text) = window.pop_front().expect("a line was answered");
                if let Some(error) = error {
                    self.drop_queue(Duration::from_secs(10));
                    return StreamResult::failed(done, total, format!("{error} (line {}: {text})", done + 1));
                }
                in_flight -= cost;
                done += 1;
            }
            if done != before {
                last_progress = Instant::now();
                (controls.on_progress)(done, total);
            }
            if let Some(stalled) = self.stalled(last_progress) {
                self.drop_queue(Duration::from_secs(1));
                return StreamResult::failed(done, total, stalled);
            }
        }
        StreamResult { sent: done, total, paused: pausing && done < total, ..StreamResult::default() }
    }

    fn stalled(&self, last_progress: Instant) -> Option<String> {
        if self.link().last_rx().elapsed() > LINK_TIMEOUT {
            return Some(format!("no data from the plotter for {:.0} s", LINK_TIMEOUT.as_secs_f64()));
        }
        let state = self.status().state;
        if WAITING.contains(&state.as_str()) {
            return None;
        }
        if state == "Alarm" {
            return Some("the controller is in alarm".into());
        }
        if state == "Idle" && last_progress.elapsed() > STALL_TIMEOUT {
            return Some("the controller is idle but did not acknowledge the last lines".into());
        }
        None
    }

    /// Waits until a fresh status report says the machine stands still.
    pub fn wait_idle(&self, timeout: Duration) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline && self.connected() {
            self.0.status_seen.clear();
            self.write_or_report(b"?");
            if self.0.status_seen.wait(Duration::from_secs(1)) && self.status().state == "Idle" {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    /// Asks for the state now; the last report may be half a second old.
    pub fn refresh(&self, timeout: Duration) -> bool {
        self.0.status_seen.clear();
        self.write_or_report(b"?");
        self.0.status_seen.wait(timeout)
    }

    // -- real-time control --------------------------------------------------- //

    /// `!`: the motion stops gently and waits.
    pub fn hold(&self) {
        self.0.hold_asked.store(true, Ordering::SeqCst);
        self.write_or_report(b"!");
    }

    /// `~`: what was held goes on.
    pub fn resume(&self) {
        self.0.hold_asked.store(false, Ordering::SeqCst);
        self.write_or_report(b"~");
    }

    /// Resets the controller; nothing is sent after it until [`Grbl::unlock`]. Lines are written under the same lock,
    /// so each one is either on the wire before the reset, which discards it, or refused. A write that hangs is
    /// overtaken; what is left of its line is discarded by another reset.
    pub fn emergency_stop(&self) {
        self.0.halted.store(true, Ordering::SeqCst); // at once: from here on every line is refused
        let mut mine = self.0.queue.try_lock_for(STOP_PATIENCE);
        let link = self.link();
        if mine.is_none() {
            self.0.overtaken.store(true, Ordering::SeqCst);
            link.unblock();
            mine = self.0.queue.try_lock_for(STOP_PATIENCE);
        }
        self.0.hold_asked.store(false, Ordering::SeqCst);
        let mut lost = None;
        for byte in [b"!", b"\x18"] {
            // decelerate first: it loses fewer steps
            if let Written::Lost(reason) = link.write_now(byte) {
                lost = Some(reason);
            }
        }
        if let Some(mut q) = mine {
            q.fail_all("stopped"); // nobody will acknowledge them
            self.0.cond.notify_all();
        }
        if let Some(reason) = lost {
            link.report_lost(&reason);
        }
    }

    /// Stores a setting and restarts the controller: the last thing before [`Grbl::close`]. Works in any state, also
    /// after an emergency stop; nothing moves, and what still moves is stopped. Grbl looks at $1 only when the
    /// motors come to rest, so without the restart a changed one would not switch them off.
    ///
    /// # Errors
    ///
    /// When the setting is refused even after a restart, or the controller does not restart.
    pub fn power_down(&self, setting: &str) -> Result<(), ControllerError> {
        self.0.polling.lock().store(true, Ordering::SeqCst); // its answers would keep the line from being quiet
        let _one = self.0.sender.lock();
        if self.run(setting, Duration::from_secs(2)).is_err() {
            // stopped, held or moving
            self.restart()?;
            self.run(setting, Duration::from_secs(2))?;
        }
        self.restart()
    }

    /// [`Grbl::power_down`] with the connection kept: the status is asked for again after it.
    ///
    /// # Errors
    ///
    /// As [`Grbl::power_down`]; the motors may still be on then.
    pub fn rest(&self, setting: &str) -> Result<(), ControllerError> {
        let done = self.power_down(setting);
        self.poll();
        done
    }

    fn restart(&self) -> Result<(), ControllerError> {
        let seen = self.0.info.lock().reset_count;
        let lost = {
            let _q = self.0.queue.lock();
            self.0.halted.store(false, Ordering::SeqCst);
            self.0.hold_asked.store(false, Ordering::SeqCst);
            match self.link().write(b"\x18") {
                Written::Lost(reason) => Some(reason),
                _ => None,
            }
        };
        if let Some(reason) = lost {
            self.link().report_lost(&reason);
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while self.0.info.lock().reset_count == seen && Instant::now() < deadline && self.link().is_open() {
            std::thread::sleep(Duration::from_millis(20));
        }
        if self.0.info.lock().reset_count == seen {
            return Err(ControllerError::new("the controller did not restart"));
        }
        self.await_quiet();
        self.0.queue.lock().fault = None;
        Ok(())
    }

    /// Ends an emergency stop or an alarm: `$X`.
    ///
    /// # Errors
    ///
    /// When `$X` is refused or not answered.
    pub fn unlock(&self) -> Result<(), ControllerError> {
        self.await_quiet(); // the reset banner and its alarm
        {
            let mut q = self.0.queue.lock();
            self.0.halted.store(false, Ordering::SeqCst);
            q.fault = None;
        }
        self.run("$X", Duration::from_secs(5))
    }

    /// A counter that changes with every connection, so that a stale poller stops.
    pub fn generation(&self) -> u32 {
        self.0.generation.load(Ordering::SeqCst)
    }
}

fn acknowledge(q: &mut Queue, error: Option<String>) {
    if let Some(id) = q.waiting.pop_front() {
        q.answered.insert(id, error);
    }
}

/// What a stream asks while it runs.
pub struct StreamControls<'a> {
    /// Lines acknowledged, of so many.
    pub on_progress: &'a mut dyn FnMut(usize, usize),
    /// Asked before every line.
    pub should_cancel: &'a dyn Fn() -> bool,
    /// Asked before every line.
    pub should_pause: &'a dyn Fn() -> bool,
    /// For the number of lines that can no longer be taken back: the line to stop after.
    pub stop_after: Option<&'a mut dyn FnMut(usize) -> usize>,
}

/// `<Idle|MPos:1.0,2.0,0.0|WCO:...>`: the state, and the positions it has; the offset is kept from the report before,
/// because it comes only every few reports.
fn parse_status(line: &str, before: &Status) -> Status {
    let inner = &line[1..line.len() - 1];
    let mut fields = inner.split('|');
    let name = fields.next().unwrap_or_default();
    let mut out =
        Status { state: name.split(':').next().unwrap_or_default().to_owned(), wco: before.wco.clone(), ..Status::default() };
    for field in fields {
        let (key, value) = field.split_once(':').unwrap_or((field, ""));
        if matches!(key, "MPos" | "WPos" | "WCO") {
            let Ok(values) = value.split(',').map(str::parse::<f64>).collect::<Result<Vec<f64>, _>>() else { continue };
            match key {
                "MPos" => out.mpos = Some(values),
                "WPos" => out.wpos = Some(values),
                _ => out.wco = Some(values),
            }
        }
    }
    if let (Some(m), Some(w)) = (&out.mpos, &out.wco) {
        out.wpos = Some(m.iter().zip(w).map(|(m, w)| vecscribe_machine::numbers::rounded(m - w, 3)).collect());
    }
    out
}

/// `^\$(\d+)=([-\d.]+)`.
fn setting(line: &str) -> Option<(u32, f64)> {
    let (number, rest) = line.strip_prefix('$')?.split_once('=')?;
    let value: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '-' || *c == '.').collect();
    if number.is_empty() || !number.chars().all(|c| c.is_ascii_digit()) || value.is_empty() {
        return None;
    }
    Some((number.parse().ok()?, value.parse().ok()?))
}

/// `^\[(G5[4-9]|G28|G30|G92):([-\d.,]+)\]`.
fn vector(line: &str) -> Option<(String, Vec<f64>)> {
    let rest = line.strip_prefix('[')?;
    let (name, rest) = rest.split_once(':')?;
    let known = matches!(name, "G54" | "G55" | "G56" | "G57" | "G58" | "G59" | "G28" | "G30" | "G92");
    let values: String = rest.chars().take_while(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | ',')).collect();
    if !known || values.is_empty() || !rest[values.len()..].starts_with(']') {
        return None;
    }
    Some((name.to_owned(), values.split(',').map(|v| v.parse().ok()).collect::<Option<Vec<f64>>>()?))
}

/// `^\[VECSCRIBE:bridge v=\d+ rx=(\d+)\]`.
fn bridge(line: &str) -> Option<usize> {
    let rest = line.strip_prefix("[VECSCRIBE:bridge v=")?;
    let (version, rest) = rest.split_once(" rx=")?;
    let rx = rest.strip_suffix(']').filter(|_| rest.find(']') == Some(rest.len() - 1))?;
    let digits = |t: &str| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit());
    (digits(version) && digits(rx)).then(|| rx.parse().ok()).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connected() -> Grbl {
        let grbl = Grbl::new(100);
        grbl.connect("mock", 115_200).expect("connected");
        grbl
    }

    #[test]
    fn interruption_between_finish_lines_invalidates_the_next_move() {
        let c = connected();
        let old = c.info().reset_count;
        let timeout = Duration::from_secs(2);
        c.run_checked("G90", timeout, Some(old)).expect("before reset");
        c.on_lines(&["Grbl 1.1h".to_owned()]);
        assert!(c.run_checked("G1Z2F500", timeout, Some(old)).is_err());
        let port = c.transport().expect("open");
        let board = port.board().expect("simulated");
        assert!(!board.board().received_lines.iter().any(|line| line == "G1Z2F500"));
        c.close();
    }

    fn quiet() -> StreamControls<'static> {
        StreamControls {
            on_progress: Box::leak(Box::new(|_, _| {})),
            should_cancel: &|| false,
            should_pause: &|| false,
            stop_after: None,
        }
    }

    #[test]
    fn connecting_reads_the_board() {
        let grbl = connected();
        let info = grbl.info();
        assert_eq!(info.version, "1.3a.20221114");
        assert_eq!(info.settings.get(&1), Some(&25.0));
        assert_eq!(info.offsets.get("G54"), Some(&vec![0.0, -397.3, 0.0]));
        grbl.close();
    }

    #[test]
    fn a_program_is_streamed_whole() {
        let grbl = connected();
        let program: String = (0..60).map(|i| format!("G1X{i}Y{i}F2000\n")).collect();
        let result = grbl.stream(&program, &mut quiet(), None);
        assert_eq!(result, StreamResult { sent: 60, total: 60, ..StreamResult::default() });
        grbl.close();
    }

    #[test]
    fn an_error_ends_the_stream_at_its_line() {
        let grbl = connected();
        let result = grbl.stream("G1X1Y1F100\nG2X5Y5\nG1X2Y2\n", &mut quiet(), None);
        assert_eq!(result.sent, 1);
        assert!(
            result.error.as_deref().is_some_and(|e| e.starts_with("error:20 (unsupported command) (line 2: G2X5Y5)")),
            "{result:?}"
        );
        grbl.close();
    }

    #[test]
    fn after_a_stop_nothing_is_sent_until_unlocked() {
        let grbl = connected();
        grbl.emergency_stop();
        assert!(grbl.run("G0X1", Duration::from_secs(1)).is_err_and(|e| e.message == "stopped: unlock first"));
        grbl.unlock().expect("unlocked");
        grbl.run("G0X1", Duration::from_secs(1)).expect("runs again");
        grbl.close();
    }

    #[test]
    fn replies_are_read_as_python_reads_them() {
        assert_eq!(setting("$110=5000.000"), Some((110, 5000.0)));
        assert_eq!(vector("[G92:0.000,1.500,0.000]"), Some(("G92".to_owned(), vec![0.0, 1.5, 0.0])));
        assert_eq!(bridge("[VECSCRIBE:bridge v=1 rx=8192]"), Some(8192));
        let s = parse_status("<Idle|MPos:1.000,2.000,0.000|FS:0,0|WCO:0.000,-397.300,0.000>", &Status::default());
        assert_eq!((s.state.as_str(), s.wpos), ("Idle", Some(vec![1.0, 399.3, 0.0])));
    }
}
