//! Orientation, strokes, programs and the safety check, without the golden files.

use vecscribe_machine::gcode::{build_program, check_program, clean_lines, require_safe};
use vecscribe_machine::geometry::{
    Envelope, Order, Orientation, OutOfBoundsError, Point, Stroke, distance, jog_vector, join_strokes, order_strokes,
    prepare_strokes, simplify, travel_envelope, travel_length,
};
use vecscribe_machine::pens::SheetPens;
use vecscribe_machine::plotting::{PlotError, make_program, make_program_with_pens, rest_of_sheet, rest_of_sheet_with_pens};
use vecscribe_machine::profile::{Axes, Corner, Direction, MachineProfile, Motion, Pen, PenMechanism, ProfileData};

const AREA: Envelope = Envelope { x_min: 0.0, x_max: 300.0, y_min: 0.0, y_max: 300.0 };
const HEAD: &str = "G21\nG90\nG1Z0F500\n";
const TAIL: &str = "\nG1Z0F500\n";

fn profile(change: impl FnOnce(&mut ProfileData)) -> MachineProfile {
    let mut data = ProfileData::default();
    change(&mut data);
    MachineProfile::new(data).expect("a valid profile")
}

fn spindle() -> MachineProfile {
    profile(|d| d.pen = Pen { mechanism: PenMechanism::Spindle, s_up: 5, s_down: 20, ..Pen::default() })
}

fn stroke(points: &[(f64, f64)]) -> Stroke {
    points.iter().map(|&p| p.into()).collect()
}

fn violations(gcode: &str, profile: &MachineProfile, area: Envelope) -> Vec<String> {
    check_program(gcode, profile, area).violations.iter().map(ToString::to_string).collect()
}

/// Numbers that look random, always the same ones.
struct Numbers(u64);

impl Numbers {
    fn within(&mut self, lo: f64, hi: f64) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        lo + (hi - lo) * ((self.0 >> 33) as f64 / f64::from(1_u32 << 31))
    }

    fn count(&mut self, lo: usize, hi: usize) -> usize {
        self.within(lo as f64, (hi + 1) as f64) as usize
    }

    fn stroke(&mut self, width: f64, height: f64, points: usize) -> Stroke {
        (0..points).map(|_| Point::new(self.within(0.0, width), self.within(0.0, height))).collect()
    }
}

fn every_wiring() -> Vec<Axes> {
    let corners = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];
    let (flat, steep) = ([Direction::Right, Direction::Left], [Direction::Up, Direction::Down]);
    let mut out = Vec::new();
    for corner in corners {
        for a in flat {
            for b in steep {
                for (x_dir, y_dir) in [(a, b), (b, a)] {
                    out.push(Axes { corner, x_dir, y_dir, calibrated: false });
                }
            }
        }
    }
    out
}

#[test]
fn every_wiring_maps_the_sheet_inside_the_travel() {
    for axes in every_wiring() {
        let p = profile(|d| d.axes = axes.clone());
        let o = Orientation::new(&p, 165.0, 205.0).expect("a sheet");
        for at in [(0.0, 0.0), (165.0, 0.0), (165.0, 205.0), (0.0, 205.0), (40.5, 12.25)].map(Point::from) {
            let there = o.to_machine(at);
            assert!(o.travel().contains(there), "{axes:?} {at:?}");
            assert!(distance(o.to_sheet(there), at) < 1e-9, "{axes:?} {at:?}");
        }
        let corner =
            Point::new(if axes.corner.is_right() { 165.0 } else { 0.0 }, if axes.corner.is_bottom() { 205.0 } else { 0.0 });
        assert_eq!(distance(o.to_machine(corner), Point::ORIGIN), 0.0, "{axes:?}");
    }
}

