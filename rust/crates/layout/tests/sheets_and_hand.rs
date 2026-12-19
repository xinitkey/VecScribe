//! Sheets, styles, and what makes writing look like a hand.

use serde_json::{Map, Value, json};
use vecscribe_geometry::{Point, Stroke, distance};
use vecscribe_layout::hand::{Bend, join};
use vecscribe_layout::{HandStyle, HandStyleData, Reach, SheetSpec, SheetSpecData};
use vecscribe_parts::random::PythonRandom;

fn given(value: Value) -> Map<String, Value> {
    value.as_object().expect("an object").clone()
}

fn sheet(name: &str, overrides: Value) -> SheetSpec {
    SheetSpec::named(name, &given(overrides)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn stroke(points: &[(f64, f64)]) -> Stroke {
    points.iter().map(|&p| p.into()).collect()
}

#[test]
fn every_format_is_a_sheet() {
    for name in SheetSpec::NAMES {
        assert_eq!(sheet(name, json!({})).name, name);
    }
    assert_eq!(sheet("notebook", json!({})), SheetSpec::default());
    let a4 = sheet("a4", json!({}));
    assert_eq!((a4.width, a4.height, a4.cell, a4.line_step, a4.left), (210.0, 297.0, 0.0, 9.0, 25.0));
    let letter = sheet("letter", json!({}));
    assert_eq!((letter.width, letter.height), (215.9, 279.4), "8.5 × 11 inches");
    assert_eq!(
        (letter.cell, letter.line_step, letter.margins(0), letter.top, letter.bottom),
        (0.0, 9.0, (25.0, 15.0), 20.0, 20.0)
    );
}

#[test]
fn margins_may_have_a_fraction_on_every_sheet() {
    for name in SheetSpec::NAMES {
        let s = sheet(name, json!({"left": 12.5, "right": "7.25", "top": null, "skip": 3.9, "mirror": 1}));
        assert_eq!((s.left, s.right, s.skip, s.mirror), (12.5, 7.25, 3, true), "{name}");
        assert_eq!((s.margins(0), s.margins(1), s.margins(2)), ((12.5, 7.25), (7.25, 12.5), (12.5, 7.25)));
    }
}

#[test]
fn sheets_that_cannot_be_are_refused() {
    for overrides in [
        json!({"width": 19.9}),
        json!({"height": 600.5}),
        json!({"cell": 50.5}),
        json!({"cell": -1}),
        json!({"line_step": 1.9}),
        json!({"left": -0.1}),
        json!({"bottom": -1}),
        json!({"skip": 201}),
        json!({"skip": -1}),
        json!({"min_top": -1}),
        json!({"left": 100, "right": 50}),
        json!({"top": 150, "bottom": 50}),
        json!({"grid_x": "nan"}),
        json!({"width": "wide"}),
        json!({"width": []}),
        json!({"colour": 1}),
    ] {
        let found = SheetSpec::named("notebook", &given(overrides.clone()));
        assert!(matches!(&found, Err(e) if e.code() == "SheetError"), "{overrides}: {found:?}");
    }
    assert!(SheetSpec::named("papyrus", &Map::new()).is_err());
    assert!(SheetSpec::new(SheetSpecData { width: f64::INFINITY, ..SheetSpecData::default() }).is_err());
    assert!(SheetSpec::named("notebook", &given(json!({"left": 100, "right": 45}))).is_ok());
}

#[test]
fn what_the_pen_does_not_reach_is_left_free() {
    let s = sheet("notebook", json!({"mirror": true}));
    let s = s.within(Reach { left: 10.0, top: -3.0, right: 150.0, bottom: 190.0 }).expect("room");
    assert_eq!((s.min_left, s.min_top, s.min_right, s.min_bottom), (10.0, 0.0, 15.0, 15.0));
    assert_eq!((s.margins(0), s.margins(1)), ((15.0, 15.0), (10.0, 15.0)));
    let zero = sheet("notebook", json!({"from_zero": true}));
    assert_eq!((zero.margins(0), zero.top_edge()), ((0.0, 8.0), 0.0));
    assert!(s.within(Reach { left: 0.0, top: 0.0, right: 30.0, bottom: 200.0 }).is_err());
}

#[test]
fn styles_have_limits() {
    for (overrides, fits) in [
        (json!({"x_height": 0.8}), true),
        (json!({"x_height": 0.7}), false),
        (json!({"slant": 45}), true),
        (json!({"slant": -30.1}), false),
        (json!({"jitter": 2}), true),
        (json!({"jitter": 2.1}), false),
        (json!({"variety": -0.1}), false),
        (json!({"indent": 61}), false),
        (json!({"word_gap": 0.2}), false),
        (json!({"letter_gap": -0.6}), false),
        (json!({"seed": 12}), true),
        (json!({"seed": "x"}), false),
        (json!({"hand": 1}), false),
    ] {
        assert_eq!(HandStyle::with(&given(overrides.clone())).is_ok(), fits, "{overrides}");
    }
    let still = HandStyle::with(&given(json!({"jitter": 0}))).expect("a style");
    assert_eq!((still.bending(), HandStyle::default().bending()), (0.0, 0.8));
    assert!(HandStyle::new(HandStyleData { slant: f64::NAN, ..HandStyleData::default() }).is_err());
}

#[test]
fn bending_uses_up_the_same_chance_and_does_nothing_without_an_amount() {
    let next = |amount: f64| {
        let mut random = PythonRandom::new(7);
        let bend = Bend::new(&mut random, 1.0, amount);
        (bend.at(Point::new(0.4, -0.6)), random.random())
    };
    assert_eq!(next(0.0).0, Point::new(0.4, -0.6));
    assert_eq!(next(0.0).1, next(1.0).1);
    let moved = distance(next(1.0).0, Point::new(0.4, -0.6));
    assert!(moved > 0.0 && moved < 0.5, "{moved}");
}

#[test]
fn letters_that_run_into_each_other_are_joined() {
    let a = vec![stroke(&[(0.0, 0.0), (1.0, -2.0), (2.0, -0.3), (2.4, -0.3)])];
    let b = vec![stroke(&[(3.0, -0.4), (3.5, -0.4), (4.0, -2.0)])];
    let joined = join(&a, &b, 2.5, 0.0).expect("joined");
    assert_eq!(joined.index, 0);
    assert_eq!(joined.stroke[..4], a[0][..]);
    assert!(joined.stroke.len() >= 7);
    assert!(distance(joined.stroke[joined.stroke.len() - 1], b[0][0]) < 1e-9);
    let turned = vec![a[0].iter().rev().copied().collect()];
    assert_eq!(join(&turned, &b, 2.5, 0.0), Some(joined));
}

#[test]
fn letters_apart_dots_and_rings_stand_alone() {
    let a = vec![stroke(&[(0.0, 0.0), (1.0, -2.0), (2.0, -0.3), (2.4, -0.3)])];
    let far = vec![stroke(&[(6.0, -0.4), (6.5, -0.4), (7.0, -2.0)])];
    let dot = vec![stroke(&[(3.0, -0.4)])];
    let ring = vec![stroke(&[(3.0, -0.4), (4.0, -1.0), (4.0, 0.0), (3.0, -0.4)])];
    let high = vec![stroke(&[(0.0, 0.0), (1.0, -2.4), (2.4, -2.4)])];
    let next = vec![stroke(&[(3.0, -2.4), (3.5, -2.4), (4.0, -2.0)])];
    for (a, b) in [(&a, &far), (&a, &dot), (&a, &ring), (&dot, &a), (&high, &next), (&a, &vec![]), (&vec![], &a)] {
        assert_eq!(join(a, b, 2.5, 0.0), None);
    }
}
