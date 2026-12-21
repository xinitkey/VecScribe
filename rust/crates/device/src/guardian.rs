//! Leaves the plotter in order when the program is gone without having done it: it fell, was ended from outside, or the
//! system closed it. The board would hold the motors until somebody notices, with the pen on the paper if a sheet was
//! being written.
//!
//! The guardian is the same program, started a second time with [`ROLE`]. It waits at a pipe whose other end only the
//! first one has: the system closes that end however the program ends. Until then the program tells it through the pipe
//! what would have to be done now ([`Orders`]). It does what a bridge does for a client that vanished: the board writes
//! what it was told already, then the pen goes up where it is. When the computer itself is switched off both programs
//! end, and nobody is left to do it.

use std::io::{BufRead, Write as _};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::grbl::{ControllerError, Grbl};

/// The first argument of the program that is to stand by; [`stand_by`] takes the ones after it.
pub const ROLE: &str = "--let-go";

/// The port may be taken for a moment after its program ended. Not for long: whoever took it since looks after it.
const PATIENCE: Duration = Duration::from_secs(10);
/// A bridge is taken for as long as it brings the plotter to rest itself.
const BRIDGE_PATIENCE: Duration = Duration::from_secs(75);
/// What the board has in its memory are a few long lines at the most.
const REST_PATIENCE: Duration = Duration::from_secs(300);
/// One line, as anywhere.
const LINE_PATIENCE: Duration = Duration::from_secs(30);
/// The offsets a height counts from.
const OFFSETS: [&str; 2] = ["G54", "G92"];

/// How the pen is lifted.
#[derive(Debug, Clone, PartialEq)]
pub struct Lift {
    /// The lines that do it.
    pub lines: Vec<String>,
    /// `G54` and `G92` as they were then: with others the same lines go to another height, so they are not sent.
    offsets: Value,
}

impl Lift {
    /// By these lines, on the board as it is set now; none when it did not tell its offsets.
    #[must_use]
    pub fn new(lines: Vec<String>, board: &Grbl) -> Option<Self> {
        let offsets = offsets(board)?;
        (!lines.is_empty()).then_some(Self { lines, offsets })
    }
}

fn offsets(board: &Grbl) -> Option<Value> {
    let known = board.info().offsets;
    OFFSETS.iter().map(|o| known.get(*o).map(|v| json!(v))).collect()
}

/// What is to be done if the program vanishes now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Orders {
    /// While a job runs.
    pub lift: Option<Lift>,
    /// The `$1` that lets the motors go, while the program holds them.
    pub idle_delay: Option<i64>,
}

impl Orders {
    /// Nobody has to stand by.
    #[must_use]
    pub fn nothing(&self) -> bool {
        *self == Self::default()
    }

    fn line(&self) -> String {
        let lift = self.lift.as_ref().map(|l| json!({ "lines": l.lines, "offsets": l.offsets }));
        json!({ "lift": lift, "idle_delay": self.idle_delay }).to_string() + "\n"
    }

    fn read(line: &str) -> Option<Self> {
        let said: Value = serde_json::from_str(line).ok()?;
        let lift = &said["lift"];
        let lines = lift["lines"].as_array().map(|l| l.iter().filter_map(|t| t.as_str().map(str::to_owned)).collect());
        Some(Self {
            lift: lines.map(|lines| Lift { lines, offsets: lift["offsets"].clone() }),
            idle_delay: said["idle_delay"].as_i64().filter(|d| (0..255).contains(d)),
        })
    }
}

/// A program that waits for the end of this one. Dropped, it does what it was told last; [`Guardian::dismiss`] ends it.
#[derive(Debug)]
pub struct Guardian(Child);

impl Guardian {
    /// Starts `program` as the guardian of the plotter at `port`. None when the system does not start it: the plotter
    /// works without one.
    #[must_use]
    pub fn begin(program: &Path, port: &str, baudrate: u32) -> Option<Self> {
        let mut command = Command::new(program);
        command.args([ROLE, port, &baudrate.to_string()]);
        command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        apart(&mut command);
        command.spawn().ok().map(Self)
    }