#[test]
fn a_jog_moves_the_pen_where_it_was_asked_to() {
    for axes in every_wiring() {
        let o = Orientation::new(&profile(|d| d.axes = axes.clone()), 165.0, 205.0).expect("a sheet");
        let start = o.to_machine(Point::new(80.0, 100.0));
        for direction in [Direction::Right, Direction::Left, Direction::Up, Direction::Down] {
            let by = jog_vector(&axes, direction, 10.0);
            let at = o.to_sheet(Point::new(start.x + by.x, start.y + by.y));
            let v = direction.vector();
            assert!(distance(at, Point::new(80.0 + 10.0 * v.x, 100.0 + 10.0 * v.y)) < 1e-9, "{axes:?} {direction:?}");
        }
    }
}

#[test]
fn the_travel_is_negative_where_an_axis_points_off_the_sheet() {
    let axes = Axes { corner: Corner::TopRight, ..Axes::default() };
    let e = travel_envelope(&axes, 200.0, 100.0);
    assert_eq!(e, Envelope { x_min: -200.0, x_max: 0.0, y_min: 0.0, y_max: 100.0 });
}

#[test]
fn a_sheet_larger_than_the_travel_is_used_where_the_pen_reaches() {
    let p = profile(|d| (d.travel_x, d.travel_y) = (100.0, 80.0));
    let o = Orientation::new(&p, 165.0, 205.0).expect("a sheet");
    let reach = o.reach_on_sheet();
    assert_eq!((reach.left, reach.top, reach.right, reach.bottom), (0.0, 0.0, 100.0, 80.0));
    assert!(o.strokes_to_machine(&[stroke(&[(0.0, 0.0), (100.0, 80.0)])]).is_ok());
    let refused = o.strokes_to_machine(&[stroke(&[(0.0, 0.0), (101.5, 80.0)])]).expect_err("out of reach");
    assert_eq!(
        refused.to_string(),
        "the drawing runs 1.5 mm out of reach: on the 165x205 mm sheet the pen gets to x 0..100, y 0..80 mm"
    );
}

#[test]
fn what_is_off_the_sheet_is_refused_and_not_clamped() {
    let o = Orientation::new(&MachineProfile::default(), 165.0, 205.0).expect("a sheet");
    for bad in [(-0.06, 5.0), (165.06, 5.0), (5.0, -0.06), (5.0, 205.06), (f64::NAN, 1.0), (1.0, f64::INFINITY)] {
        assert!(o.strokes_to_machine(&[stroke(&[(1.0, 1.0), bad])]).is_err(), "{bad:?}");
    }
    for bad in [(f64::NAN, 1.0), (1.0, f64::NAN), (f64::INFINITY, 1.0), (1.0, f64::NEG_INFINITY)] {
        assert_eq!(o.strokes_to_machine(&[stroke(&[bad])]), Err(OutOfBoundsError::NotANumber), "{bad:?}");
    }
    let edge = o.strokes_to_machine(&[stroke(&[(-0.04, 205.04)])]).expect("a rounding error");
    assert_eq!(edge, [stroke(&[(0.0, 205.0)])]);
    for size in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert_eq!(Orientation::new(&MachineProfile::default(), size, 10.0), Err(OutOfBoundsError::NoSheet));
    }
}

#[test]
fn simplifying_stays_within_the_tolerance() {
    let mut numbers = Numbers(5);
    for _ in 0..50 {
        let mut raw = vec![Point::new(10.0, 10.0)];
        for _ in 0..60 {
            let at = raw[raw.len() - 1];
            raw.push(Point::new(at.x + numbers.within(0.0, 0.4), at.y + numbers.within(-0.2, 0.2)));
        }
        let simple = simplify(&raw, 0.5);
        assert!(simple.len() < raw.len() && simple.first() == raw.first() && simple.last() == raw.last());
        for &p in &raw {
            let off = simple.windows(2).map(|w| to_segment(p, w[0], w[1])).fold(f64::INFINITY, f64::min);
            assert!(off <= 0.5 + 1e-9, "{off}");
        }
    }
}

fn to_segment(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let length = dx * dx + dy * dy;
    let t = if length == 0.0 { 0.0 } else { (((p.x - a.x) * dx + (p.y - a.y) * dy) / length).clamp(0.0, 1.0) };
    distance(p, Point::new(a.x + t * dx, a.y + t * dy))
}

