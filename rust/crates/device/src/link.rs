//! A transport plus a reader thread that hands over complete lines: `device/link.py`.
//!
//! One difference: when a write fails, Python calls `on_lost` at once, under the locks of whoever wrote, which only
//! works because its locks may be taken twice. Here the writer learns that it lost the link and reports it itself,
//! after it has let go of its locks.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use vecscribe_text::is_space;

use crate::transport::{Transport, TransportError, open_transport};

/// More than this without a line end is the chatter of a board that starts.
const MAX_LINE: usize = 4096;

/// What becomes of a write.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    /// On the wire.
    Sent,
    /// The link was closed already: nothing to report.
    Closed,
    /// This write lost the link; the writer reports the reason with `on_lost`.
    Lost(String),
}

type OnLine = Box<dyn Fn(&str) + Send + Sync>;
type OnLines = Box<dyn Fn(&[String]) + Send + Sync>;

struct Inner {
    transport: Mutex<Option<Arc<dyn Transport>>>,
    alive: AtomicBool,
    write_lock: Mutex<()>,
    lost_lock: Mutex<()>,
    last_rx: Mutex<Instant>,
    on_lines: OnLines,
    on_lost: OnLine,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// The link to a board. `on_lines` (the whole lines of one read, together) and `on_lost` are called from the
/// reader thread.
#[derive(Clone)]
pub struct Link(Arc<Inner>);

impl Link {
    /// A link that is not open yet.
    pub fn new(on_lines: impl Fn(&[String]) + Send + Sync + 'static, on_lost: impl Fn(&str) + Send + Sync + 'static) -> Self {
        Self(Arc::new(Inner {
            transport: Mutex::new(None),
            alive: AtomicBool::new(false),
            write_lock: Mutex::new(()),
            lost_lock: Mutex::new(()),
            last_rx: Mutex::new(Instant::now()),
            on_lines: Box::new(on_lines),
            on_lost: Box::new(on_lost),
            thread: Mutex::new(None),
        }))
    }

    /// Whether bytes can go both ways.
    pub fn is_open(&self) -> bool {
        self.0.alive.load(Ordering::SeqCst)
    }

    /// When a byte last came.
    pub fn last_rx(&self) -> Instant {
        *self.0.last_rx.lock()
    }

    /// The transport, for tests that look at the simulated board.
    pub fn transport(&self) -> Option<Arc<dyn Transport>> {
        self.0.transport.lock().clone()
    }

    /// Opens a port with its reset lines held, and starts reading.
    ///
    /// # Errors
    ///
    /// With the reason, when it cannot be opened.
    pub fn open(&self, url: &str, baudrate: u32) -> Result<(), TransportError> {
        let transport = open_transport(url, baudrate, true)?;
        *self.0.transport.lock() = Some(Arc::clone(&transport));
        *self.0.last_rx.lock() = Instant::now();
        self.0.alive.store(true, Ordering::SeqCst);
        let inner = Arc::clone(&self.0);
        let thread = std::thread::Builder::new()
            .name("plotter-reader".to_owned())
            .spawn(move || read_loop(&inner, &transport))
            .map_err(|e| TransportError { message: e.to_string(), code: None })?;
        *self.0.thread.lock() = Some(thread);
        Ok(())
    }

    /// Stops reading and closes the port; waits up to 2 s for the reader.
    pub fn close(&self) {
        self.0.alive.store(false, Ordering::SeqCst);
        let thread = self.0.thread.lock().take();
        if let Some(thread) = thread
            && thread.thread().id() != std::thread::current().id()
        {
            let deadline = Instant::now() + Duration::from_secs(2);
            while !thread.is_finished() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            if thread.is_finished() {
                let _ = thread.join();
            }
        }
        if let Some(transport) = self.0.transport.lock().take() {
            transport.close();
        }
    }

    /// Writes, one writer at a time.
    pub fn write(&self, data: &[u8]) -> Written {
        let Some(transport) = self.transport().filter(|_| self.is_open()) else { return Written::Closed };
        let result = {
            let _one = self.0.write_lock.lock();
            transport.write(data)
        };
        match result {
            Ok(()) => Written::Sent,
            Err(e) => self.lose(&format!("write failed: {e}")),
        }
    }

    /// Real-time bytes, which do not wait long for a write that hangs.
    pub fn write_now(&self, data: &[u8]) -> Written {
        let Some(transport) = self.transport().filter(|_| self.is_open()) else { return Written::Closed };
        let _mine = self.0.write_lock.try_lock_for(Duration::from_millis(50));
        match transport.write(data) {
            Ok(()) => Written::Sent,
            Err(e) => self.lose(&format!("write failed: {e}")),
        }
    }

    /// Gives up a write that hangs and drops what it has not sent.
    pub fn unblock(&self) {
        if let Some(transport) = self.transport() {
            transport.unblock();
        }
    }

    /// The link is gone: closed once, by whoever noticed first.
    fn lose(&self, reason: &str) -> Written {
        {
            let _one = self.0.lost_lock.lock();
            if !self.is_open() {
                return Written::Closed;
            }
            self.0.alive.store(false, Ordering::SeqCst);
        }
        if let Some(transport) = self.transport() {
            transport.close();
        }
        Written::Lost(reason.to_owned())
    }

    /// Tells the owner that the link is gone.
    pub fn report_lost(&self, reason: &str) {
        (self.0.on_lost)(reason);
    }
}

fn read_loop(inner: &Arc<Inner>, transport: &Arc<dyn Transport>) {
    let link = Link(Arc::clone(inner));
    let mut pending: Vec<u8> = Vec::new();
    while link.is_open() {
        let data = match transport.read() {
            Ok(data) => data,
            Err(e) => {
                if let Written::Lost(reason) = link.lose(&format!("read failed: {e}")) {
                    link.report_lost(&reason);
                }
                return;
            }
        };
        if data.is_empty() {
            continue;
        }
        *inner.last_rx.lock() = Instant::now();
        pending.extend(data.iter().map(|&b| if b == b'\r' { b'\n' } else { b }));
        let mut lines = Vec::new();
        while let Some(end) = pending.iter().position(|&b| b == b'\n') {
            let raw: Vec<u8> = pending.drain(..=end).collect();
            let text = String::from_utf8_lossy(&raw[..raw.len() - 1]);
            let line = text.trim_matches(is_space);
            if !line.is_empty() {
                lines.push(line.to_owned());
            }
        }
        // together: with threads that truly run side by side, a sender must not slip a line in between an "ok"
        // and the error after it (Python's lock on the interpreter has the same effect)
        if !lines.is_empty() {
            (inner.on_lines)(&lines);
        }
        if pending.len() > MAX_LINE {
            pending.clear();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_come_whole_and_a_closed_link_writes_nothing() {
        let (tx, lines) = std::sync::mpsc::channel::<String>();
        let tx = Mutex::new(tx);
        let link = Link::new(move |lines| lines.iter().for_each(|l| drop(tx.lock().send(l.clone()))), |_| {});
        link.open("mock", 115_200).expect("opened");
        assert_eq!(link.write(b"$I\n"), Written::Sent);
        let said: Vec<String> = (0..3).filter_map(|_| lines.recv_timeout(Duration::from_secs(2)).ok()).collect();
        assert_eq!(said, ["[VER:1.3a.20221114:]", "[OPT:MPHB]", "ok"]);
        link.close();
        assert_eq!(link.write(b"?"), Written::Closed);
    }
}
