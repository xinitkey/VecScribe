//! The buffering serial-to-TCP bridge of `bridge.py`, for a plotter reached over a network.
//!
//! It runs on the computer the plotter is plugged into. A plain bridge is too slow for streaming: the controller's
//! buffer holds 127 bytes, so over a 200 ms link the planner runs dry between refills and the pen stops mid-stroke.
//! This bridge keeps its own queue next to the plotter and feeds it without network delay; `ok` replies pass through
//! unchanged, so any client that speaks raw Grbl works as before.
//!
//! VecScribe also uses lines that are comments for Grbl:
//! - `;vecscribe:hello` → `[VECSCRIBE:bridge v=1 rx=<bytes>]` and `ok`;
//! - `;vecscribe:safe=<a>|<b>` → `ok`; the lines to run if the client disappears;
//! - `;vecscribe:flush` → the queued lines are dropped, then `[VECSCRIBE:flushed]`.
//!
//! After an error, an alarm or a reset the queue is dropped and stays closed until the client flushes, so nothing
//! runs on top of a failed line.

use std::collections::VecDeque;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

use crate::awake::KeepAwake;
use crate::transport::Transport;

/// What the client may have unacknowledged.
pub const QUEUE_BYTES: usize = 8192;
/// What the controller may have unacknowledged.
pub const CONTROLLER_BYTES: usize = 120;
/// A VecScribe client polls twice a second; silence this long means it is gone.
pub const CLIENT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the lines of a client that left may still run before the next one is let in.
const DRAIN_LIMIT: Duration = Duration::from_secs(60);
const REALTIME: &[u8] = b"?!~\x18";
const OURS: &[u8] = b";vecscribe:";

/// What one step of the relay sends on: to the controller, and to the client.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Out {
    /// For the controller, in order.
    pub serial: Vec<u8>,
    /// For the client, in order.
    pub client: Vec<u8>,
}

/// The protocol, apart from sockets and serial ports: `LineRelay`.
#[derive(Debug, Default)]
pub struct Relay {
    partial: Vec<u8>,
    serial_line: Vec<u8>,
    queue: VecDeque<Vec<u8>>,
    in_flight: VecDeque<usize>,
    safe: Vec<Vec<u8>>,
    /// Lines ran since the client connected.
    used: bool,
    /// Lines are dropped until the client flushes.
    halted: bool,
    /// Replies due before `flushed`.
    flush_after: Option<usize>,
    /// The replies belong to a client that left.
    discarding: bool,
    /// The client introduced itself.
    smart: bool,
    out: Out,
}

impl Relay {
    /// Whether the client said `hello`: then a silence means it is gone.
    pub fn smart(&self) -> bool {
        self.smart
    }

    // -- the client's side ---------------------------------------------------- //

    /// A new client: what the last one queued or asked for is forgotten; what the controller still runs is not.
    pub fn client_connected(&mut self) {
        self.partial.clear();
        self.queue.clear();
        self.safe.clear();
        (self.used, self.halted, self.smart, self.discarding) = (false, false, false, false);
        self.flush_after = None;
    }

    /// Bytes from the client: real-time bytes go on at once, lines are queued, our own lines are answered.
    pub fn on_client_data(&mut self, data: &[u8]) -> Out {
        for &byte in data {
            if REALTIME.contains(&byte) {
                self.realtime(byte);
            } else if matches!(byte, b'\r' | b'\n') {
                // as Grbl: CRLF ends two lines
                let line = std::mem::take(&mut self.partial);
                self.client_line(line);
            } else {
                self.partial.push(byte);
            }
        }
        self.feed();
        std::mem::take(&mut self.out)
    }

    fn realtime(&mut self, byte: u8) {
        if byte == 0x18 {
            self.queue.clear();
            self.in_flight.clear();
            self.partial.clear();
            // an emergency stop: nothing may move on its own
            self.safe.clear();
        }
        self.out.serial.push(byte);
    }

