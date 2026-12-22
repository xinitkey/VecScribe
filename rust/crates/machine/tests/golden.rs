//! The programs, reports and refusals of the Python version, byte for byte.

mod common;

use std::collections::BTreeMap;

use common::{Case, cases, first_difference, sheets};
use serde_json::{Value, json};
use vecscribe_machine::gcode::{ProgramReport, check_program, clean_lines, pen_up_lines, trace_program};
use vecscribe_machine::geometry::{Orientation, Point, Stroke, join_strokes, order_strokes, simplify, travel_envelope};
use vecscribe_machine::numbers::{coordinate, rounded};
use vecscribe_machine::pens::SheetPens;
use vecscribe_machine::plotting::{make_program, make_program_with_pens, program_to_sheet, rest_of_sheet};
use vecscribe_machine::profile::MachineProfile;
use vecscribe_parts::random::PythonRandom;

/// Without the sign of a zero, as the golden files are written.
fn kept(value: f64, places: usize) -> Value {
    json!(rounded(value, places) + 0.0)
}

fn report(r: &ProgramReport) -> Value {
    let bounds = r.bounds.map(|b| [b.least.x, b.least.y, b.greatest.x, b.greatest.y].map(|v| kept(v, 6)));
    json!({"lines": r.lines, "strokes": r.strokes, "draw_mm": kept(r.draw_mm, 3), "travel_mm": kept(r.travel_mm, 3),
           "seconds": kept(r.seconds, 2), "bounds": bounds})
}

fn strokes(list: &[Stroke]) -> Value {
    list.iter().map(|s| points(s)).collect()
}

fn points(list: &[Point]) -> Value {
    list.iter().map(|p| json!([kept(p.x, 6), kept(p.y, 6)])).collect()
}

/// Whole numbers and those with a point are the same.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same(x, y)),
        (Value::Object(x), Value::Object(y)) => x.len() == y.len() && x.iter().all(|(k, x)| y.get(k).is_some_and(|y| same(x, y))),
        _ => a == b,
    }
}

#[test]
fn the_safety_check_says_the_same() {
    let cases = cases(&["check"]);
    for case in &cases {
        let profile = case.profile();
        let gcode = case.question["gcode"].as_str().expect("a program");
        let area = travel_envelope(&profile.axes, profile.travel_x, profile.travel_y);
        let r = check_program(gcode, &profile, area);
        let violations: Vec<String> = r.violations.iter().map(ToString::to_string).collect();
        let ink: Value =
            trace_program(gcode, &profile, area).iter().map(|s| json!([s.first, s.last, points(&s.points)])).collect();
        let got = json!({"ok": r.is_ok(), "violations": violations, "lines": clean_lines(gcode), "report": report(&r),
                         "pen_up_after": pen_up_lines(gcode, &profile, area), "ink": ink});
        assert!(same(&got, &case.answer), "{}\n{got}\n{}", case.id, case.answer);
    }
    assert_eq!(cases.len(), 58);
}

#[test]
fn pen_words_and_strokes_are_the_same() {
    let cases: BTreeMap<String, Case> = cases(&["parts"]).into_iter().map(|c| (c.id.clone(), c)).collect();
    let words = &cases["parts/pen-words"];
    let values = words.question["values"].as_array().expect("values");
    let shown: Vec<String> = values.iter().map(|v| coordinate(v.as_f64().expect("a number"))).collect();
    assert_eq!(json!(shown), words.answer["shown"]);

    let case = &cases["parts/strokes"];
    let number = |name: &str| case.question[name].as_f64().expect("a number");
    let mut random = PythonRandom::new(case.question["seed"].as_u64().expect("a seed"));
    let mut raw: Vec<Stroke> = (0..case.question["count"].as_u64().expect("a count"))
        .map(|_| vec![Point::new(random.uniform(0.0, 100.0), random.uniform(0.0, 100.0))])
        .collect();
    for stroke in &mut raw {
        for _ in 0..6 {
            let at = stroke[stroke.len() - 1];
            stroke.push(Point::new(at.x + random.uniform(-3.0, 3.0), at.y + random.uniform(-3.0, 3.0)));
        }
    }
    let simplified: Vec<Stroke> = raw.iter().map(|s| simplify(s, number("simplify"))).collect();
    let ordered = order_strokes(&simplified, Point::ORIGIN);
    let joined = join_strokes(ordered.clone(), number("join"));
    for (name, got) in [("raw", &raw), ("simplified", &simplified), ("ordered", &ordered), ("joined", &joined)] {
        assert!(same(&strokes(got), &case.answer[name]), "{name}");
    }
}

