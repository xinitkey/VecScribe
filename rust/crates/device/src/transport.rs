//! Byte transports: `device/transport.py`. A serial port, a serial port over TCP (the bridge), and the simulated
//! board: `COM3` or `/dev/...`, `socket://host:port`, `demo` (in slow motion), `mock` (instant).

use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

use crate::simulator::Simulator;

/// How long a read waits for the first byte.
pub const READ_TIMEOUT: Duration = Duration::from_millis(100);
/// A write that takes longer has failed.
pub const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// Why a link could not be opened; `code` is set for the common reasons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportError {
    /// In English.
    pub message: String,
    /// `port_busy`, `port_missing`, or none.
    pub code: Option<&'static str>,
}

impl std::fmt::Display for TransportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for TransportError {}

/// Bytes to and from a board.
pub trait Transport: Send + Sync {
    /// What has come, waiting at most [`READ_TIMEOUT`] for the first byte; nothing when nothing came.
    ///
    /// # Errors
    ///
    /// When the link is gone.
    fn read(&self) -> io::Result<Vec<u8>>;

    /// All of `data`.
    ///
    /// # Errors
    ///
    /// When the link is gone, or a write takes longer than [`WRITE_TIMEOUT`].
    fn write(&self, data: &[u8]) -> io::Result<()>;

    /// Gives up a write that hangs and drops what it has not sent, as far as the driver can.
    fn unblock(&self) {}

    /// No more bytes either way.
    fn close(&self);

    /// The simulated board, when it is one.
    fn board(&self) -> Option<&Board> {
        None
    }
}

/// A serial port that gives bytes as soon as they arrive.
struct Serial {
    port: serial2::SerialPort,
    /// Keeps other programs out; Windows does it by itself.
    #[cfg(unix)]
    ours: std::fs::File,
}

/// Marks an open port as taken, as pyserial does with `exclusive`; without it macOS and Linux let two programs talk to
/// one plotter at once.
#[cfg(unix)]
fn take(port: &impl std::os::fd::AsFd) -> io::Result<std::fs::File> {
    let port = std::fs::File::from(port.as_fd().try_clone_to_owned()?);
    match port.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => Err(io::Error::new(io::ErrorKind::PermissionDenied, "another program uses it")),
        // a system that cannot mark it lets everybody in, as before
        Ok(()) | Err(std::fs::TryLockError::Error(_)) => Ok(port),
    }
}

