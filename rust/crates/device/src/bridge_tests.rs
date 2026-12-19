//! The bridge tests of `test_device.py`: the relay stepped by hand in front of the simulated board, then the whole
//! bridge over TCP with VecScribe's own controller as its client.

use std::net::TcpListener;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::json;
use vecscribe_machine::geometry::Point;
use vecscribe_machine::profile::ProfileStore;

use super::*;
use crate::plotter::{Command, Plotter};
use crate::simulator::Simulator;
use crate::transport::Board;

/// The relay wired to a simulated board, stepped by hand.
struct Wired {
    board: Simulator,
    out: Vec<u8>,
    relay: Relay,
}

impl Wired {
    fn new() -> Self {
        let start = Instant::now();
        let mut relay = Relay::default();
        relay.client_connected();
        Self { board: Simulator::new(None, Box::new(move || start.elapsed().as_secs_f64())), out: Vec::new(), relay }
    }

    fn pass(&mut self, out: Out) {
        self.board.write(&out.serial);
        self.out.extend(out.client);
    }

    fn send(&mut self, data: &[u8]) {
        let out = self.relay.on_client_data(data);
        self.pass(out);
    }

    fn step(&mut self, times: usize) {
        for _ in 0..times {
            let data = self.board.read(4096);
            if data.is_empty() {
                return;
            }
            let out = self.relay.on_serial_data(&data);
            self.pass(out);
        }
    }

    fn said(&self) -> String {
        String::from_utf8_lossy(&self.out).into_owned()
    }
}

fn lines(count: usize, line: impl Fn(usize) -> String) -> Vec<u8> {
    (0..count).map(|i| line(i) + "\n").collect::<String>().into_bytes()
}

#[test]
fn the_bridge_is_transparent_for_plain_clients() {
    let mut w = Wired::new();
    w.send(b"$G\r\nG21\n?");
    w.step(200);
    let said = w.said();
    assert!(said.matches("ok\r\n").count() == 3 && said.contains("[GC:") && said.contains("<Idle"), "{said}");
}

#[test]
fn the_bridge_feeds_the_controller_within_its_buffer() {
    let mut w = Wired::new();
    w.send(b";vecscribe:hello\n");
    assert!(w.said().contains("[VECSCRIBE:bridge v=1 rx=8192]"));
    w.out.clear();
    w.send(&[b"G21\nG90\nG1F900\n".to_vec(), lines(400, |i| format!("X{i}Y{i}"))].concat());
    w.step(2000);
    assert_eq!(w.said().matches("ok").count(), 403);
    assert!(w.board.lost_bytes == 0 && w.board.max_rx_used <= CONTROLLER_BYTES, "{}", w.board.max_rx_used);
    assert!(w.relay.idle());
}

#[test]
fn realtime_bytes_jump_the_queue() {
    let mut w = Wired::new();
    w.board.write(b"!"); // held: nothing is taken from its buffer
    let _ = w.board.read(4096);
    w.send(&[lines(100, |i| format!("G1X{i}F900")), b"?".to_vec()].concat());
    assert!(String::from_utf8_lossy(&w.board.read(4096)).contains("<Hold"));
}

#[test]
fn the_queue_is_dropped_after_an_error_until_the_client_flushes() {
    let mut w = Wired::new();
    w.send(b";vecscribe:hello\n");
    w.board.fail_on.insert("X50Y50".to_owned(), "error:33".to_owned());
    w.send(&[b"G21\nG90\nG1F900\n".to_vec(), lines(400, |i| format!("X{i}Y{i}"))].concat());
    w.step(2000);
    assert!(!w.board.received_lines.iter().any(|l| l == "X80Y80"));
    w.out.clear();
    w.send(b"G1Z0F500\n"); // still closed
    w.step(200);
    assert!(!w.said().contains("ok"));
    w.send(b";vecscribe:flush\nG1Z0F500\n");
    w.step(200);
    let said = w.said();
    let (flushed, ok) = (said.find("[VECSCRIBE:flushed]"), said.find("ok"));
    assert!(flushed.is_some() && ok.is_some() && flushed < ok, "{said}");
}

#[test]
fn the_pen_is_lifted_when_the_client_vanishes() {
    let mut w = Wired::new();
    w.send(b";vecscribe:hello\n;vecscribe:safe=G90|G1Z0F500\n");
    w.send(&[b"G21\nG90\nG1Z2F500\n".to_vec(), lines(300, |i| format!("G1X{i}F900"))].concat());
    let (had, out) = w.relay.client_lost();
    assert!(had);
    w.pass(out);
    w.step(2000);
    let got = &w.board.received_lines;
    assert_eq!(got[got.len() - 2..], ["G90", "G1Z0F500"]);
    assert!(w.board.mpos[2] == 0.0 && got.len() < 40, "{}", got.len());
    w.relay.client_connected(); // ready for the next one
    w.out.clear();
    w.send(b"$G\n");
    w.step(200);
    assert_eq!(w.said().matches("ok").count(), 1);
}

