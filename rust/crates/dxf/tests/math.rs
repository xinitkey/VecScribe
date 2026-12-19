//! The math of ezdxf's C extensions, bit for bit, against what Python computed (`VECSCRIBE_DXF_PROBE`, made by
//! `probe_math.py`).

use serde_json::Value;
use vecscribe_dxf::math::{Bezier4P, Matrix44, Vec2, Vec3, arc_angle_span_deg, arc_angle_span_rad, cubic_bezier_arc_parameters};

fn num(v: &Value) -> f64 {
    v.as_str().expect("a number as text").parse().expect("a number")
}

fn v3(v: &Value) -> Vec3 {
    Vec3::new(num(&v[0]), num(&v[1]), num(&v[2]))
}

fn v2(v: &Value) -> Vec2 {
    Vec2::new(num(&v[0]), num(&v[1]))
}

fn m44(v: &Value) -> Matrix44 {
    let mut m = [0.0; 16];
    for (i, x) in v.as_array().expect("16 numbers").iter().enumerate() {
        m[i] = num(x);
    }
    Matrix44 { m }
}

fn same(a: f64, b: f64) -> bool {
    a.to_bits() == b.to_bits() || (a == 0.0 && b == 0.0) || (a.is_nan() && b.is_nan())
}

fn same3(a: Vec3, b: Vec3) -> bool {
    same(a.x, b.x) && same(a.y, b.y) && same(a.z, b.z)
}

fn same2(a: Vec2, b: Vec2) -> bool {
    same(a.x, b.x) && same(a.y, b.y)
}

#[test]
fn the_math_is_that_of_the_c_extensions() {
    let Some(path) = std::env::var_os("VECSCRIBE_DXF_PROBE") else { return };
    let cases: Vec<Value> = serde_json::from_slice(&std::fs::read(path).expect("the probe")).expect("json");
    let mut wrong: std::collections::BTreeMap<String, (usize, String)> = Default::default();
    let mut miss = |what: &str, detail: String| {
        let e = wrong.entry(what.to_owned()).or_insert((0, detail));
        e.0 += 1;
    };
    for c in &cases {
        match c["op"].as_str() {
            Some("v3") => {
                let (a, b, f) = (v3(&c["a"]), v3(&c["b"]), num(&c["f"]));
                let checks: [(&str, bool); 11] = [
                    ("v3.dot", same(a.dot(b), num(&c["dot"]))),
                    ("v3.cross", same3(a.cross(b), v3(&c["cross"]))),
                    ("v3.mag", same(a.magnitude(), num(&c["mag"]))),
                    ("v3.norm", same3(a.normalize(f), v3(&c["norm"]))),
                    ("v3.lerp", same3(a.lerp(b, f), v3(&c["lerp"]))),
                    ("v3.dist", same(a.distance(b), num(&c["dist"]))),
                    ("v3.rot", same3(a.rotate(f), v3(&c["rot"]))),
                    ("v3.from_angle", same3(Vec3::from_angle(f, a.x), v3(&c["from_angle"]))),
                    ("v3.between", same(a.angle_between(b), num(&c["between"]))),
                    ("v3.div", same3(a / f, v3(&c["div"]))),
                    ("v3", true),
                ];
                for (what, ok) in checks {
                    if !ok {
                        miss(what, format!("{a:?} {b:?} {f}"));
                    }
                }
            }
            Some("v2") => {
                let (a, b, f) = (v2(&c["a"]), v2(&c["b"]), num(&c["f"]));
                let checks = [
                    ("v2.dot", same(a.dot(b), num(&c["dot"]))),
                    ("v2.det", same(a.det(b), num(&c["det"]))),
                    ("v2.mag", same(a.magnitude(), num(&c["mag"]))),
                    ("v2.dist", same(a.distance(b), num(&c["dist"]))),
                    ("v2.norm", same2(a.normalize(f), v2(&c["norm"]))),
                    ("v2.lerp", same2(a.lerp(b, f), v2(&c["lerp"]))),
                    ("v2.rot", same2(a.rotate(f), v2(&c["rot"]))),
                ];
                for (what, ok) in checks {
                    if !ok {
                        miss(what, format!("{a:?} {b:?} {f}"));
                    }
                }
            }
            Some("m") => {
                let (m1, m2, v, ang, axis) = (m44(&c["m1"]), m44(&c["m2"]), v3(&c["v"]), num(&c["ang"]), v3(&c["axis"]));
                let mm = |a: Matrix44, b: Matrix44| a.m.iter().zip(b.m.iter()).all(|(x, y)| same(*x, *y));
                let checks = [
                    ("m.transform", same3(m1.transform(v), v3(&c["transform"]))),
                    ("m.direction", same3(m1.transform_direction(v), v3(&c["direction"]))),
                    ("m.from_wcs", same3(m1.ucs_direction_from_wcs(v), v3(&c["from_wcs"]))),
                    ("m.mul", mm(m1.then(&m2), m44(&c["mul"]))),
                    ("m.z_rotate", mm(Matrix44::z_rotate(ang), m44(&c["z_rotate"]))),
                    ("m.axis_rotate", mm(Matrix44::axis_rotate(axis, ang), m44(&c["axis_rotate"]))),
                    ("m.fast2d", same2(m1.transform_2d(v.vec2()), v2(&c["fast2d"]))),
                ];
                for (what, ok) in checks {
                    if !ok {
                        miss(what, format!("{v:?} {ang}"));
                    }
                }
            }
            Some("bezier") => {
                let pts: Vec<Vec3> = c["pts"].as_array().expect("points").iter().map(v3).collect();
                let bz = Bezier4P { points: [pts[0], pts[1], pts[2], pts[3]] };
                if !same3(bz.point(num(&c["t"])), v3(&c["point"])) {
                    miss("bezier.point", format!("{pts:?}"));
                }
                let flat =
                    bz.flattening(num(&c["d"]), u32::try_from(c["seg"].as_u64().expect("segments")).expect("few")).expect("flat");
                let want: Vec<Vec3> = c["flat"].as_array().expect("points").iter().map(v3).collect();
                if flat.len() != want.len() || !flat.iter().zip(&want).all(|(a, b)| same3(*a, *b)) {
                    miss("bezier.flat", format!("{} vs {}", flat.len(), want.len()));
                }
            }
            Some("arcs") => {
                let seg = u32::try_from(c["seg"].as_u64().expect("segments")).expect("few");
                // an arc that does not turn forward raises: nothing made
                let got = cubic_bezier_arc_parameters(num(&c["s"]), num(&c["e"]), seg).unwrap_or_default();
                let want = c["cps"].as_array().expect("curves");
                let ok = got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (0..4).all(|i| same3(g[i], v3(&w[i]))));
                if !ok {
                    miss("arcs", format!("{} {}", num(&c["s"]), num(&c["e"])));
                }
            }
            Some("span") => {
                if !same(arc_angle_span_deg(num(&c["s"]), num(&c["e"])), num(&c["deg"])) {
                    miss("span.deg", format!("{} {}", num(&c["s"]), num(&c["e"])));
                }
                if !same(arc_angle_span_rad(num(&c["rs"]), num(&c["re"])), num(&c["rad"])) {
                    miss("span.rad", format!("{} {}", num(&c["rs"]), num(&c["re"])));
                }
            }
            _ => {}
        }
    }
    assert!(wrong.is_empty(), "differ from the C extensions: {wrong:#?}");
}
