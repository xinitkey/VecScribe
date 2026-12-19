//! Graphs: what the golden files and the random comparison with Python do not say outright.

use std::sync::Arc;

use vecscribe_fonts::{FontLibrary, StrokeFont};
use vecscribe_geometry::Point;
use vecscribe_pictures::graph::draw_graph;
use vecscribe_pictures::lettering::dashed;

fn fonts() -> Vec<Arc<StrokeFont>> {
    FontLibrary::new("no such folder").chain(None).expect("the fonts of the program")
}

#[test]
fn a_graph_takes_the_room_it_is_given() {
    let drawn = draw_graph(b"y = x^2/4 - 1\nx: -4..4", &fonts(), 100.0, 70.0, false, None).expect("a graph");
    assert_eq!((drawn.width, drawn.height), (100.0, 70.0));
    assert!(drawn.missing.is_empty());
    // as in Python, a point may stand a rounding error beyond the edge
    let inside = |p: &Point| (-1e-9..=100.0 + 1e-9).contains(&p.x) && (-1e-9..=70.0 + 1e-9).contains(&p.y);
    assert!(drawn.strokes.iter().flatten().all(inside));
    let smaller = draw_graph(b"y = x^2/4 - 1\nwidth = 60", &fonts(), 100.0, 70.0, false, None).expect("a graph");
    assert_eq!((smaller.width, smaller.height), (60.0, 42.0));
}

#[test]
fn what_cannot_be_drawn_is_refused_with_its_line() {
    let refused = |text: &str, width: f64| draw_graph(text.as_bytes(), &fonts(), width, 70.0, false, None).err();
    let e = refused("y = x^2\nчто-то", 100.0).expect("a refusal");
    assert_eq!(
        (e.code.as_str(), e.values["line"].as_u64(), e.values["reason"].as_str()),
        ("graph_formula", Some(2), Some("unknown"))
    );
    assert_eq!(e.message, "graph, line 2: neither a function nor a range nor points: write y = x^2, x: -5..5 or (1; 2)");
    assert_eq!(refused("y = sin(", 100.0).map(|e| e.values["reason"].clone()), Some("end".into()));
    assert_eq!(refused("x: 5..1\ny = x", 100.0).map(|e| e.values["reason"].clone()), Some("range".into()));
    assert_eq!(refused("\n  \n", 100.0).map(|e| e.code), Some("graph_empty".to_owned()));
    assert_eq!(refused("y = x", 12.0).map(|e| e.code), Some("graph_small".to_owned()));
    assert_eq!(refused("y = sqrt(x)\nx: -5..-1", 100.0).map(|e| e.code), Some("graph_nothing".to_owned()));
}

#[test]
fn dashes_take_turns_with_gaps() {
    let line = [Point::new(0.0, 0.0), Point::new(10.0, 0.0)];
    let dashes = dashed(&line, &[3.0, 1.5], 0.0);
    let spans: Vec<(f64, f64)> = dashes.iter().map(|d| (d[0].x, d[d.len() - 1].x)).collect();
    assert_eq!(spans, [(0.0, 3.0), (4.5, 7.5), (9.0, 10.0)]);
    assert_eq!(dashed(&line, &[3.0, 0.1], 0.0), [line.to_vec()], "gaps too small to show are none");
}