#[test]
fn simplifying_drops_repeats_and_keeps_dots() {
    assert_eq!(simplify(&stroke(&[(1.0, 1.0), (1.0, 1.0), (2.0, 2.0)]), 0.0), stroke(&[(1.0, 1.0), (2.0, 2.0)]));
    assert_eq!(simplify(&stroke(&[(1.0, 1.0), (1.0, 1.0)]), 0.1), stroke(&[(1.0, 1.0)]));
    assert!(simplify(&[], 0.1).is_empty());
}

#[test]
fn ordering_keeps_all_ink_and_never_gets_longer() {
    let mut numbers = Numbers(2);
    for _ in 0..30 {
        let strokes: Vec<Stroke> = (0..numbers.count(0, 60)).map(|_| numbers.stroke(200.0, 200.0, 3)).collect();
        let ordered = order_strokes(&strokes, Point::ORIGIN);
        let same_way = |s: &Stroke| {
            let mut back = s.clone();
            back.reverse();
            if (s[0].x, s[0].y) < (back[0].x, back[0].y) { s.clone() } else { back }
        };
        let sorted = |list: &[Stroke]| {
            let mut out: Vec<Stroke> = list.iter().map(same_way).collect();
            out.sort_by(|a, b| (a[0].x, a[0].y).partial_cmp(&(b[0].x, b[0].y)).expect("numbers"));
            out
        };
        assert_eq!(sorted(&ordered), sorted(&strokes));
        assert!(travel_length(&ordered, Point::ORIGIN) <= travel_length(&strokes, Point::ORIGIN) + 1e-9);
    }
}

#[test]
fn text_is_written_in_reading_order() {
    let lines: Vec<Stroke> = (0..5)
        .flat_map(|row| (0..20).map(move |c| (f64::from(c) * 5.0, f64::from(row) * 10.0)))
        .map(|(x, y)| stroke(&[(x, y), (x + 2.0, y + 3.0)]))
        .collect();
    let rows: Vec<f64> = order_strokes(&lines, Point::ORIGIN).iter().map(|s| (s[0].y / 10.0).floor()).collect();
    assert!(rows.is_sorted(), "{rows:?}");
}

#[test]
fn ordering_works_from_far_outside_and_never_hangs() {
    let strokes = [stroke(&[(0.0, 0.0), (1.0, 0.0)]), stroke(&[(50.0, 0.0), (51.0, 0.0)]), stroke(&[(900.0, 900.0)])];
    assert_eq!(order_strokes(&strokes, Point::new(-5000.0, 7000.0)).len(), 3);
    let far = [stroke(&[(1e300, 0.0)]), stroke(&[(-1e300, 5.0)]), stroke(&[(0.0, 0.0)])];
    assert_eq!(order_strokes(&far, Point::ORIGIN).len(), 3);
    assert_eq!(order_strokes(&[vec![], stroke(&[(1.0, 1.0)]), vec![]], Point::ORIGIN).len(), 1);
}

#[test]
fn only_touching_ends_are_joined_and_dots_stay_dots() {
    let a = stroke(&[(0.0, 0.0), (1.0, 0.0)]);
    let near = stroke(&[(1.1, 0.0), (2.0, 0.0)]);
    let joined = join_strokes(vec![a.clone(), near.clone()], 0.12);
    assert_eq!(joined, [stroke(&[(0.0, 0.0), (1.0, 0.0), (1.1, 0.0), (2.0, 0.0)])]);
    assert_eq!(join_strokes(vec![a.clone(), near.clone()], 0.05), [a.clone(), near]);
    let exact = stroke(&[(1.0, 0.0), (3.0, 0.0)]);
    assert_eq!(join_strokes(vec![a.clone(), exact], 0.12), [stroke(&[(0.0, 0.0), (1.0, 0.0), (3.0, 0.0)])]);
    let dot = stroke(&[(1.0, 0.0)]);
    assert_eq!(join_strokes(vec![a.clone(), dot.clone()], 0.12), [a.clone(), dot.clone()]);
    assert_eq!(join_strokes(vec![dot.clone(), a.clone()], 2.0), [dot, a.clone()]);
    let just = stroke(&[(1.5, 0.0), (3.0, 0.0)]);
    assert_eq!(join_strokes(vec![a, just], 0.5).len(), 1);
}

