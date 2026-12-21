//! Lets the motors go when the program is gone without having done it: it fell, was ended from outside, or the system
//! closed it. The board would hold them until somebody notices.
//!
//! The guardian is the same program, started a second time with [`ROLE`]. It waits at a pipe whose other end only the
//! first one has: the system closes that end however the program ends. Nothing moves then, as on disconnecting. When the
//! computer itself is switched off both end, and nobody is left to do it.

use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use crate::grbl::Grbl;

/// The first argument of the program that is to stand by; [`stand_by`] takes the ones after it.
pub const ROLE: &str = "--let-go";

/// The port may be taken for a moment after its program ended.
const PATIENCE: Duration = Duration::from_secs(6);

/// A program that waits for the end of this one. Dropped, it goes on waiting; only [`Guardian::dismiss`] ends it.
#[derive(Debug)]
pub struct Guardian(Child);

impl Guardian {
    /// Starts `program` as the guardian of the plotter at `port`; `idle_delay` is the `$1` it gives back. None when the
    /// system does not start it: the plotter works without one.
    pub fn begin(program: &Path, port: &str, baudrate: u32, idle_delay: i64) -> Option<Self> {
        let mut command = Command::new(program);
        command.args([ROLE, port, &baudrate.to_string(), &idle_delay.to_string()]);
        command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        apart(&mut command);
        command.spawn().ok().map(Self)
    }

    /// The motors are let go, or nobody holds them any more.
    pub fn dismiss(mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// What ends the program from a terminal is not for its guardian.
#[cfg(unix)]
fn apart(command: &mut Command) {
    std::os::unix::process::CommandExt::process_group(command, 0);
}

/// Without a console of its own.
#[cfg(windows)]
fn apart(command: &mut Command) {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
}

/// The guardian's own work: waits until the other end of its standard input is closed, then lets the motors go. `args`
/// are the port, its baud rate and the `$1` to give back. Returns the exit code.
#[must_use]
pub fn stand_by(args: &[String]) -> i32 {
    let [port, baudrate, idle_delay] = args else { return 2 };
    let (Ok(baudrate), Ok(idle_delay)) = (baudrate.parse(), idle_delay.parse::<u8>()) else { return 2 };
    let _ = std::io::stdin().read_to_end(&mut Vec::new());
    let deadline = Instant::now() + PATIENCE;
    loop {
        std::thread::sleep(Duration::from_millis(300));
        if let_go(port, baudrate, idle_delay) {
            return 0;
        }
        if Instant::now() > deadline {
            return 1;
        }
    }
}

fn let_go(port: &str, baudrate: u32, idle_delay: u8) -> bool {
    let board = Grbl::new(100);
    let done = board.connect(port, baudrate).is_ok() && board.power_down(&format!("$1={idle_delay}")).is_ok();
    board.close();
    done
}
