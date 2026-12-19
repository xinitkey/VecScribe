"""Puts one fault after another into the machine crate and looks whether a test finds it.  The files are put back."""

import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "crates/machine/src"
WANTED = sys.argv[1:]      # numbers of the faults to try, all without any
FAULTS = [
    ("numbers.rs", 'matches!(text, "" | "-" | "-0")', 'matches!(text, "" | "-")'),
    ("numbers.rs", "const FIGURES: usize = 2;", "const FIGURES: usize = 3;"),
    ("numbers.rs", "(-4..SIGNIFICANT)", "(-4..=SIGNIFICANT)"),
    ("../../geometry/src/point.rs", "(lost + xe + ye)", "lost"),
    ("geometry/strokes.rs", "const READING_ORDER_ALLOWANCE: f64 = 3.0;", "const READING_ORDER_ALLOWANCE: f64 = 1.0;"),
    ("geometry/strokes.rs", "if d > worst {", "if d >= worst {"),
    ("geometry/strokes.rs", "if distance(at, last) < distance(at, first)", "if distance(at, last) <= distance(at, first)"),
    ("geometry/strokes.rs", "(d == b.0 && (index, way) < (b.1, b.2))", "(d == b.0 && (index, way) > (b.1, b.2))"),
    ("geometry/strokes.rs", "d <= (ring - 1) as f64 * CELL", "d <= (ring + 1) as f64 * CELL"),
    ("geometry/strokes.rs", "if first == end { &stroke[1..] } else { &stroke }", "&stroke"),
    ("geometry/strokes.rs", "if stroke.len() > 1 && before.len() > 1", "if stroke.len() > 1"),
    ("geometry/strokes.rs", "<= tolerance {", "< tolerance {"),
    ("geometry/orientation.rs", "const ROUNDING: f64 = 0.05;", "const ROUNDING: f64 = 0.5;"),
    ("geometry/orientation.rs", "const TOLERANCE: f64 = 0.02;", "const TOLERANCE: f64 = 0.2;"),
    ("geometry/orientation.rs", "{ (0.0, travel) } else { (-travel, 0.0) }", "{ (0.0, travel) } else { (-travel, travel) }"),
    ("geometry/orientation.rs", "dx * self.y_dir.x + dy * self.y_dir.y)", "dx * self.y_dir.x - dy * self.y_dir.y)"),
    ("geometry/orientation.rs", "out.reach = travel.intersect(&out.sheet());", "out.reach = travel;"),
    ("geometry/orientation.rs", "if !(p.x.is_finite() && p.y.is_finite())", "if p.x.is_nan()"),
    ("geometry/orientation.rs", "mapped.push(self.to_machine(inside));", "mapped.push(self.to_machine(p));"),
    ("gcode/pen.rs", "if profile.go_home || !falls {", "if !falls {"),
    ("gcode/pen.rs", "pen.s_down < pen.s_up", "pen.s_down > pen.s_up"),
    ("gcode/pen.rs", "if delay > 0.0 {", "if delay >= 0.0 {"),
    ("gcode/pen.rs", "PenState::Up => (pen.z_up, pen.s_up, pen.delay_up)", "PenState::Up => (pen.z_up, pen.s_up, pen.delay_down)"),
    ("gcode/program.rs", "motion.travel_feed >= motion.max_feed", "motion.travel_feed > motion.max_feed"),
    ("gcode/program.rs", "if next != last {", "if true {"),
    ("gcode/program.rs", '["G21", "G90", "G94", "G17", "G54"]', '["G90", "G21", "G94", "G17", "G54"]'),
    ("gcode/check.rs", "const ALLOWED_G: [f64; 8] = [0.0, 1.0, 4.0, 17.0, 21.0, 54.0, 90.0, 94.0];", "const ALLOWED_G: [f64; 9] = [0.0, 1.0, 4.0, 17.0, 21.0, 54.0, 90.0, 94.0, 91.0];"),
    ("gcode/check.rs", "const ALLOWED_M: [f64; 5] = [3.0, 5.0, 7.0, 8.0, 9.0];", "const ALLOWED_M: [f64; 6] = [3.0, 5.0, 7.0, 8.0, 9.0, 30.0];"),
    ("gcode/check.rs", "const LONGEST_LINE: usize = 100;", "const LONGEST_LINE: usize = 200;"),
    ("gcode/check.rs", "const LONGEST_DWELL: f64 = 10.0;", "const LONGEST_DWELL: f64 = 100.0;"),
    ("gcode/check.rs", "const SAME_Z: f64 = 1e-6;", "const SAME_Z: f64 = 1e-2;"),
    ("gcode/check.rs", "if end == signed {\n            return None;", "if end == signed {\n            return Some(words);"),
    ("gcode/check.rs", "Some(slot @ None) => *slot = Some(number),", "Some(slot) => *slot = Some(number),"),
    ("gcode/check.rs", "if !self.envelope.contains(to) {", "if !self.envelope.contains(to) && pen == PenState::Down {"),
    ("gcode/check.rs", "if pen == PenState::Down && motion == Motion::Rapid {", "if false && motion == Motion::Rapid {"),
    ("gcode/check.rs", "} else if c.pen != Some(PenState::Up) {", "} else if c.pen == Some(PenState::Down) {"),
    ("gcode/check.rs", "if z.abs() > pen.z_limit {", "if z > pen.z_limit {"),
    ("gcode/check.rs", "Some(_) if v.x.is_some() || v.y.is_some() => Err(Fault::ZWithOthers),", "Some(_) if v.x.is_some() && v.y.is_some() => Err(Fault::ZWithOthers),"),
    ("gcode/check.rs", "if !(self.millimetres && self.absolute) {", "if !(self.millimetres || self.absolute) {"),
    ("gcode/check.rs", "if motion == Motion::Linear && self.feed <= 0.0 {", "if motion == Motion::Linear && self.feed < 0.0 {"),
    ("gcode/check.rs", "let pen = self.pen.ok_or(Fault::PenUnknown)?;", "let pen = self.pen.unwrap_or(PenState::Up);"),
    ("gcode/check.rs", "!(0.0..=pen.s_max as f64).contains(&s)", "!(0.0..=1000.0).contains(&s)"),
    ("gcode/check.rs", "pen.s_down != 0", "true"),
    ("gcode/check.rs", "if ms.contains(&3.0) || (v.s.is_some() && !off) {", "if ms.contains(&3.0) {"),
    ("gcode/check.rs", "if !(0.0 < feed && feed <= limit) {", "if !(0.0 <= feed && feed <= limit) {"),
    ("gcode/check.rs", "if v.z.is_some() { Z_FEED } else { self.profile.motion.max_feed }", "Z_FEED"),
    ("gcode/check.rs", "return if v.moves() { Err(Fault::DwellMoves) } else { Ok(()) };", "return Ok(());"),
    ("gcode/check.rs", "';' => break,", "';' => {}"),
    ("gcode/check.rs", "up && settled", "up || settled"),
    ("gcode/check.rs", "('\\x1c'..='\\x1f').contains(&c)", "false"),
    ("plotting.rs", "let report = require_safe(&gcode, profile, orientation.reach())?;", "let report = crate::gcode::check_program(&gcode, profile, orientation.reach());"),
    ("plotting.rs", "let ready = prepare_strokes(&on_machine, profile.motion.simplify,", "let ready = prepare_strokes(&on_machine, 0.0,"),
    ("profile/data.rs", "require(z.abs() <= self.z_limit,", "require(z <= self.z_limit,"),
    ("profile/data.rs", "PenMechanism::Z => self.z_up != self.z_down,", "PenMechanism::Z => true,"),
    ("profile/data.rs", "PenMechanism::Spindle => self.s_up != self.s_down,", "PenMechanism::Spindle => true,"),
    ("profile/data.rs", "self.x_dir.is_horizontal() != self.y_dir.is_horizontal()", "true"),
    ("profile/data.rs", "0.0 < feed && feed <= self.max_feed", "0.0 < feed"),
    ("profile/data.rs", "data.axes.check()?;", ""),
    ("profile/data.rs", "finite(name, travel)?;\n            require(0.0 < travel && travel <= 2000.0,", "require(0.0 < travel,"),
    ("profile/plain.rs", 'f.flag("hold_motors", &mut data.hold_motors)?;', ""),
    ("profile/plain.rs", "Self::from_json(merge(self.to_json(), patch))", "Self::from_json(patch.clone())"),
    ("profile/plain.rs", "if self.0.is_empty() {", "if true {"),
    ("profile/store.rs", 'const LATER: [&str; 1] = ["go_home"];', 'const LATER: [&str; 1] = [""];'),
    ("profile/store.rs", "let plain = merge(plain, &Value::Object(unknown.clone()));", "let _ = unknown;"),
    ("profile/store.rs", "fs::rename(&part, &self.path)", "fs::write(&self.path, \"{}\")"),
    ("profile/store.rs", "self.write(&profile, &kept.unknown)?;", ""),
]