#[test]
fn strokes_as_given_are_neither_joined_nor_reversed() {
    let strokes = [stroke(&[(9.0, 9.0), (1.0, 0.0)]), stroke(&[(1.0, 0.0), (0.0, 0.0)]), vec![]];
    assert_eq!(prepare_strokes(&strokes, 0.04, 0.12, Order::AsGiven), strokes[..2]);
}

#[test]
fn programs_begin_and_end_safely() {
    let square = [stroke(&[(10.0, 10.0), (50.0, 10.0), (50.0, 50.0), (10.0, 10.0)])];
    for p in [MachineProfile::default(), spindle()] {
        let gcode = build_program(&square, &p);
        let report = require_safe(&gcode, &p, AREA).expect("a safe program");
        assert_eq!(report.strokes, 1);
        let lines: Vec<&str> = gcode.lines().collect();
        assert_eq!(lines[..5], ["G21", "G90", "G94", "G17", "G54"]);
        assert_eq!(lines[lines.len() - 3..], ["G0X0Y0", "M5", "G4P0.01"]);
    }
}

#[test]
fn a_pen_that_would_fall_stays_up_when_the_carriage_does_not_go_home() {
    let dot = [stroke(&[(5.0, 5.0)])];
    let end = |p: &MachineProfile| build_program(&dot, p).lines().rev().take(4).map(str::to_owned).collect::<Vec<_>>();
    let falling = profile(|d| {
        d.go_home = false;
        d.pen = Pen { mechanism: PenMechanism::Spindle, s_up: 25, s_down: 0, ..Pen::default() };
    });
    assert_eq!(end(&falling), ["G4P0.01", "G4P0.2", "M3S25", "G90"]);
    let safe = profile(|d| {
        d.go_home = false;
        d.pen = Pen { mechanism: PenMechanism::Spindle, s_up: 5, s_down: 20, ..Pen::default() };
    });
    assert_eq!(end(&safe), ["G4P0.01", "M5", "G4P0.2", "M3S5"]);
}

#[test]
fn a_slow_travel_uses_g1_and_the_drawing_feed_comes_back() {
    let strokes = [stroke(&[(0.0, 0.0), (5.0, 0.0)]), stroke(&[(9.0, 9.0), (9.0, 12.0)])];
    let slow = build_program(&strokes, &MachineProfile::default());
    assert!(slow.contains("G1X9Y9F4000") && slow.contains("G1X9Y12F2000"), "{slow}");
    let fast = profile(|d| d.motion = Motion { travel_feed: 5000.0, ..Motion::default() });
    assert!(build_program(&strokes, &fast).contains("G0X9Y9\n"));
}

#[test]
fn lines_are_short_and_have_no_negative_zero() {
    let mut numbers = Numbers(1);
    let raw: Stroke = (0..500).map(|_| Point::new(numbers.within(-0.004, 300.0), numbers.within(-0.004, 300.0))).collect();
    let gcode = build_program(&[raw, stroke(&[(-0.001, -0.001)])], &MachineProfile::default());
    assert!(gcode.lines().all(|line| line.len() <= 24 && !line.ends_with("-0") && !line.contains("-0Y")));
}

#[test]
fn every_random_drawing_is_accepted() {
    let mut numbers = Numbers(3);
    for axes in every_wiring() {
        let p = profile(|d| d.axes = axes.clone());
        let strokes: Vec<Stroke> = (0..30)
            .map(|_| {
                let points = numbers.count(1, 6);
                numbers.stroke(165.0, 205.0, points)
            })
            .collect();
        let program = make_program(&strokes, 165.0, 205.0, &p, Order::Best).unwrap_or_else(|e| panic!("{axes:?}: {e}"));
        assert!(program.report().is_ok() && program.gcode().ends_with("G4P0.01\n"));
    }
}

