//! The motors are let go by the program that is left behind (`vecscribe_device::guardian`): the real program beside a
//! simulated board behind a network port.

use std::io::{Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use vecscribe_device::grbl::Grbl;
use vecscribe_device::guardian::{Guardian, Lift, Orders};
use vecscribe_device::plotter::{Command, Plotter};
use vecscribe_device::transport::{Board, Transport as _};
use vecscribe_machine::geometry::Point;
use vecscribe_machine::profile::ProfileStore;

const PROGRAM: &str = env!("CARGO_BIN_EXE_vecscribe-cli");

/// A board that takes one caller after another, and how many there were.
struct Served {
    board: Arc<Board>,
    callers: Arc<AtomicUsize>,
    url: String,
}

impl Served {
    fn new(speed: Option<f64>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("socket://{}", listener.local_addr().expect("its address"));
        let (board, callers) = (Arc::new(Board::new(speed)), Arc::new(AtomicUsize::new(0)));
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
    let deadline = Instant::now() + Duration::from_secs(30);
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
    let (served, home) = (Served::new(None), home("gone"));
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
    let (served, home) = (Served::new(None), home("dismissed"));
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
    let served = Served::new(None);
    let mut guardian = Guardian::begin(Path::new(PROGRAM), &served.url, 115_200).expect("started");
    assert!(guardian.tell(&Orders { lift: None, idle_delay: Some(25) }));
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(served.callers.load(Ordering::SeqCst), 0);
    guardian.dismiss();
    assert!(Guardian::begin(Path::new("/nowhere/vecscribe"), &served.url, 115_200).is_none());
}

/// Not a test: the program that `a_sheet_cut_short_by_a_fall_…` ends in the middle of a stroke.
#[test]
#[ignore = "started by another test"]
fn writes_until_it_is_ended() {
    let Some(url) = std::env::var_os("VECSCRIBE_TRY_BOARD") else { return };
    let home = std::path::PathBuf::from(std::env::var_os("VECSCRIBE_HOME").expect("a folder"));
    let plotter = Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json"))));
    plotter.leave_guard_to(PROGRAM.into());
    plotter.connect(&url.to_string_lossy(), 115_200, true).expect("connected");
    plotter.command(Command::Zero).expect("the zero");
    // the board has the rest of the first and the beginning of the second in its memory when the program ends
    let zigzag = |top: f64, lines: i32| {
        (0..=lines).map(|n| Point::new(if n % 2 == 0 { 10.0 } else { 160.0 }, top + f64::from(n))).collect()
    };
    plotter.draw_sheet(&[zigzag(10.0, 6), zigzag(40.0, 40)], 200.0, 200.0, "zigzags").expect("begun");
    std::thread::sleep(Duration::from_secs(60));
}

/// Ends such a program while its pen is down, and gives the board it leaves behind.
fn cut_short(name: &str, profile: &str) -> (Served, std::path::PathBuf) {
    let (served, home) = (Served::new(Some(4.0)), home(name));
    std::fs::create_dir_all(&home).expect("a folder");
    std::fs::write(home.join("profile.json"), profile).expect("a profile");
    let mut program = std::process::Command::new(std::env::current_exe().expect("this program"))
        .args(["--ignored", "--exact", "writes_until_it_is_ended"])
        .env("VECSCRIBE_TRY_BOARD", &served.url)
        .env("VECSCRIBE_HOME", &home)
        .stdout(std::process::Stdio::null())
        .spawn()
        .expect("started");
    until(|| {
        let at = served.board.board().mpos;
        at[2] > 1.9 && at[0] > 30.0
    });
    program.kill().expect("ended");
    program.wait().expect("gone");
    assert!(served.motors_on());
    (served, home)
}

const READY: &str = r#""pen": {"calibrated": true}, "axes": {"calibrated": true}"#;

/// The board has written what it had been told, stands there with the pen up, and its motors are off.
fn is_left_well(served: &Served) {
    let written = || served.board.board().trace.len();
    let (seen, since) = (std::cell::Cell::new(written()), std::cell::Cell::new(Instant::now()));
    until(|| {
        if served.motors_on() || written() != seen.get() {
            seen.set(written());
            since.set(Instant::now());
        }
        since.get().elapsed() > Duration::from_secs(2)
    });
    let board = served.board.board();
    let [.., before, last] = board.trace.as_slice() else { panic!("nothing was written") };
    assert!(before.1 > 35.0 && before.2 == 2.0, "it ended elsewhere: {before:?}");
    assert_eq!((last.0, last.1), (before.0, before.1), "the pen goes up where it is");
    let at: Vec<f64> = (0..3).map(|i| board.mpos[i] - board.g54[i]).collect();
    assert!((at[0] - last.0).abs() < 1e-6 && (at[1] - last.1).abs() < 1e-6 && at[2].abs() < 1e-6, "{at:?}, {last:?}");
}

#[test]
fn a_sheet_cut_short_by_a_fall_leaves_the_pen_up_and_the_motors_off() {
    let (served, home) = cut_short("sheet", &format!("{{{READY}, \"hold_motors\": true}}"));
    is_left_well(&served);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_pen_goes_up_after_a_fall_also_when_the_motors_are_not_held() {
    let (served, home) = cut_short("free", &format!("{{{READY}}}"));
    is_left_well(&served);
    let _ = std::fs::remove_dir_all(&home);
}

/// The guardian of a pen 1.5 mm above the height the board counted from at first; what the board is told after `then`.
fn told_after(then: impl Fn(&Board)) -> Vec<String> {
    let served = Served::new(None);
    let board = Grbl::new(100);
    board.connect(&served.url, 115_200).expect("connected");
    for line in ["$J=G21G91Z1.5F500", "G92Z0", "$#"] {
        board.run(line, Duration::from_secs(5)).expect("done");
    }
    let lift = Lift::new(vec!["G90".into(), "G1Z-1F500".into()], &board);
    assert!(lift.is_some());
    let mut guardian = Guardian::begin(Path::new(PROGRAM), &served.url, 115_200).expect("started");
    assert!(guardian.tell(&Orders { lift, idle_delay: Some(25) }));
    board.close();
    then(&served.board);
    let before = served.board.board().received_lines.len();
    drop(guardian);
    until(|| served.board.board().received_lines[before..].iter().any(|l| l == "$1=25"));
    served.board.board().received_lines.split_off(before)
}

#[test]
fn the_pen_is_not_moved_when_the_board_forgot_its_height() {
    let told = told_after(|_| ());
    assert!(told.iter().any(|l| l == "G1Z-1F500"), "{told:?}");
    let told = told_after(|board| board.board().power_cycle());
    assert!(!told.iter().any(|l| l.contains('Z')), "{told:?}");
}
