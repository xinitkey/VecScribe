//! Answers questions of a JSON line each, so that the Python version can be asked the same: see tools/fuzz_machine.py.

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use vecscribe_machine::gcode::{ProgramReport, check_program, clean_lines, pen_up_lines, trace_program};
use vecscribe_machine::geometry::{Order, Point, Stroke, join_strokes, order_strokes, simplify, travel_envelope};
use vecscribe_machine::numbers::{coordinate, general, rounded, whole};
use vecscribe_machine::plotting::{PlotError, make_program, program_to_sheet, rest_of_sheet};
use vecscribe_machine::profile::MachineProfile;

fn strokes(value: &Value) -> Vec<Stroke> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let number = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    list(value).iter().map(|s| list(s).iter().map(|p| Point::new(number(&p[0]), number(&p[1]))).collect()).collect()
}

fn shown(strokes: &[Stroke]) -> Value {
    strokes.iter().map(|s| s.iter().map(|p| json!([p.x, p.y])).collect::<Value>()).collect()
}

fn report(r: &ProgramReport) -> Value {
    let bounds = r.bounds.map(|b| [b.least.x, b.least.y, b.greatest.x, b.greatest.y]);
    let violations: Vec<String> = r.violations.iter().map(ToString::to_string).collect();
    json!({"lines": r.lines, "strokes": r.strokes, "draw_mm": r.draw_mm, "travel_mm": r.travel_mm, "seconds": r.seconds,
           "bounds": bounds, "violations": violations})
}

fn answer(q: &Value) -> Value {
    let fresh = MachineProfile::default();
    let profile = match q.get("profile") {
        Some(patch) => match fresh.patched(patch) {
            Ok(p) => p,
            Err(e) => return json!({"refused": e.to_string()}),
        },
        None => fresh,
    };
    let number = |name: &str| q[name].as_f64().unwrap_or(0.0);
    match q["ask"].as_str().unwrap_or_default() {
        "profile" => profile.to_json(),
        "check" => {
            let gcode = q["gcode"].as_str().unwrap_or_default();
            let area = travel_envelope(&profile.axes, profile.travel_x, profile.travel_y);
            let ink: Value = trace_program(gcode, &profile, area)
                .iter()
                .map(|s| json!([s.first, s.last, shown(std::slice::from_ref(&s.points))[0]]))
                .collect();
            json!({"report": report(&check_program(gcode, &profile, area)), "lines": clean_lines(gcode),
                   "up": pen_up_lines(gcode, &profile, area), "ink": ink})
        }
        "program" => {
            let (w, h) = (number("width"), number("height"));
            let order = if q["optimize"] == json!(true) { Order::Best } else { Order::AsGiven };
            let made = match q["rest"].as_bool() {
                Some(true) => rest_of_sheet(&strokes(&q["strokes"]), w, h, &profile),
                _ => make_program(&strokes(&q["strokes"]), w, h, &profile, order),
            };
            match made {
                Ok(p) => {
                    let ink: Vec<Stroke> =
                        program_to_sheet(p.gcode(), w, h, &profile).into_iter().flatten().map(|s| s.points).collect();
                    json!({"gcode": p.gcode(), "report": report(p.report()), "ink": shown(&ink)})
                }
                Err(PlotError::OutOfBounds(e)) => json!({"out_of_bounds": e.to_string()}),
                Err(PlotError::Unsafe(e)) => json!({"unsafe": e.to_string()}),
                Err(e) => json!({"refused": e.to_string()}),
            }
        }
        "strokes" => {
            let simple: Vec<Stroke> = strokes(&q["strokes"]).iter().map(|s| simplify(s, number("simplify"))).collect();
            let ordered = order_strokes(&simple, Point::new(number("x"), number("y")));
            let joined = join_strokes(ordered.clone(), number("join"));
            json!({"simple": shown(&simple), "ordered": shown(&ordered), "joined": shown(&joined)})
        }
        "numbers" => {
            let v = number("value");
            json!([coordinate(v), whole(v), general(v), rounded(v, 3), rounded(v, 2)])
        }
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