    fn client_line(&mut self, mut line: Vec<u8>) {
        let text = line.trim_ascii();
        if let Some(command) = text.strip_prefix(OURS) {
            return self.control(command);
        }
        if self.halted {
            return;
        }
        self.used = self.used || !text.is_empty();
        line.push(b'\n');
        self.queue.push_back(line);
    }

    fn control(&mut self, command: &[u8]) {
        if command == b"hello" {
            self.smart = true;
            self.out.client.extend_from_slice(format!("[VECSCRIBE:bridge v=1 rx={QUEUE_BYTES}]\r\nok\r\n").as_bytes());
        } else if let Some(safe) = command.strip_prefix(b"safe=") {
            self.safe = safe.split(|&b| b == b'|').filter(|part| !part.is_empty()).map(|part| [part, b"\n"].concat()).collect();
            self.out.client.extend_from_slice(b"ok\r\n");
        } else if command == b"flush" {
            self.queue.clear();
            self.halted = false;
            self.flush_after = Some(self.in_flight.len());
            self.finish_flush();
        }
    }

    fn finish_flush(&mut self) {
        if self.flush_after == Some(0) {
            self.flush_after = None;
            self.out.client.extend_from_slice(b"[VECSCRIBE:flushed]\r\n");
        }
    }

    /// The queue dropped and the plotter made safe; true when it had lines to run.
    pub fn client_lost(&mut self) -> (bool, Out) {
        let waiting = !self.queue.is_empty() || !self.in_flight.is_empty();
        self.queue.clear();
        self.partial.clear();
        self.discarding = true;
        self.flush_after = None;
        if self.safe.is_empty() || !self.used {
            return (false, std::mem::take(&mut self.out));
        }
        // a held controller would never reach the safe lines
        self.out.serial.push(b'~');
        self.halted = false;
        self.queue.extend(self.safe.iter().cloned());
        self.feed();
        (waiting, std::mem::take(&mut self.out))
    }

    /// Nothing waits and nothing runs.
    pub fn idle(&self) -> bool {
        self.queue.is_empty() && self.in_flight.is_empty()
    }

    // -- the controller's side ------------------------------------------------ //

    /// Bytes from the controller: its replies make room for queued lines and go on to the client.
    pub fn on_serial_data(&mut self, data: &[u8]) -> Out {
        self.serial_line.extend_from_slice(data);
        while let Some(cut) = self.serial_line.iter().position(|&b| b == b'\n') {
            let line: Vec<u8> = self.serial_line.drain(..=cut).collect();
            self.controller_line(&line);
        }
        self.feed();
        std::mem::take(&mut self.out)
    }

    fn controller_line(&mut self, line: &[u8]) {
        let text = line.trim_ascii().to_ascii_lowercase();
        if text.starts_with(b"ok") || text.starts_with(b"error") {
            self.in_flight.pop_front();
            if let Some(due) = self.flush_after.as_mut().filter(|due| **due > 0) {
                *due -= 1;
            }
            if text.starts_with(b"error") {
                self.halt();
            }
        } else if text.starts_with(b"alarm") || text.starts_with(b"grbl ") {
            self.halt();
            if text.starts_with(b"grbl ") {
                // a reset: what was sent is gone
                self.in_flight.clear();
                self.flush_after = self.flush_after.map(|_| 0);
            }
        }
        if !self.discarding {
            self.out.client.extend_from_slice(line);
        }
        self.finish_flush();
    }

    fn halt(&mut self) {
        self.queue.clear();
        if self.smart && !self.discarding {
            self.halted = true;
        }
    }

    fn feed(&mut self) {
        while let Some(line) = self.queue.front() {
            let used: usize = self.in_flight.iter().sum();
            if !self.in_flight.is_empty() && used + line.len() > CONTROLLER_BYTES {
                return;
            }
            let line = self.queue.pop_front().expect("a line in front");
            self.in_flight.push_back(line.len());
            self.out.serial.extend_from_slice(&line);
        }
    }
}

/// One serial port, one client at a time: `BridgeServer`.
pub struct Bridge {
    wire: Arc<dyn Transport>,
    relay: Mutex<Relay>,
    client: Mutex<Option<TcpStream>>,
    one: Mutex<()>,
    say: Box<dyn Fn(&str) + Send + Sync>,
}