def tests(quick):
    try:
        run = subprocess.run(["cargo", "test", "-q", "-p", "vecscribe-machine", "-p", "vecscribe-geometry", *quick], cwd=ROOT, capture_output=True, text=True, timeout=120)
    except subprocess.TimeoutExpired:
        return "hangs"
    if run.returncode == 0:
        return None
    for line in (run.stdout + run.stderr).splitlines():
        if line.startswith("error") and "test failed" not in line:
            return "DOES NOT COMPILE: " + line
        if line.startswith("thread '") or line.strip().endswith("FAILED"):
            return line.split("'")[1] if "'" in line else line
    return "failed"


missed, broken = [], []
if tests([]) is not None:
    sys.exit("the tests fail without any fault")
for n, (name, old, new) in enumerate(FAULTS, 1):
    if WANTED and str(n) not in WANTED:
        continue
    path = SRC / name
    text = path.read_text("utf-8")
    if text.count(old) != 1:
        broken.append((name, old, f"found {text.count(old)} times"))
        continue
    try:
        path.write_text(text.replace(old, new), "utf-8")
        found = tests([])
    finally:
        path.write_text(text, "utf-8")
    if found is None:
        missed.append((name, old, new))
    elif found.startswith("DOES NOT"):
        broken.append((name, old, found))
    print(f"{n:3} {name:24} {found or 'NOT FOUND'}", flush=True)
print(f"{len(FAULTS)} faults, {len(missed)} not found, {len(broken)} could not be tried")
for m in missed + broken:
    print("  ", m)