#[test]
fn a_drawing_that_does_not_fit_gives_no_program() {
    let off = [stroke(&[(10.0, 10.0), (170.0, 10.0)])];
    let found = make_program(&off, 165.0, 205.0, &MachineProfile::default(), Order::Best);
    assert!(matches!(found, Err(PlotError::OutOfBounds(OutOfBoundsError::OutOfReach { .. }))), "{found:?}");
}

#[test]
fn a_program_the_check_refuses_is_never_given_back() {
    // a feed that is written as 0
    let slow = profile(|d| d.motion = Motion { draw_feed: 0.3, ..Motion::default() });
    let found = make_program(&[stroke(&[(1.0, 1.0), (2.0, 2.0)])], 165.0, 205.0, &slow, Order::Best);
    assert!(matches!(&found, Err(PlotError::Unsafe(e)) if e.to_string().contains("feed must be within")), "{found:?}");
}

#[test]
fn dangerous_lines_are_refused() {
    let long = format!("G0X{}Y0", "1".repeat(120));
    for (body, why) in [
        ("G0X301Y0", "outside"),
        ("G0X0Y-0.5", "outside"),
        ("G1Z11F500", "Z must be"),
        ("G1Z-11F500", "Z must be"),
        ("G1X1Z0F500", "on its own"),
        ("G1Y1Z0F500", "on its own"),
        ("G1Z0.001F500\nG0X1Y1", "rapid move with the pen down"),
        ("G0X1Y1\nG1Z2F500\nG0X5Y5", "rapid move with the pen down"),
        ("G0X1Y1Z1", "on its own"),
        ("G0X1Y1\nG1X2Y2F9000", "feed must be"),
        ("G0X1Y1\nG1X2Y2F0", "feed must be"),
        ("G91\nG0X1Y1", "G91 is not allowed"),
        ("G2X1Y1I5J5F100", "not allowed"),
        ("G92X0Y0", "G92 is not allowed"),
        ("G10L2P1X0", "not allowed"),
        ("G28", "G28 is not allowed"),
        ("G53G0X1Y1", "G53 is not allowed"),
        ("$H", "not a plain"),
        ("$J=G91X10F100", "not a plain"),
        ("G0X1Y1!", "not a plain"),
        ("G0X1Y1\u{18}", "not a plain"),
        ("G0Xé1Y1", "not a plain"),
        ("M3S26", "S must be"),
        ("M30", "M30 is not allowed"),
        ("G4P60", "dwell"),
        ("G4P-1", "dwell"),
        ("G4", "dwell"),
        ("G4P1X5", "cannot carry"),
        ("G0X5", "both X and Y"),
        ("G0X1Y1X2", "not allowed"),
        (long.as_str(), "longer than"),
    ] {
        let found = violations(&format!("{HEAD}{body}{TAIL}"), &MachineProfile::default(), AREA);
        assert!(found.iter().any(|v| v.contains(why)), "{body:?}: {found:?}");
    }
}

#[test]
fn whole_programs_have_rules() {
    for (gcode, why) in [
        ("", "the program is empty"),
        ("G0X1Y1", "before G21 and G90"),
        ("G20\nG90\nG0X1Y1", "G20 is not allowed"),
        ("G21\nG90\nG0X1Y1\nG1Z0F500", "before the pen was raised"),
        ("G21\nG90\nG1Z0F500\nG0X1Y1\nG1Z2F500\nG1X2Y2F900", "does not end with the pen up"),
        ("G21\nG90\nZ0", "without G0 or G1"),
        ("G21\nG90\nG1Z0", "without a feed"),
    ] {
        let found = violations(gcode, &MachineProfile::default(), AREA);
        assert!(found.iter().any(|v| v.contains(why)), "{gcode:?}: {found:?}");
    }
    assert!(violations("G21\nG90\nG1Z0F500\nX1Y1", &MachineProfile::default(), AREA).is_empty());
    let many = violations(&format!("{HEAD}{}{TAIL}", "G28\n".repeat(40)), &MachineProfile::default(), AREA);
    assert_eq!(many.len(), 20);
}