impl Bridge {
    /// In front of `wire`; `say` is told what happens, for a log.
    pub fn new(wire: Arc<dyn Transport>, say: impl Fn(&str) + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            wire,
            relay: Mutex::new(Relay::default()),
            client: Mutex::new(None),
            one: Mutex::new(()),
            say: Box::new(say),
        })
    }

    /// A step of the relay, and what it sends, in one piece: the replies of two threads never cross.
    fn step(&self, step: impl FnOnce(&mut Relay) -> Out) {
        let mut relay = self.relay.lock();
        let out = step(&mut relay);
        if !out.serial.is_empty() {
            // a port that is gone is noticed by the reading side
            let _ = self.wire.write(&out.serial);
        }
        if !out.client.is_empty()
            && let Some(client) = self.client.lock().as_ref()
        {
            // a client that is gone is noticed by its reading side
            let _ = (&*client).write_all(&out.client);
        }
    }

    /// Hands what the controller says to the relay until the port is gone.
    ///
    /// # Errors
    ///
    /// Always, with why the port was lost; the bridge cannot go on without it.
    pub fn run_serial(&self) -> io::Error {
        loop {
            match self.wire.read() {
                Ok(data) if data.is_empty() => {}
                Ok(data) => self.step(|relay| relay.on_serial_data(&data)),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return e,
            }
        }
    }

    /// Takes clients, one at a time, until the listener fails.
    ///
    /// # Errors
    ///
    /// When no more clients can be taken.
    pub fn run_clients(self: &Arc<Self>, listener: &TcpListener) -> io::Error {
        loop {
            match listener.accept() {
                Ok((client, peer)) => {
                    let bridge = Arc::clone(self);
                    std::thread::spawn(move || bridge.serve(client, peer));
                }
                // a client that gave up while being taken
                Err(e)
                    if matches!(e.kind(), ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset | ErrorKind::Interrupted) => {
                }
                Err(e) => return e,
            }
        }
    }

    fn serve(&self, client: TcpStream, peer: SocketAddr) {
        let Some(_only) = self.one.try_lock() else {
            (self.say)(&format!("refused {peer}, another client is connected"));
            let _ = (&client).write_all(b"[VECSCRIBE:busy]\r\n");
            return;
        };
        (self.say)(&format!("client {peer} connected"));
        let _ = client.set_nodelay(true);
        // as the socket of `bridge.py`: a second at most for either way
        let _ = client.set_read_timeout(Some(Duration::from_secs(1)));
        let _ = client.set_write_timeout(Some(Duration::from_secs(1)));
        self.relay.lock().client_connected();
        *self.client.lock() = client.try_clone().ok();
        {
            let _awake = KeepAwake::begin();
            self.read_client(&client);
        }
        *self.client.lock() = None;
        let _ = client.shutdown(Shutdown::Both);
        let mut acted = false;
        self.step(|relay| {
            let (had, out) = relay.client_lost();
            acted = had;
            out
        });
        if acted {
            (self.say)("client lost while drawing: queue dropped, pen raised");
        }
        let deadline = Instant::now() + DRAIN_LIMIT;
        while Instant::now() < deadline && !self.relay.lock().idle() {
            std::thread::sleep(Duration::from_millis(100));
        }
        (self.say)(&format!("client {peer} disconnected"));
    }

    fn read_client(&self, client: &TcpStream) {
        let mut buffer = [0u8; 4096];
        let mut last = Instant::now();
        loop {
            match (&*client).read(&mut buffer) {
                Ok(0) => return,
                Ok(n) => {
                    last = Instant::now();
                    self.step(|relay| relay.on_client_data(&buffer[..n]));
                }
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    if self.relay.lock().smart() && last.elapsed() > CLIENT_TIMEOUT {
                        (self.say)(&format!("no data from the client for {} s", CLIENT_TIMEOUT.as_secs()));
                        return;
                    }
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(_) => return,
            }
        }
    }
}

#[cfg(test)]
#[path = "bridge_tests.rs"]
mod tests;
