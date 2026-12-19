//! For `tools/fuzz_board.py`: a conversation with the simulated board per JSON line, and what it said.
//!
//! `{"speed": null | number, "steps": [["write", hex] | ["read", n] | ["time", seconds] | ["fail_on", line, reply] |
//! ["silent", bool] | ["power"]]}` -> `{"read": [hex, ...], "lines", "lost", "max_rx", "trace", "settings", "mpos",
//! "g54", "motors"}`.

use std::io::{self, BufRead, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Value, json};
use vecscribe_device::simulator::Simulator;

fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes().chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap_or("00"), 16).unwrap_or(0)).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn answer(q: &Value) -> Value {
    let now = Arc::new(AtomicU64::new(0.0_f64.to_bits()));
    let clock = Arc::clone(&now);
    let mut board = Simulator::new(q["speed"].as_f64(), Box::new(move || f64::from_bits(clock.load(Ordering::SeqCst))));
    let mut read = Vec::new();
    for step in q["steps"].as_array().into_iter().flatten() {
        match step[0].as_str().unwrap_or_default() {
            "write" => {
                board.write(&unhex(step[1].as_str().unwrap_or_default()));
            }
            "read" => read.push(Value::from(hex(&board.read(step[1].as_u64().unwrap_or(4096) as usize)))),
            "time" => now.store(step[1].as_f64().unwrap_or(0.0).to_bits(), Ordering::SeqCst),
            "fail_on" => {
                board
                    .fail_on
                    .insert(step[1].as_str().unwrap_or_default().to_owned(), step[2].as_str().unwrap_or_default().to_owned());
            }
            "silent" => board.silent = step[1].as_bool().unwrap_or(false),
            _ => board.power_cycle(),
        }
    }
    let trace: Vec<Value> = board.trace.iter().map(|(x, y, z, s)| json!([x, y, z, s])).collect();
    let settings: Vec<Value> = board.settings.iter().map(|(k, v)| json!([k, v])).collect();
    json!({ "read": read, "lines": board.received_lines, "lost": board.lost_bytes, "max_rx": board.max_rx_used,
            "trace": trace, "settings": settings, "mpos": board.mpos, "g54": board.g54, "motors": board.motors_on })
}

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let q: Value = serde_json::from_str(&line?).unwrap_or(Value::Null);
        writeln!(out, "{}", answer(&q))?;
    }
    out.flush()
}