#[test]
fn the_check_follows_the_envelope_and_the_spindle() {
    let negative = Envelope { x_min: -300.0, x_max: 0.0, ..AREA };
    let gcode = format!("{HEAD}G0X-10Y10{TAIL}");
    let fresh = MachineProfile::default();
    assert!(!violations(&gcode, &fresh, AREA).is_empty() && violations(&gcode, &fresh, negative).is_empty());
    let head = "G21\nG90\nM3S5\nG0X1Y1\n";
    let found = |body: &str| violations(&format!("{head}{body}"), &spindle(), AREA);
    assert!(found("M3S20\nG1X2Y2F900\nM3S5").is_empty());
    assert!(found("M3S20\nG1X2Y2F900\nM5").is_empty());
    assert!(found("M3S20\nG0X2Y2\nM3S5").iter().any(|v| v.contains("rapid")));
    assert!(found("S20\nG1X2Y2F900").iter().any(|v| v.contains("pen up")));
    assert!(found("M3").iter().any(|v| v.contains("needs an S")));
    // without a signal this pen falls
    let falling = profile(|d| d.pen = Pen { mechanism: PenMechanism::Spindle, s_up: 25, s_down: 0, ..Pen::default() });
    let left = violations("G21\nG90\nM3S25\nG0X1Y1\nM3S0\nG1X2Y2F900\nM5", &falling, AREA);
    assert!(left.iter().any(|v| v.contains("does not end with the pen up")), "{left:?}");
}

#[test]
fn comments_blank_lines_and_spaces_are_left_out() {
    assert_eq!(clean_lines("; a\n(b) G21 (c)\n\n g90 ; d\n%\n"), ["G21", "G90"]);
    assert_eq!(clean_lines("G0(X9;)X1\u{a0}Y1\x1fF2\r\nG4 (open\u{2028}m5"), ["G0X1Y1F2", "G4(OPEN", "M5"]);
}

#[test]
fn a_refusal_names_the_line() {
    let refused = require_safe(&format!("{HEAD}G0X999Y0{TAIL}"), &MachineProfile::default(), AREA).expect_err("outside");
    assert_eq!(refused.to_string(), "line 4 (G0X999Y0): outside the allowed area (X 0..300, Y 0..300 mm)");
    let many = require_safe(&format!("{HEAD}{}{TAIL}", "G28\n".repeat(5)), &MachineProfile::default(), AREA);
    assert!(many.expect_err("forbidden").to_string().ends_with("; and 2 more"));
}

// ---- several pens ----------------------------------------------------------------------------------------------- //

/// Does what a program says and nothing else, and refuses what must never happen at the plotter. What each pen writes, in
/// the order they are put in; 0 stands for the one that was in the holder.
fn played(gcode: &str, profile: &MachineProfile, area: Envelope) -> Vec<(u8, Vec<Stroke>)> {
    let pen = &profile.pen;
    let (mut out, mut at, mut up) = (vec![(0, Vec::<Stroke>::new())], None::<Point>, None::<bool>);
    let mut before = String::new();
    for line in gcode.lines().filter(|line| !line.starts_with('(')) {
        let value = |letter: char| -> Option<f64> {
            let from = line.find(letter)? + 1;
            let end = line[from..].find(|c: char| c.is_ascii_uppercase()).map_or(line.len(), |n| from + n);
            line[from..end].parse().ok()
        };
        if let Some(said) = line.strip_prefix("M0 (pen ") {
            assert_eq!((up, at, before.as_str()), (Some(true), Some(Point::ORIGIN), "G4P0.01"), "it waits at the zero, at rest");
            out.push((said[..1].parse().expect("a pen"), Vec::new()));
            up = None; // the new one may be longer
        } else if line.starts_with("M3S") || line.contains('Z') {
            let raised = if line.starts_with("M3S") { pen.s_up as f64 } else { pen.z_up };
            up = Some(value('Z').or(value('S')) == Some(raised));
            if let (Some(false), Some(at)) = (up, at) {
                out.last_mut().expect("a pen").1.push(vec![at]);
            }
        } else if line.contains('X') || line.contains('Y') {
            let from = at.unwrap_or(Point::ORIGIN);
            let to = Point::new(value('X').unwrap_or(from.x), value('Y').unwrap_or(from.y));
            assert!(area.contains(to), "{line} leaves the field");
            if !up.expect("nothing travels before the pen is raised") {
                assert!(!line.starts_with("G0"), "{line} is a travel with the pen down");
                out.last_mut().and_then(|pen| pen.1.last_mut()).expect("a stroke").push(to);
            }
            at = Some(to);
        }
        line.clone_into(&mut before);
    }
    assert_eq!(up, Some(true), "it ends with the pen up");
    out
}

