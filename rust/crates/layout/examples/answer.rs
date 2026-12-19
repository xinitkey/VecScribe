//! Answers questions of a JSON line each, so that the Python version can be asked the same: see tools/fuzz_layout.py.

use std::io::{self, BufRead, Write};

use serde_json::{Map, Value, json};
use vecscribe_geometry::{Point, Stroke};
use vecscribe_layout::hand::{Bend, join};
use vecscribe_layout::{HandStyle, Reach, SheetSpec};
use vecscribe_parts::random::PythonRandom;

fn strokes(value: &Value) -> Vec<Stroke> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let number = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    list(value).iter().map(|s| list(s).iter().map(|p| Point::new(number(&p[0]), number(&p[1]))).collect()).collect()
}

fn shown(points: &[Point]) -> Value {
    points.iter().map(|p| json!([p.x, p.y])).collect()
}

fn answer(q: &Value) -> Value {
    let number = |name: &str| q[name].as_f64().unwrap_or(0.0);
    let empty = Map::new();
    let given = q["given"].as_object().unwrap_or(&empty);
    match q["ask"].as_str().unwrap_or_default() {
        "sheet" => {
            let reach = |r: &Value| Reach {
                left: r[0].as_f64().unwrap_or(0.0),
                top: r[1].as_f64().unwrap_or(0.0),
                right: r[2].as_f64().unwrap_or(0.0),
                bottom: r[3].as_f64().unwrap_or(0.0),
            };
            let found = SheetSpec::named(q["name"].as_str().unwrap_or_default(), given);
            match found.and_then(|s| if q["reach"].is_null() { Ok(s) } else { s.within(reach(&q["reach"])) }) {
                Ok(s) => json!({"name": s.name, "numbers": [s.width, s.height, s.cell, s.line_step, s.grid_x, s.grid_y, s.left,
                    s.right, s.top, s.bottom, s.min_left, s.min_right, s.min_top, s.min_bottom], "skip": s.skip,
                    "flags": [s.mirror, s.from_zero], "margins": [s.margins(0), s.margins(1), s.margins(2)], "top": s.top_edge()}),
                Err(e) => json!({"refused": e.to_string()}),
            }
        }
        "style" => match HandStyle::with(given) {
            Ok(s) => {
                json!({"numbers": [s.x_height, s.letter_gap, s.word_gap, s.slant, s.indent, s.jitter, s.variety], "seed": s.seed,
                "flags": [s.hyphenate, s.joined], "bending": s.bending()})
            }
            Err(e) => json!({"refused": e.to_string()}),
        },
        "bend" => {
            let mut random = PythonRandom::new(q["seed"].as_u64().unwrap_or(0));
            let bend = Bend::new(&mut random, number("width"), number("amount"));
            let bent: Vec<Point> = strokes(&q["strokes"]).into_iter().flatten().map(|p| bend.at(p)).collect();
            json!({"bent": shown(&bent), "next": random.random()})
        }
        "join" => match join(&strokes(&q["a"]), &strokes(&q["b"]), number("xh"), number("line")) {
            Some(j) => json!([j.index, shown(&j.stroke)]),
            None => Value::Null,
        },
        _ => Value::Null,
    }
}

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let question: Value = serde_json::from_str(&line?)?;
        writeln!(out, "{}", answer(&question))?;
    }
    out.flush()
}