#[test]
fn plain_clients_are_left_alone_when_they_go() {
    let mut w = Wired::new();
    w.send(b"G1Z2F500\n");
    w.step(200);
    let (had, out) = w.relay.client_lost();
    assert!(!had && out == Out::default());
    assert_eq!(w.board.received_lines, ["G1Z2F500"]);
}

#[test]
fn an_emergency_stop_forgets_the_safe_lines() {
    let mut w = Wired::new();
    w.send(b";vecscribe:hello\n;vecscribe:safe=G90|G1Z0F500\nG1Z2F500\n\x18");
    let (_, out) = w.relay.client_lost();
    assert_eq!(out, Out::default(), "nothing moves on its own after a stop");
}

/// A bridge in front of a simulated board on a free port; what it says is kept.
fn served(board: &Arc<Board>) -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let said = Arc::new(Mutex::new(Vec::new()));
    let log = Arc::clone(&said);
    let wire: Arc<dyn Transport> = Arc::clone(board) as Arc<dyn Transport>;
    let bridge = Bridge::new(wire, move |s| log.lock().push(s.to_owned()));
    let serial = Arc::clone(&bridge);
    std::thread::spawn(move || serial.run_serial());
    std::thread::spawn(move || bridge.run_clients(&listener));
    (port, said)
}

fn until(limit: Duration, done: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + limit;
    while Instant::now() < deadline {
        if done() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    done()
}

fn plotter(name: &str) -> (Plotter, std::path::PathBuf) {
    let home = std::env::temp_dir().join(format!("vecscribe-bridge-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a folder");
    let p = Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json"))));
    // a port that is no simulator: the guard wants a calibrated plotter
    p.update_profile(&json!({ "pen": { "calibrated": true }, "axes": { "calibrated": true } })).expect("calibrated");
    (p, home)
}

#[test]
fn a_sheet_is_written_through_the_bridge() {
    let board = Arc::new(Board::new(None));
    let (port, said) = served(&board);
    let (p, home) = plotter("sheet");
    p.connect(&format!("socket://127.0.0.1:{port}"), 115_200, false).expect("connected");
    p.command(Command::Zero).expect("zero");
    let strokes: Vec<_> =
        (0..40).map(|i| vec![Point::new(10.0, 10.0 + f64::from(i)), Point::new(60.0, 10.0 + f64::from(i))]).collect();
    p.draw_sheet(&strokes, 165.0, 205.0, "sheet 1").expect("drawing");
    assert!(until(Duration::from_secs(30), || !p.status().job.running()));
    assert_eq!(p.status().job.state, "done");
    assert_eq!(board.board().lost_bytes, 0);
    assert!(board.board().max_rx_used <= CONTROLLER_BYTES);
    p.disconnect().expect("disconnected");
    assert!(until(Duration::from_secs(5), || said.lock().iter().any(|s| s.ends_with("disconnected"))), "{:?}", said.lock());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_second_client_is_told_the_bridge_is_busy() {
    let board = Arc::new(Board::new(None));
    let (port, _) = served(&board);
    let url = format!("socket://127.0.0.1:{port}");
    let (first, one) = plotter("first");
    let (second, two) = plotter("second");
    first.connect(&url, 115_200, false).expect("connected");
    let refused = second.connect(&url, 115_200, false).expect_err("busy");
    assert!(refused.to_string().contains("another client"), "{refused}");
    first.disconnect().expect("disconnected");
    assert!(until(Duration::from_secs(5), || second.connect(&url, 115_200, false).is_ok()));
    second.disconnect().expect("disconnected");
    let _ = (std::fs::remove_dir_all(&one), std::fs::remove_dir_all(&two));
}

#[test]
fn a_client_that_vanishes_mid_sheet_leaves_the_pen_up() {
    let board = Arc::new(Board::new(Some(1.0))); // as slow as a real one: the lines are still queued
    let (port, said) = served(&board);
    let mut client = TcpStream::connect(("127.0.0.1", port)).expect("connected");
    client.write_all(b";vecscribe:hello\n;vecscribe:safe=G90|G1Z0F500\nG21\nG90\nG1Z2F500\n").expect("sent");
    client.write_all(&lines(300, |i| format!("G1X{}F900", i % 50))).expect("sent");
    std::thread::sleep(Duration::from_millis(300));
    drop(client);
    let lifted = || board.board().received_lines.ends_with(&["G90".to_owned(), "G1Z0F500".to_owned()]);
    assert!(until(Duration::from_secs(10), lifted), "{:?}", board.board().received_lines.len());
    assert!(board.board().received_lines.len() < 100, "the rest was dropped");
    assert!(until(Duration::from_secs(10), || said.lock().iter().any(|s| s.contains("pen raised"))), "{:?}", said.lock());
}