/// Every sheet of every golden case, from the strokes as they were laid out.
#[test]
fn every_program_is_the_same_to_the_byte() {
    let (mut programs, mut left_out, mut bytes, mut groups) = (0, 0, 0, BTreeMap::<String, usize>::new());
    for case in cases(&[]) {
        let Some(sheets) = sheets(&case.id) else { continue };
        let answers = case.answer.get("sheets").and_then(Value::as_array);
        let Some(answers) = answers else { continue };
        // pdfium for Linux puts the points of a drawing a little elsewhere, for Python too: these strokes are not those
        // the golden programs were made of
        let file = case.question["source"]["file"].as_str().unwrap_or_default();
        if cfg!(target_os = "linux") && file.ends_with(".pdf") && case.question.get("drawing").is_some() {
            left_out += sheets.len();
            continue;
        }
        assert_eq!(sheets.len(), answers.len(), "{}", case.id);
        let profile = case.profile();
        for (n, (sheet, answer)) in sheets.iter().zip(answers).enumerate() {
            let program = make_program(&sheet.strokes, sheet.width, sheet.height, &profile, sheet.order)
                .unwrap_or_else(|e| panic!("{} {}: {e}", case.id, n + 1));
            let want = case.file(&format!("{}.gcode", n + 1));
            assert!(program.gcode() == want, "{} {}: {}", case.id, n + 1, first_difference(&want, program.gcode()));
            assert!(same(&report(program.report()), &answer["program"]), "{} {}", case.id, n + 1);
            if programs % 12 == 0 {
                // the same sheet with every stroke given to another pen, which is in the holder
                let pens = SheetPens::new(vec![3; sheet.strokes.len()], Vec::new());
                let (w, h) = (sheet.width, sheet.height);
                let other = make_program_with_pens(&sheet.strokes, &pens, Some(3), w, h, &profile, sheet.order);
                assert!(other.expect("a program").gcode() == want, "{} {} with pen 3", case.id, n + 1);
            }
            programs += 1;
            bytes += want.len();
        }
        *groups.entry(case.id.split('/').next().unwrap_or_default().to_owned()).or_default() += 1;
    }
    println!("{programs} programs, {bytes} bytes, cases: {groups:?}");
    assert!(programs + left_out >= 716, "only {programs} programs were compared: run tools/dump_strokes.py");
}

#[test]
fn the_rest_of_a_sheet_is_the_same_to_the_byte() {
    let mut programs = 0;
    for case in cases(&["rest"]) {
        let before = case.profile();
        let asked = &case.question["rest"];
        let after = asked["after"].as_u64().expect("a count") as usize;
        let now = asked.get("profile").map_or_else(|| before.clone(), |p| before.patched(p).expect("a profile"));
        let sheets = sheets(&case.id).expect("laid out: run tools/dump_strokes.py");
        for (n, sheet) in sheets.iter().enumerate() {
            let gcode = case.file(&format!("{}.gcode", n + 1));
            let drawn = program_to_sheet(&gcode, sheet.width, sheet.height, &before).expect("a sheet");
            let round = |p: Point| Point::new(rounded(p.x, 3), rounded(p.y, 3));
            let kept: Vec<Stroke> = drawn.into_iter().map(|s| s.points.into_iter().map(round).collect()).collect();
            let left = kept.get(after..).unwrap_or_default();
            let program = rest_of_sheet(left, sheet.width, sheet.height, &now).expect("a program");
            let want = case.file(&format!("{}.rest.gcode", n + 1));
            assert!(program.gcode() == want, "{} {}: {}", case.id, n + 1, first_difference(&want, program.gcode()));
            assert!(same(&report(program.report()), &case.answer["rest"][n]), "{} {}", case.id, n + 1);
            programs += 1;
        }
    }
    assert_eq!(programs, 9);
}

/// What the pen gets to on the sheet, which the page shows.
#[test]
fn the_reach_is_the_same() {
    let mut compared = 0;
    for case in cases(&["machine"]) {
        let Some(sheet) = sheets(&case.id).and_then(|s| s.into_iter().next()) else { continue };
        let Some(want) = case.answer.get("reach").filter(|r| !r.is_null()) else { continue };
        let r = Orientation::new(&case.profile(), sheet.width, sheet.height).expect("a sheet").reach_on_sheet();
        let got = json!([r.left, r.top, r.right, r.bottom]);
        assert!(same(&got, want), "{}: {got} {want}", case.id);
        compared += 1;
    }
    println!("{compared} reaches");
    assert!(compared > 0);
}

#[test]
fn wrong_profiles_are_refused() {
    let mut refused = 0;
    for case in cases(&["refused"]) {
        let Some(patch) = case.question.get("profile") else { continue };
        let found = MachineProfile::default().patched(patch);
        if case.answer["refused"]["code"] == "ProfileError" {
            let e = found.expect_err(&case.id);
            assert_eq!(e.code(), "ProfileError");
            refused += 1;
        } else {
            assert!(found.is_ok(), "{}: {found:?}", case.id);
        }
    }
    assert_eq!(refused, 8);
}
