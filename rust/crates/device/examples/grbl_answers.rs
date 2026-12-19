//! For `tools/fuzz_grbl.py`: a session with the controller on the instant simulated board per JSON line.
//!
//! `{"steps": [["run", line] | ["stream", program, budget] | ["fail_on", line, reply] | ["stop"] | ["unlock"] |
//! ["power_down", setting] | ["hold"] | ["resume"]]}` -> what each step gave, what the board executed, and what the
//! controller knows.

use std::io::{self, BufRead, Write};
use std::time::Duration;

use serde_json::{Value, json};
use vecscribe_device::grbl::{Grbl, StreamControls};

fn answer(q: &Value) -> Value {
    let grbl = Grbl::new(100);
    if let Err(e) = grbl.connect("mock", 115_200) {
        return json!({ "refused": e.message });
    }
    let mut said = Vec::new();
    for step in q["steps"].as_array().into_iter().flatten() {
        let arg = |k: usize| step[k].as_str().unwrap_or_default().to_owned();
        let result = match step[0].as_str().unwrap_or_default() {
            "run" => match grbl.run(&arg(1), Duration::from_secs(2)) {
                Ok(()) => json!("ok"),
                Err(e) => json!({ "error": e.message }),
            },
            "stream" => {
                let mut progress = |_: usize, _: usize| {};
                let mut controls = StreamControls {
                    on_progress: &mut progress,
                    should_cancel: &|| false,
                    should_pause: &|| false,
                    stop_after: None,
                };
                let r = grbl.stream(&arg(1), &mut controls, step[2].as_u64().map(|b| b as usize));
                json!([r.sent, r.total, r.cancelled, r.paused, r.error])
            }
            "fail_on" => {
                if let Some(t) = grbl.transport()
                    && let Some(board) = t.board()
                {
                    board.board().fail_on.insert(arg(1), arg(2));
                }
                Value::Null
            }
            "stop" => {
                grbl.emergency_stop();
                Value::Null
            }
            "unlock" => match grbl.unlock() {
                Ok(()) => json!("ok"),
                Err(e) => json!({ "error": e.message }),
            },
            "power_down" => match grbl.power_down(&arg(1)) {
                Ok(()) => json!("ok"),
                Err(e) => json!({ "error": e.message }),
            },
            "hold" => {
                grbl.hold();
                Value::Null
            }
            _ => {
                grbl.resume();
                Value::Null
            }
        };
        said.push(result);
    }
    let lines = grbl.transport().and_then(|t| t.board().map(|b| b.board().received_lines.clone())).unwrap_or_default();
    let info = grbl.info();
    let mut settings: Vec<(u32, f64)> = info.settings.into_iter().collect();
    settings.sort_by_key(|(k, _)| *k);
    let mut offsets: Vec<(String, Vec<f64>)> = info.offsets.into_iter().collect();
    offsets.sort_by(|a, b| a.0.cmp(&b.0));
    grbl.close();
    json!({ "said": said, "lines": lines, "version": info.version, "settings": settings, "offsets": offsets,
            "halted": grbl.halted() })
}

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let q: Value = serde_json::from_str(&line?).unwrap_or(Value::Null);
        writeln!(out, "{}", answer(&q))?;
        out.flush()?;
    }
    Ok(())
}
