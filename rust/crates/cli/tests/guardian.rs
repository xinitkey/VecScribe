//! The motors are let go by the program that is left behind (`vecscribe_device::guardian`): the real program beside a
//! simulated board behind a network port.

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vecscribe_device::guardian::Guardian;
use vecscribe_device::plotter::{Command, Plotter};
use vecscribe_device::transport::{Board, Transport as _};
use vecscribe_machine::profile::ProfileStore;

const PROGRAM: &str = env!("CARGO_BIN_EXE_vecscribe-cli");

/// A board that takes one caller after another, and how many there were.
struct Served {
    board: Arc<Board>,
    callers: Arc<AtomicUsize>,
    url: String,
}

impl Served {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("socket://{}", listener.local_addr().expect("its address"));
        let (board, callers) = (Arc::new(Board::new(None)), Arc::new(AtomicUsize::new(0)));
        let (served, counted) = (Arc::clone(&board), Arc::clone(&callers));
        // a serial port belongs to one program at a time: whoever comes takes it from the one before
        let line: Arc<Mutex<Option<TcpStream>>> = Arc::default();
        let (answers, to) = (Arc::clone(&board), Arc::clone(&line));
        std::thread::spawn(move || {
            loop {
                let said = answers.read().expect("read");
                if let Some(caller) = to.lock().expect("whole").as_mut() {
                    let _ = caller.write_all(&said);
                }
            }
        });
        std::thread::spawn(move || {
            for caller in listener.incoming() {
                let mut from = caller.expect("a caller");
                if let Some(old) = line.lock().expect("whole").replace(from.try_clone().expect("its other half")) {
                    let _ = old.shutdown(std::net::Shutdown::Both);
                }
                counted.fetch_add(1, Ordering::SeqCst);
                let orders = Arc::clone(&served);
                std::thread::spawn(move || {
                    let mut heard = [0; 256];
                    while let Ok(n @ 1..) = from.read(&mut heard) {
                        orders.write(&heard[..n]).expect("written");
                    }
                });
            }
        });
        Self { board, callers, url }
    }

    fn motors_on(&self) -> bool {
        self.board.board().motors_on
    }

    /// A plotter of its own that holds the motors, as the window does.
    fn held(&self, home: &Path) -> Plotter {
        let plotter = Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json"))));
        plotter.leave_guard_to(PROGRAM.into());
        plotter.connect(&self.url, 115_200, true).expect("connected");
        plotter.command(Command::KeepMotorsOn).expect("held");
        plotter.command(Command::Jog { dx: 1.0, dy: 0.0, dz: 0.0 }).expect("moved");
        until(|| self.motors_on());
        plotter
    }
}

fn until(what: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !what() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(what());
}

fn home(name: &str) -> std::path::PathBuf {
    let home = std::env::temp_dir().join(format!("vecscribe-guardian-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    home
}

#[test]
fn the_motors_are_let_go_when_the_program_is_gone() {
    let (served, home) = (Served::new(), home("gone"));
    let plotter = served.held(&home);
    let before = served.callers.load(Ordering::SeqCst);
    // all that is left of a program that vanished: its ends of the pipes are closed, nothing was said to the board
    drop(plotter);
    until(|| !served.motors_on());
    assert_eq!(served.callers.load(Ordering::SeqCst), before + 1);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_guardian_that_was_dismissed_does_nothing() {
    let (served, home) = (Served::new(), home("dismissed"));
    let plotter = served.held(&home);
    let before = served.callers.load(Ordering::SeqCst);
    plotter.disconnect().expect("disconnected");
    assert!(!served.motors_on(), "the program let them go itself");
    drop(plotter);
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(served.callers.load(Ordering::SeqCst), before, "nobody else came");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_guardian_waits_for_as_long_as_the_program_lives() {
    let served = Served::new();
    let guardian = Guardian::begin(Path::new(PROGRAM), &served.url, 115_200, 25).expect("started");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(served.callers.load(Ordering::SeqCst), 0);
    guardian.dismiss();
    assert!(Guardian::begin(Path::new("/nowhere/vecscribe"), &served.url, 115_200, 25).is_none());
}