fn every_pen() -> Vec<MachineProfile> {
    let falling = profile(|d| {
        d.go_home = false;
        d.pen = Pen { mechanism: PenMechanism::Spindle, s_up: 25, s_down: 0, ..Pen::default() };
    });
    vec![MachineProfile::default(), spindle(), falling]
}

fn only<'s>(strokes: &'s [Stroke], pens: &SheetPens, pen: u8) -> Vec<Stroke> {
    let mine = |(n, _): &(usize, &'s Stroke)| pens.of(*n) == pen;
    strokes.iter().enumerate().filter(mine).map(|(_, stroke)| stroke.clone()).collect()
}

#[test]
fn a_sheet_for_one_pen_is_the_same_program_whichever_pen_it_is() {
    let mut numbers = Numbers(7);
    let strokes: Vec<Stroke> = (0..40).map(|_| numbers.stroke(165.0, 205.0, 4)).collect();
    for p in every_pen() {
        for order in [Order::Best, Order::AsGiven] {
            let plain = make_program(&strokes, 165.0, 205.0, &p, order).expect("a program");
            for (pen, in_holder) in [(1, None), (1, Some(1)), (3, None), (3, Some(3))] {
                let pens = SheetPens::new(vec![pen; strokes.len()], vec!["black".to_owned()]);
                let one = make_program_with_pens(&strokes, &pens, in_holder, 165.0, 205.0, &p, order).expect("a program");
                assert_eq!((one.gcode(), one.report()), (plain.gcode(), plain.report()), "pen {pen}, {in_holder:?} there");
                let rest = rest_of_sheet_with_pens(&strokes, &pens, in_holder, 165.0, 205.0, &p).expect("a program");
                assert_eq!(rest.gcode(), rest_of_sheet(&strokes, 165.0, 205.0, &p).expect("a program").gcode());
            }
        }
    }
}

#[test]
fn every_pen_writes_what_a_sheet_of_its_own_would_hold_and_is_changed_safely() {
    let mut numbers = Numbers(11);
    for p in every_pen() {
        for axes in every_wiring() {
            let p = MachineProfile::new(ProfileData { axes, ..(*p).clone() }).expect("a profile");
            let reach = Orientation::new(&p, 165.0, 205.0).expect("a sheet").reach();
            let strokes: Vec<Stroke> = (0..30).map(|_| numbers.stroke(165.0, 205.0, 3)).collect();
            let of: Vec<u8> = strokes.iter().map(|_| numbers.count(1, 4).min(4) as u8).collect();
            let pens = SheetPens::new(of, ["black", "blue", "", "green"].map(str::to_owned).to_vec());
            let program = make_program_with_pens(&strokes, &pens, Some(3), 165.0, 205.0, &p, Order::Best).expect("a program");
            let written = played(program.gcode(), &p, reach);
            assert_eq!(written.iter().map(|(pen, _)| *pen).collect::<Vec<_>>(), [0, 1, 2, 4], "pen 3 was there");
            assert_eq!((program.report().stops, program.report().is_ok()), (3, true));
            for (pen, got) in written {
                let mine = only(&strokes, &pens, if pen == 0 { 3 } else { pen });
                let alone = make_program(&mine, 165.0, 205.0, &p, Order::Best).expect("a program");
                assert_eq!(got, played(alone.gcode(), &p, reach)[0].1, "pen {pen}");
            }
        }
    }
}

#[test]
fn a_program_for_several_pens_names_them_and_waits_at_the_zero() {
    let strokes = [stroke(&[(10.0, 10.0), (20.0, 10.0)]), stroke(&[(20.0, 10.0), (30.0, 10.0)])]; // they touch
    let pens = SheetPens::new(vec![2, 1], vec!["black 0.5".to_owned(), "синяя".to_owned()]);
    let program = make_program_with_pens(&strokes, &pens, None, 165.0, 205.0, &MachineProfile::default(), Order::Best);
    let program = program.expect("a program");
    let lines: Vec<&str> = program.gcode().lines().collect();
    assert_eq!(lines[..2], ["(pen 1: black 0.5)", "G21"]);
    let stop = lines.iter().position(|line| line.starts_with("M0")).expect("a stop");
    assert_eq!(lines[stop - 4..stop + 2], ["G1Z0F500", "G4P0.2", "G0X0Y0", "G4P0.01", "M0 (pen 2)", "G1Z0F500"]);
    assert_eq!((program.report().strokes, program.report().stops), (2, 1), "strokes of two pens are not joined");
    assert_eq!((program.pen_at(1), program.pen_at(lines.len())), (1, 2));
}

#[test]
fn a_pen_that_is_not_in_the_holder_is_asked_for_before_the_first_stroke() {
    let strokes = [stroke(&[(10.0, 10.0), (20.0, 10.0)]), stroke(&[(20.0, 30.0), (30.0, 30.0)])];
    let p = MachineProfile::default();
    let pens = SheetPens::new(vec![2, 4], Vec::new());
    let reach = Orientation::new(&p, 165.0, 205.0).expect("a sheet").reach();
    let asked = |gcode: &str| played(gcode, &p, reach).iter().map(|(pen, s)| (*pen, s.len())).collect::<Vec<_>>();
    let sheet = |held| make_program_with_pens(&strokes, &pens, held, 165.0, 205.0, &p, Order::Best).expect("a program");
    let rest = |held| rest_of_sheet_with_pens(&strokes, &pens, held, 165.0, 205.0, &p).expect("a program");
    for held in [Some(0), Some(1), Some(3)] {
        assert_eq!(asked(sheet(held).gcode()), [(0, 0), (2, 1), (4, 1)], "{held:?}");
        assert_eq!(asked(rest(held).gcode()), [(0, 0), (2, 1), (4, 1)], "{held:?}");
    }
    assert_eq!(asked(sheet(Some(4)).gcode()), [(0, 1), (2, 1)]);
    assert_eq!(asked(rest(Some(2)).gcode()), [(0, 1), (4, 1)]);
    assert_eq!(asked(rest(Some(4)).gcode()), [(0, 0), (2, 1), (4, 1)], "the rest keeps its order");
}

#[test]
fn a_stop_is_only_taken_as_we_write_it_and_with_the_pen_up() {
    let p = MachineProfile::default();
    let good = format!("{HEAD}G0X1Y1\nM0 (pen 2: blue)\nG1Z0F500\nG0X5Y5{TAIL}");
    assert!(violations(&good, &p, AREA).is_empty());
    let said = |gcode: &str| violations(gcode, &p, AREA).join("; ");
    for bare in ["M0", "M0 (pen 9)", "M0 (change it)", "M0 G0X1Y1 (pen 2)", "M00 (pen 2)", "M1 (pen 2)", "M2", "M30"] {
        let told = said(&good.replace("M0 (pen 2: blue)", bare));
        assert!(told.contains("is not allowed"), "{bare}: {told}");
    }
    let unraised = said(&good.replace("blue)\nG1Z0F500\n", "blue)\n"));
    assert!(unraised.contains("line 6"), "the new pen travels before it is raised: {unraised}");
    let down = said(&good.replace("M0 (pen", "G1Z4F500\nM0 (pen"));
    assert!(down.contains("before it was raised"), "{down}");
    let last = said(&format!("{HEAD}G0X1Y1\nM0 (pen 2)\n"));
    assert!(last.contains("does not end with the pen up"), "{last}");
}
