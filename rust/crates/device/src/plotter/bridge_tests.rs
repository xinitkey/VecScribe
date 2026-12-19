//! A job over a buffering bridge: the bridge is told how to lift the pen if the program vanishes, and forgets it
//! after (`Studio._start`, `PlotterGuard.arm_bridge`). The bridge here is a small stand-in in front of the simulated
//! board: it answers its own commands as `bridge.py` does and hands everything else to the board, never more at once
//! than the board has room for.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;

use vecscribe_machine::gcode::{PenState, pen_move};
use vecscribe_machine::geometry::Point;

use super::*;
use crate::simulator::Simulator;

/// Bytes the board takes at once.
const ROOM: usize = 100;

/// Serves one client; every `safe=` it is told goes to `told`.
fn bridge(listener: TcpListener, told: mpsc::Sender<String>) {
    let (mut client, _) = listener.accept().expect("a client");
    client.set_read_timeout(Some(Duration::from_millis(5))).expect("a timeout");
    let start = Instant::now();
    let mut board = Simulator::new(None, Box::new(move || start.elapsed().as_secs_f64()));
    let mut line: Vec<u8> = Vec::new();
    // what waits for the board, and the lengths of the lines it has not answered
    let (mut kept, mut inside): (Vec<u8>, VecDeque<usize>) = (Vec::new(), VecDeque::new());
    let mut buffer = [0u8; 4096];
    loop {
        match client.read(&mut buffer) {
            Ok(0) => return,
            Ok(n) => {
                for &byte in &buffer[..n] {
                    // a line of its own is held back until it is whole; anything else goes on at once
                    let ours = !line.is_empty() || (byte == b';' && line.is_empty());
                    if !ours {
                        if matches!(byte, b'?' | b'!' | b'~' | 0x18) {
                            board.write(&[byte]); // the board acts on these at once
                        } else {
                            kept.push(byte);
                        }
                        continue;
                    }
                    line.push(byte);
                    let prefix = b";vecscribe:";
                    if line.len() <= prefix.len() && !prefix.starts_with(&line) {
                        kept.extend(&line); // a plain comment
                        line.clear();
                    } else if byte == b'\n' {
                        let text = String::from_utf8_lossy(&line).trim().to_owned();
                        line.clear();
                        let reply = match text.strip_prefix(";vecscribe:") {
                            Some("hello") => "[VECSCRIBE:bridge v=1 rx=4096]\r\nok\r\n".to_owned(),
                            Some("flush") => "[VECSCRIBE:flushed]\r\n".to_owned(),
                            Some(command) => {
                                if let Some(safe) = command.strip_prefix("safe=") {
                                    let _ = told.send(safe.to_owned());
                                }
                                "ok\r\n".to_owned()
                            }
                            None => String::new(),
                        };
                        if client.write_all(reply.as_bytes()).is_err() {
                            return;
                        }
                    }
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => return,
        }
        while let Some(end) = kept.iter().position(|b| *b == b'\n') {
            if !inside.is_empty() && inside.iter().sum::<usize>() + end + 1 > ROOM {
                break;
            }
            let whole: Vec<u8> = kept.drain(..=end).collect();
            inside.push_back(whole.len());
            board.write(&whole);
        }
        let out = board.read(4096);
        let answers = String::from_utf8_lossy(&out).lines().filter(|l| *l == "ok" || l.starts_with("error:")).count();
        inside.drain(..answers.min(inside.len()));
        if !out.is_empty() && client.write_all(&out).is_err() {
            return;
        }
    }
}

#[test]
fn a_job_over_a_bridge_arms_it_and_disarms_it_after() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let (told, heard) = mpsc::channel();
    let serving = std::thread::spawn(move || bridge(listener, told));
    let home = std::env::temp_dir().join(format!("vecscribe-bridge-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a folder");
    let p = Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json"))));
    // the port is no simulator: the guard wants a calibrated plotter
    p.update_profile(&json!({ "pen": { "calibrated": true }, "axes": { "calibrated": true } })).expect("calibrated");
    p.connect(&format!("socket://127.0.0.1:{port}"), 115_200, false).expect("connected");
    assert!(p.status().connected);
    p.command(Command::Zero).expect("zero");
    p.draw_sheet(&[vec![Point::new(10.0, 10.0), Point::new(30.0, 10.0)]], 165.0, 205.0, "sheet 1").expect("drawing");
    let job = p.job.lock().clone().expect("a job");
    assert!(job.join(Duration::from_secs(20)));
    let status = job.status();
    assert_eq!(status.state, "done", "{status:?}");
    let mut lifting = vec!["G90".to_owned()];
    lifting.extend(pen_move(&p.profile().pen, PenState::Up));
    let said: Vec<String> = heard.try_iter().collect();
    assert_eq!(said, vec![lifting.join("|"), String::new()]);
    p.disconnect().expect("disconnected");
    let _ = serving.join();
    let _ = std::fs::remove_dir_all(&home);
}