impl Transport for Serial {
    fn read(&self) -> io::Result<Vec<u8>> {
        let mut buf = vec![0; 4096];
        match self.port.read(&mut buf) {
            Ok(n) => {
                buf.truncate(n);
                Ok(buf)
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn write(&self, data: &[u8]) -> io::Result<()> {
        self.port.write_all(data)
    }

    fn unblock(&self) {
        let _ = self.port.discard_output_buffer(); // whatever this driver cannot do
    }

    fn close(&self) {
        // a thread that still reads may keep it open for a moment
        #[cfg(unix)]
        let _ = self.ours.unlock();
    }
}

/// A raw TCP stream, as served by the bridge or any serial-to-TCP tool.
struct Tcp {
    stream: TcpStream,
    open: AtomicBool,
}

impl Transport for Tcp {
    fn read(&self) -> io::Result<Vec<u8>> {
        let mut buf = vec![0; 4096];
        match (&self.stream).read(&mut buf) {
            Ok(0) => Err(io::Error::new(io::ErrorKind::ConnectionAborted, "the bridge closed the connection")),
            Ok(n) => {
                buf.truncate(n);
                Ok(buf)
            }
            Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => Ok(Vec::new()),
            Err(e) => Err(e),
        }
    }

    fn write(&self, data: &[u8]) -> io::Result<()> {
        (&self.stream).write_all(data)
    }

    fn close(&self) {
        if self.open.swap(false, Ordering::SeqCst) {
            let _ = self.stream.shutdown(Shutdown::Both);
        }
    }
}

/// The simulated board behind a port: reading waits a little for its answers, as a port would.
pub struct Board {
    board: Mutex<Simulator>,
    wake: Condvar,
}

impl Board {
    /// `speed`: none runs motion instantly; N runs it N times faster than real time.
    pub fn new(speed: Option<f64>) -> Self {
        let start = Instant::now();
        Self { board: Mutex::new(Simulator::new(speed, Box::new(move || start.elapsed().as_secs_f64()))), wake: Condvar::new() }
    }

    /// The board itself, for tests that look inside it.
    pub fn board(&self) -> parking_lot::MutexGuard<'_, Simulator> {
        self.board.lock()
    }
}

impl Transport for Board {
    fn read(&self) -> io::Result<Vec<u8>> {
        let mut board = self.board.lock();
        let out = board.read(4096);
        if out.is_empty() {
            // wake on new input; with simulated time, also to advance it
            let wait = if board.speed.is_some() { Duration::from_millis(5) } else { Duration::from_millis(50) };
            self.wake.wait_for(&mut board, wait);
        }
        Ok(out)
    }

    fn write(&self, data: &[u8]) -> io::Result<()> {
        self.board.lock().write(data);
        self.wake.notify_all();
        Ok(())
    }

    fn close(&self) {}

    fn board(&self) -> Option<&Board> {
        Some(self)
    }
}

/// Whether a port name is a serial port over TCP.
#[must_use]
pub fn is_network_url(port: &str) -> bool {
    let low = port.to_lowercase();
    low.starts_with("socket://") || low.starts_with("tcp://")
}

/// Whether a port name is the simulated board.
#[must_use]
pub fn is_simulator(port: &str) -> bool {
    matches!(port.to_lowercase().as_str(), "mock" | "demo")
}

/// The host and port of `socket://host:port`.
///
/// # Errors
///
/// When either is missing.
pub fn parse_tcp_url(url: &str) -> Result<(String, u16), TransportError> {
    let bad = |why: &str| TransportError { message: format!("bad address {url:?}: {why}"), code: None };
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let rest = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let rest = rest.rsplit_once('@').map_or(rest, |(_, r)| r);
    let (host, port) = rest.rsplit_once(':').ok_or_else(|| bad("expected socket://host:port"))?;
    let host = host.trim_start_matches('[').trim_end_matches(']');
    let port: u16 = port.parse().map_err(|_| bad("Port could not be cast to integer value"))?;
    if host.is_empty() || port == 0 {
        return Err(bad("expected socket://host:port"));
    }
    Ok((host.to_lowercase(), port))
}

fn serial_reason(e: &io::Error) -> Option<&'static str> {
    match e.kind() {
        io::ErrorKind::PermissionDenied => Some("port_busy"),
        io::ErrorKind::NotFound => Some("port_missing"),
        _ if e.raw_os_error() == Some(16) => Some("port_busy"), // EBUSY
        _ => None,
    }
}

/// A port without reset lines (a virtual one, some of Bluetooth) is used without them, as pyserial does: `EINVAL` and
/// `ENOTTY` say so, and Windows is not asked how it went.
fn if_it_has_them(done: io::Result<()>) -> io::Result<()> {
    done.or_else(|e| if cfg!(windows) || matches!(e.raw_os_error(), Some(22 | 25)) { Ok(()) } else { Err(e) })
}

/// Opens any supported port name. `hold_reset_lines`: DTR and RTS drive the reset and boot pins of an ESP32; raising
/// them would restart the board and lose the machine zero.
///
/// # Errors
///
/// With the reason, when it cannot be opened.
pub fn open_transport(port: &str, baudrate: u32, hold_reset_lines: bool) -> Result<Arc<dyn Transport>, TransportError> {
    if is_simulator(port) {
        return Ok(Arc::new(Board::new(if port.eq_ignore_ascii_case("demo") { Some(10.0) } else { None })));
    }
    let failed = |e: &io::Error, code| TransportError { message: format!("cannot open {port}: {e}"), code };
    if is_network_url(port) {
        let (host, number) = parse_tcp_url(port)?;
        let address = (host.as_str(), number).to_socket_addrs().map_err(|e| failed(&e, None))?.next();
        let address = address.ok_or_else(|| failed(&io::Error::new(io::ErrorKind::NotFound, "no address"), None))?;
        let stream = TcpStream::connect_timeout(&address, WRITE_TIMEOUT).map_err(|e| failed(&e, None))?;
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(Some(READ_TIMEOUT)).map_err(|e| failed(&e, None))?;
        stream.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(|e| failed(&e, None))?;
        return Ok(Arc::new(Tcp { stream, open: AtomicBool::new(true) }));
    }
    #[cfg(windows)]
    let mut serial = serial2::SerialPort::open(port, baudrate).map_err(|e| failed(&e, serial_reason(&e)))?;
    #[cfg(unix)]
    let (mut serial, ours) = {
        use serial2::IntoSettings;
        use std::os::unix::fs::OpenOptionsExt as _;
        // SerialPort::open sets the baud rate immediately. Lock the descriptor first,
        // so even a failed second connection cannot change a running plotter.
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK)
            .open(port)
            .map_err(|e| failed(&e, serial_reason(&e)))?;
        let ours = take(&file).map_err(|e| failed(&e, serial_reason(&e)))?;
        let mut serial = serial2::SerialPort::from(std::os::fd::OwnedFd::from(file));
        let mut settings = serial.get_configuration().map_err(|e| failed(&e, serial_reason(&e)))?;
        baudrate.apply_to_settings(&mut settings).map_err(|e| failed(&e, None))?;
        serial.set_configuration(&settings).map_err(|e| failed(&e, serial_reason(&e)))?;
        (serial, ours)
    };
    serial.set_read_timeout(READ_TIMEOUT).map_err(|e| failed(&e, None))?;
    serial.set_write_timeout(WRITE_TIMEOUT).map_err(|e| failed(&e, None))?;
    if hold_reset_lines {
        // Some drivers assert both on open. Releasing DTR first would leave
        // RTS alone asserted, the reset sequence on ESP32 auto-reset boards.
        if_it_has_them(serial.set_rts(false)).map_err(|e| failed(&e, None))?;
        if_it_has_them(serial.set_dtr(false)).map_err(|e| failed(&e, None))?;
    }
    Ok(Arc::new(Serial {
        port: serial,
        #[cfg(unix)]
        ours,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn port_names_are_told_apart() {
        assert!(is_simulator("Demo") && is_simulator("mock") && !is_simulator("COM3"));
        assert!(is_network_url("socket://pi.local:2323") && !is_network_url("/dev/ttyUSB0"));
        assert_eq!(parse_tcp_url("socket://Pi.local:2323"), Ok(("pi.local".to_owned(), 2323)));
        assert!(parse_tcp_url("socket://pi.local").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_port_without_reset_lines_is_used_without_them() {
        let said = |code| if_it_has_them(Err(io::Error::from_raw_os_error(code)));
        assert!(if_it_has_them(Ok(())).is_ok() && said(25).is_ok() && said(22).is_ok());
        assert!(said(5).is_err(), "a port that is gone is not used");
    }

    #[cfg(unix)]
    #[test]
    fn a_port_belongs_to_one_program_until_it_is_closed() {
        let path = std::env::temp_dir().join(format!("vecscribe-port-{}", std::process::id()));
        std::fs::write(&path, "").expect("a file in place of a port");
        let open = || std::fs::File::open(&path).expect("opened");
        let (first, second) = (open(), open());
        let ours = take(&first).expect("free");
        let refused = take(&second).expect_err("taken");
        assert_eq!(serial_reason(&refused), Some("port_busy"));
        // Even reading the serial settings would fail on this plain file. A busy
        // port must be refused before attempting to configure the baud rate.
        let name = path.to_str().expect("test path");
        assert!(matches!(open_transport(name, 115_200, false), Err(e) if e.code == Some("port_busy")));
        ours.unlock().expect("given back");
        assert!(take(&second).is_ok());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn the_board_answers_through_its_port() {
        let port = open_transport("mock", 115_200, true).expect("opened");
        port.write(b"$I\n").expect("written");
        let mut said = Vec::new();
        for _ in 0..5 {
            said.extend(port.read().expect("read"));
        }
        assert_eq!(String::from_utf8_lossy(&said), "[VER:1.3a.20221114:]\r\n[OPT:MPHB]\r\nok\r\n");
    }

    #[test]
    fn a_missing_port_says_so() {
        let e = open_transport("/dev/no-such-port-here", 115_200, true).err().expect("refused");
        assert_eq!(e.code, Some("port_missing"), "{e}");
    }
}