    /// These orders instead of the ones before. False when it is not there any more.
    #[must_use]
    pub fn tell(&mut self, orders: &Orders) -> bool {
        self.0.stdin.as_mut().is_some_and(|pipe| pipe.write_all(orders.line().as_bytes()).is_ok())
    }

    /// There is nothing to be done any more.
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

/// The guardian's own work: listens until the other end of its standard input is closed, then does what it was told
/// last. `args` are the port and its baud rate. Returns the exit code.
#[must_use]
pub fn stand_by(args: &[String]) -> i32 {
    let [port, baudrate] = args else { return 2 };
    let Ok(baudrate) = baudrate.parse() else { return 2 };
    let orders = last_orders(std::io::stdin().lock());
    if orders.nothing() || carry_out(port, baudrate, &orders).is_ok() { 0 } else { 1 }
}

/// A line that broke off with the program does not count.
fn last_orders(mut pipe: impl BufRead) -> Orders {
    let (mut orders, mut line) = (Orders::default(), String::new());
    while pipe.read_line(&mut line).is_ok_and(|n| n > 0) {
        if let Some(told) = Orders::read(&line).filter(|_| line.ends_with('\n')) {
            orders = told;
        }
        line.clear();
    }
    orders
}

fn carry_out(port: &str, baudrate: u32, orders: &Orders) -> Result<(), ControllerError> {
    let board = Grbl::new(100);
    let began = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(300));
        match board.take_over(port, baudrate, REST_PATIENCE) {
            Ok(()) => break,
            Err(e) => {
                let patience = if e.code == Some("bridge_busy") { BRIDGE_PATIENCE } else { PATIENCE };
                if began.elapsed() > patience {
                    return Err(e);
                }
            }
        }
    }
    // the motors are let go also when the pen cannot be lifted
    let lifted = orders.lift.as_ref().map_or(Ok(()), |lift| raise(&board, lift));
    let let_go = orders.idle_delay.map_or(Ok(()), |delay| board.power_down(&format!("$1={delay}")));
    board.close();
    lifted.and(let_go)
}

/// Not on a board that restarted since: it forgot the height.
fn raise(board: &Grbl, lift: &Lift) -> Result<(), ControllerError> {
    if board.status().state != "Idle" || board.info().reset_count > 0 {
        return Ok(());
    }
    board.run("$#", LINE_PATIENCE)?;
    if offsets(board).as_ref() != Some(&lift.offsets) {
        return Ok(());
    }
    for line in &lift.lines {
        // A reset can arrive while reading offsets or between the setup and Z commands.
        if board.info().reset_count > 0 {
            return Ok(());
        }
        board.run(line, LINE_PATIENCE)?;
    }
    if !board.wait_idle(LINE_PATIENCE) || board.info().reset_count > 0 {
        return Err(ControllerError { message: "the plotter did not confirm the pen lift".into(), code: None });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_whole_line_is_what_counts() {
        let lift = Lift { lines: vec!["G90".into(), "G1Z0F500".into()], offsets: json!([[1.5, 0.0, 0.0], [0.0, 0.0, -2.125]]) };
        let writing = Orders { lift: Some(lift), idle_delay: Some(25) };
        let resting = Orders { lift: None, idle_delay: Some(25) };
        let told = |lines: &[String]| last_orders(lines.concat().as_bytes());
        assert_eq!(told(&[resting.line(), writing.line()]), writing);
        assert_eq!(told(&[writing.line(), resting.line()]), resting);
        let mut broken = resting.line();
        broken.truncate(12);
        assert_eq!(told(&[writing.line(), broken]), writing);
        assert!(told(&[]).nothing() && told(&["what\n".to_owned()]).nothing());
        assert!(told(&[writing.line(), Orders::default().line()]).nothing());
    }
}
