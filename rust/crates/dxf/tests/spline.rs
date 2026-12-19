//! The paths of random SPLINE entities, bit for bit as ezdxf makes them.
//!
//! `VECSCRIBE_DXF_SPLINES` names the JSON file `dump_splines.py` writes; without it the test does nothing.

use serde_json::Value;
use vecscribe_dxf::doc::Spline;
use vecscribe_dxf::math::{Vec3, Z_AXIS};
use vecscribe_dxf::path::Command;
use vecscribe_dxf::spline::spline_path;

fn num(v: &Value) -> f64 {
    v.as_str().and_then(|s| s.parse().ok()).expect("a number as its repr")
}

fn vec3(v: &Value) -> Vec3 {
    let a = v.as_array().expect("a point");
    Vec3::new(num(&a[0]), num(&a[1]), num(&a[2]))
}

fn list<T>(v: &Value, f: fn(&Value) -> T) -> Vec<T> {
    v.as_array().expect("a list").iter().map(f).collect()
}

fn bits(p: Vec3) -> [u64; 3] {
    [p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]
}

#[test]
fn splines_match_ezdxf() {
    let Ok(file) = std::env::var("VECSCRIBE_DXF_SPLINES") else { return };
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(file).expect("the dump")).expect("JSON");
    let (mut same, mut differ) = (0, Vec::new());
    for (n, case) in cases.iter().enumerate() {
        let s = &case["spline"];
        let sp = Spline {
            flags: 0,
            degree: s["degree"].as_i64().expect("degree"),
            knots: list(&s["knots"], num),
            weights: list(&s["weights"], num),
            control_points: list(&s["control_points"], vec3),
            fit_points: list(&s["fit_points"], vec3),
            start_tangent: None,
            end_tangent: None,
            knot_tolerance: num(&s["knot_tolerance"]),
            extrusion: Z_AXIS,
        };
        let got = spline_path(&sp);
        let result = &case["result"];
        let ok = match (&got, result.get("ok"), result.get("err")) {
            (Ok(path), Some(want), _) => {
                let commands: Vec<&str> = path
                    .commands()
                    .iter()
                    .map(|c| match c {
                        Command::LineTo => "LINE_TO",
                        Command::MoveTo => "MOVE_TO",
                        Command::Curve3To => "CURVE3_TO",
                        Command::Curve4To => "CURVE4_TO",
                    })
                    .collect();
                let want_commands: Vec<&str> =
                    want["commands"].as_array().expect("commands").iter().map(|c| c.as_str().expect("a command")).collect();
                bits(path.start()) == bits(vec3(&want["start"]))
                    && commands == want_commands
                    && path.control_vertices().into_iter().map(bits).collect::<Vec<_>>()
                        == list(&want["vertices"], vec3).into_iter().map(bits).collect::<Vec<_>>()
            }
            (Err((name, message)), _, Some(err)) => err[0] == name.as_str() && err[1] == message.as_str(),
            _ => false,
        };
        if ok {
            same += 1;
        } else {
            let fit = sp.fit_points.len();
            differ.push(format!(
                "#{n}: degree {} cps {} fit {fit} knots {} weights {}: got {:?}, want {result}",
                sp.degree,
                sp.control_points.len(),
                sp.knots.len(),
                sp.weights.len(),
                got.as_ref().map(|p| p.control_vertices().len())
            ));
        }
    }
    for d in differ.iter().take(12) {
        println!("{d}");
    }
    println!("{same} of {} the same", cases.len());
    assert!(differ.is_empty(), "{} splines differ", differ.len());
}
