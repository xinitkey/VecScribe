//! HATCH: its boundary paths (`ezdxf.path.converter.from_hatch_boundary_path`) and the lines of its pattern
//! (`ezdxf.render.hatching`), number for number.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use vecscribe_geometry::python;
use vecscribe_parts::random::PythonRandom;

use crate::doc::{BoundaryPath, Edge, Hatch};
use crate::math::{Bezier4P, DEG2RAD, Matrix44, TAU, Vec2, Vec3, Z_AXIS};
use crate::path::{BoundaryState, Command, ConstructionEllipse, Ocs, Path, add_2d_polyline, add_ellipse};
use crate::spline::{self, BSpline, Fail};

/// `MIN_HATCH_LINE_DISTANCE`, which the drawing configuration keeps.
const MIN_HATCH_LINE_DISTANCE: f64 = 1e-4;
const KEY_NDIGITS: usize = 4;
const SORT_NDIGITS: usize = 10;

fn fail(kind: &str, message: impl Into<String>) -> Fail {
    (kind.to_owned(), message.into())
}

/// `BoundaryPaths.rendering_paths(hatch_style)`: the paths the style draws, the external ones first, then the
/// outermost, then the others, each kind in the order of the file.
#[must_use]
pub fn rendering_paths(h: &Hatch) -> Vec<&BoundaryPath> {
    let kind = |flags: i64| {
        if flags & 1 != 0 {
            0
        } else if flags & 16 != 0 {
            1
        } else {
            2
        }
    };
    let ignore = match h.hatch_style {
        0 => 3,
        1 => 2,
        _ => 1,
    };
    let mut paths: Vec<(i32, &BoundaryPath)> = h.paths.iter().map(|p| (kind(p.flags()), p)).collect();
    // sorted by kind and then by index: a stable sort by kind
    paths.sort_by_key(|(k, _)| *k);
    paths.into_iter().filter(|(k, _)| *k < ignore).map(|(_, p)| p).collect()
}

/// `angle_to_param(ratio, angle)`.
fn angle_to_param(ratio: f64, angle: f64) -> Result<f64, Fail> {
    if ratio == 0.0 {
        return Err(fail("ZeroDivisionError", "float division by zero"));
    }
    let (cos, sin) = python::cos_sin(angle);
    Ok(python::modulo((sin / ratio).atan2(cos), TAU))
}

fn null_axis() -> Fail {
    fail("ValueError", "Invalid major axis (null vector).")
}

/// `from_hatch_boundary_path(boundary, ocs, elevation)`: the path of a boundary, in the WCS when there is an OCS,
/// with what kind of boundary it is.
///
/// # Errors
/// What ezdxf raises for an edge it cannot make a curve of.
pub fn boundary_path(boundary: &BoundaryPath, ocs: Option<&Ocs>, elevation: f64) -> Result<Path, Fail> {
    let mut p = match boundary {
        BoundaryPath::Polyline { closed, vertices, .. } => {
            let mut path = Path::default();
            let identity = Ocs::new(Z_AXIS);
            add_2d_polyline(&mut path, vertices, *closed, ocs.unwrap_or(&identity), elevation, 1)?;
            path
        }
        BoundaryPath::Edges { edges, .. } => edge_path(edges, ocs, elevation)?,
    };
    p.user_data = Some(BoundaryState::from_flags(boundary.flags()));
    Ok(p)
}

/// `from_hatch_edge_path(edges, ocs, elevation)`: the edges joined into loops, a gap closed by a line, a new loop
/// begun after a closed one.
fn edge_path(edges: &[Edge], ocs: Option<&Ocs>, elevation: f64) -> Result<Path, Fail> {
    let to_wcs = |v: Vec3| match ocs {
        Some(o) => o.to_wcs(v),
        None => v,
    };
    let wcs = |v: Vec3| to_wcs(v.with_z(elevation));
    let wcs_tangent = |v: Vec3| to_wcs(v.with_z(0.0));
    let extrusion = ocs.map_or(Z_AXIS, Ocs::uz);
    let mut path = Path::default();
    let mut current: Option<Path> = None;
    for edge in edges {
        let segment = match edge {
            Edge::Line { start, end } => {
                let mut segment = Path::new(wcs(*start));
                segment.line_to(wcs(*end));
                segment
            }
            Edge::Arc { center, radius, start_angle, end_angle, .. } => {
                if radius.abs() <= 1e-12 {
                    continue;
                }
                let ellipse =
                    ConstructionEllipse::from_arc(center.with_z(elevation), *radius, extrusion, *start_angle, *end_angle)
                        .ok_or_else(null_axis)?;
                let mut segment = Path::default();
                add_ellipse(&mut segment, &ellipse, 1)?;
                segment
            }
            Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, .. } => {
                if major_axis.vec2().is_null() {
                    continue;
                }
                // `EllipseEdge.construction_tool()`, its params of the angles
                let start_param = angle_to_param(*ratio, start_angle * DEG2RAD)?;
                let end_param = angle_to_param(*ratio, end_angle * DEG2RAD)?;
                let ocs_ellipse = ConstructionEllipse::new(*center, *major_axis, Z_AXIS, *ratio, start_param, end_param, true)
                    .ok_or_else(null_axis)?;
                let ellipse = ConstructionEllipse::new(
                    wcs(ocs_ellipse.center),
                    wcs_tangent(ocs_ellipse.major_axis),
                    extrusion,
                    ocs_ellipse.ratio,
                    ocs_ellipse.start_param,
                    ocs_ellipse.end_param,
                    true,
                )
                .ok_or_else(null_axis)?;
                let mut segment = Path::default();
                add_ellipse(&mut segment, &ellipse, 1)?;
                segment
            }
            Edge::Spline { degree, knots, control_points, fit_points, weights, start_tangent, end_tangent, .. } => {
                let bspline = if control_points.is_empty() {
                    if fit_points.is_empty() {
                        continue;
                    }
                    let points: Vec<Vec3> = fit_points.iter().map(|p| wcs(*p)).collect();
                    // a tangent of nought counts as none
                    let given = |t: &Option<Vec3>| t.is_some_and(|t| t.x != 0.0 || t.y != 0.0);
                    let tangents = match (start_tangent, end_tangent) {
                        (Some(s), Some(e)) if given(start_tangent) && given(end_tangent) => {
                            Some((wcs_tangent(*s), wcs_tangent(*e)))
                        }
                        _ => None,
                    };
                    spline::fit_points_spline(&points, tangents)?
                } else {
                    let points: Vec<Vec3> = control_points.iter().map(|p| wcs(*p)).collect();
                    let weights = if weights.is_empty() { None } else { Some(weights.clone()) };
                    BSpline::new(points, degree + 1, Some(knots.clone()), weights)?
                };
                let mut segment = Path::default();
                spline::add_spline(&mut segment, &bspline)?;
                segment
            }
        };
        let Some(mut lp) = current.take() else {
            current = Some(segment);
            continue;
        };
        let near = |a: Vec3, b: Vec3| a.isclose(b, 1e-9, 1e-12);
        if near(lp.end(), segment.start()) {
            lp.append_path(&segment);
        } else if near(lp.end(), segment.end()) {
            lp.append_path(&segment.reversed());
        } else if near(lp.start(), segment.end()) {
            let mut next = segment;
            next.append_path(&lp);
            lp = next;
        } else if near(lp.start(), segment.start()) {
            lp = lp.reversed();
            lp.append_path(&segment);
        } else if lp.is_closed() {
            path.extend_multi_path(&lp);
            lp = segment;
        } else {
            lp.append_path(&segment);
        }
        current = Some(lp);
    }
    if let Some(mut lp) = current {
        lp.close();
        path.extend_multi_path(&lp);
    }
    Ok(path)
}

/// The loops of a hatch: the boundary paths its style draws, as closed sub-paths, text boxes left out when
/// `filter_text_boxes`.
///
/// `hatch_boundary_paths(polygon)` without an OCS, `closed_loops(paths, ocs, elevation)` with one.
///
/// # Errors
/// What ezdxf raises for a boundary.
pub fn loops(h: &Hatch, ocs: Option<&Ocs>, filter_text_boxes: bool) -> Result<Vec<Path>, Fail> {
    let elevation = if ocs.is_some() { h.elevation.z } else { 0.0 };
    let mut out = Vec::new();
    for boundary in rendering_paths(h) {
        if filter_text_boxes && boundary.flags() & 8 != 0 {
            continue;
        }
        let path = boundary_path(boundary, ocs, elevation)?;
        for mut sub in path.sub_paths() {
            if !sub.is_empty() {
                sub.close();
                out.push(sub);
            }
        }
    }
    Ok(out)
}

/// `closed_loops(polygon.paths, ocs, elevation, offset)` of an MPOLYGON: the loops of all its paths, moved by its offset.
///
/// # Errors
/// What ezdxf raises for a boundary.
pub fn mpolygon_loops(h: &Hatch, ocs: &Ocs) -> Result<Vec<Path>, Fail> {
    let elevation = h.elevation.z;
    let offset = h.offset.filter(|v| !v.is_null()).map(|v| {
        let v = ocs.to_wcs(v.with_z(elevation));
        Matrix44::translate(v.x, v.y, v.z)
    });
    let mut out = Vec::new();
    for boundary in &h.paths {
        let mut path = boundary_path(boundary, Some(ocs), elevation)?;
        if let Some(m) = &offset {
            path = path.transform(m);
            path.user_data = Some(BoundaryState::from_flags(boundary.flags()));
        }
        for mut sub in path.sub_paths() {
            if !sub.is_empty() {
                sub.close();
                out.push(sub);
            }
        }
    }
    Ok(out)
}

/// What makes the hatching fall back to a solid filling, or fail.
pub enum Stop<E> {
    /// `DenseHatchingLinesError`: the lines are too narrow; the hatch is filled instead.
    Dense,
    /// An exception of ezdxf.
    Fail(Fail),
    /// What the taker of the lines gave back.
    Emit(E),
}

impl<E> From<Fail> for Stop<E> {
    fn from(f: Fail) -> Self {
        Self::Fail(f)
    }
}

/// `hatching_timeout` of the drawing configuration: ezdxf gives up the hatch lines of an entity after 10 s.
///
/// It measures them on the clock, so how much of a very dense pattern it makes depends on the speed of the computer
/// and on what else runs on it. Here the time is counted in what each step costs ezdxf 1.4.5 with its C extensions on
/// the Mac it was ported on, so a file always gives the same lines, and a pattern far below the limit, as that of any
/// real drawing, comes out as in ezdxf.
const TIMEOUT_NS: u64 = 10_000_000_000;
/// What a hatch line costs ezdxf where it crosses a boundary.
const CROSSING_NS: u64 = 3_000;
/// What a hatch line costs ezdxf when it is made of the crossings.
const LINE_NS: u64 = 2_800;
/// What a dash costs ezdxf: made, moved into the WCS and kept.
const DASH_NS: u64 = 650;

/// The time ezdxf would have spent on the hatch lines of one entity.
#[derive(Default)]
struct Clock {
    spent: u64,
}

impl Clock {
    fn spend(&mut self, ns: u64) {
        self.spent = self.spent.saturating_add(ns);
    }

    /// `timeout()`: whether the time is up.
    fn out(&self) -> bool {
        self.spent > TIMEOUT_NS
    }
}

/// `HatchBaseLine`.
struct BaseLine {
    origin: Vec2,
    direction: Vec2,
    offset: Vec2,
    normal_distance: f64,
    end: Vec2,
    pattern: Vec<f64>,
}

impl BaseLine {
    /// None for lines too narrow: `DenseHatchingLinesError`.
    fn new(origin: Vec2, direction: Vec2, offset: Vec2, pattern: Vec<f64>) -> Option<Self> {
        let direction = direction.normalize(1.0);
        let normal_distance = (-offset).det(direction - offset);
        if normal_distance.abs() < MIN_HATCH_LINE_DISTANCE {
            return None;
        }
        Some(Self { origin, direction, offset, normal_distance, end: origin + direction, pattern })
    }

    /// `hatch_line(distance)`: its origin.
    fn line_origin(&self, distance: f64) -> Vec2 {
        let factor = distance / self.normal_distance;
        self.origin + self.offset * factor
    }

    fn signed_distance(&self, point: Vec2) -> f64 {
        (self.origin - point).det(self.end - point)
    }
}

/// `hatch_line_distances(point_distances, normal_distance)`: the numbers of the hatch lines between the distances;
/// the distance of each is `normal_distance * n`.
fn line_numbers(distances: &[f64], normal_distance: f64) -> Result<std::ops::Range<i64>, Fail> {
    let factors: Vec<f64> = distances.iter().map(|d| d / normal_distance).collect();
    let ceil = |x: f64| -> Result<i64, Fail> {
        if x.is_nan() {
            return Err(fail("ValueError", "cannot convert float NaN to integer"));
        }
        if x.is_infinite() {
            return Err(fail("OverflowError", "cannot convert float infinity to integer"));
        }
        Ok(x.ceil() as i64)
    };
    let max_line = ceil(python::largest(factors.iter().copied()).unwrap_or(f64::NAN))?;
    let min_line = ceil(python::smallest(factors.iter().copied()).unwrap_or(f64::NAN))?;
    Ok(min_line..max_line)
}

fn side_of_line(distance: f64) -> i32 {
    if distance.abs() < 1e-12 {
        0
    } else if distance > 0.0 {
        1
    } else {
        -1
    }
}

/// `HatchLine.intersect_line(a, b, dist_a, dist_b)`: the point of a crossing, at a start or end point too; none when
/// the line does not reach it or lies on it.
fn intersect_line(line_distance: f64, a: Vec2, b: Vec2, dist_a: f64, dist_b: f64) -> Option<Vec2> {
    let side_a = side_of_line(dist_a - line_distance);
    let side_b = side_of_line(dist_b - line_distance);
    if side_a == 0 {
        if side_b == 0 { None } else { Some(a) }
    } else if side_b == 0 {
        Some(b)
    } else if side_a != side_b {
        let factor = ((dist_a - line_distance) / (dist_a - dist_b)).abs();
        Some(a.lerp(b, factor))
    } else {
        None
    }
}

/// `quadratic_equation(a, b, c)`.
fn quadratic_equation(a: f64, b: f64, c: f64) -> Vec<f64> {
    if a.abs() < 1e-12 {
        if b.abs() < 1e-12 {
            return vec![-c];
        }
        return vec![-c / b];
    }
    let b2 = b * b;
    if b2.is_infinite() && b.is_finite() {
        // `b**2` raises OverflowError, an ArithmeticError the cubic equation takes as no solution
        return Vec::new();
    }
    let radicand = b2 - 4.0 * a * c;
    if radicand < 0.0 {
        return Vec::new();
    }
    let discriminant = radicand.sqrt();
    vec![(-b + discriminant) / (2.0 * a), (-b - discriminant) / (2.0 * a)]
}

/// `cubic_equation(a, b, c, d)`.
fn cubic_equation(a: f64, b: f64, c: f64, d: f64) -> Result<Vec<f64>, Fail> {
    if a.abs() < 1e-12 {
        return Ok(quadratic_equation(b, c, d));
    }
    let big_a = b / a;
    let big_b = c / a;
    let big_c = d / a;
    let aa = big_a * big_a;
    let a3 = big_a / 3.0;
    let q = (3.0 * big_b - aa) / 9.0;
    let r = (9.0 * big_a * big_b - 27.0 * big_c - 2.0 * (aa * big_a)) / 54.0;
    let qqq = q * q * q;
    let discriminant = qqq + (r * r);
    if discriminant >= 0.0 {
        let sqrt_d = discriminant.sqrt();
        let exp = 1.0 / 3.0;
        let s = 1.0_f64.copysign(r + sqrt_d) * (r + sqrt_d).abs().powf(exp);
        let t = 1.0_f64.copysign(r - sqrt_d) * (r - sqrt_d).abs().powf(exp);
        let st = s + t;
        if s - t != 0.0 {
            return Ok(vec![-a3 + st]);
        }
        let st_2 = st / 2.0;
        return Ok(vec![-a3 + st, -a3 - st_2, -a3 - st_2]);
    }
    let x = r / (-qqq).sqrt();
    if x.abs() > 1.0 {
        return Err(fail("ValueError", "math domain error"));
    }
    let th = x.acos();
    let sqrt_q2 = (-q).sqrt() * 2.0;
    let pi = std::f64::consts::PI;
    Ok(vec![
        sqrt_q2 * (th / 3.0).cos() - a3,
        sqrt_q2 * ((th + 2.0 * pi) / 3.0).cos() - a3,
        sqrt_q2 * ((th + 4.0 * pi) / 3.0).cos() - a3,
    ])
}

/// `_bezier4poly(a, b, c, d)`.
fn bezier4poly(a: f64, b: f64, c: f64, d: f64) -> [f64; 4] {
    let a3 = a * 3.0;
    let b3 = b * 3.0;
    let c3 = c * 3.0;
    [-a + b3 - c3 + d, a3 - b * 6.0 + c3, -a3 + b3, a]
}

/// `intersection_ray_cubic_bezier_2d(p0, p1, curve)`: the points, from the start of the curve to its end.
fn intersect_ray_bezier(p0: Vec2, p1: Vec2, curve: &Bezier4P) -> Result<Vec<Vec2>, Fail> {
    let a = p1.y - p0.y;
    let b = p0.x - p1.x;
    let c = p0.x * (p0.y - p1.y) + p0.y * (p1.x - p0.x);
    let [c0, c1, c2, c3] = curve.points;
    let bx = bezier4poly(c0.x, c1.x, c2.x, c3.x);
    let by = bezier4poly(c0.y, c1.y, c2.y, c3.y);
    let mut params: Vec<f64> =
        cubic_equation(a * bx[0] + b * by[0], a * bx[1] + b * by[1], a * bx[2] + b * by[2], a * bx[3] + b * by[3] + c)?
            .into_iter()
            .filter(|v| (0.0..=1.0).contains(v))
            .collect();
    // `sorted`: stable, nought and its negative alike
    params.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    Ok(params.into_iter().map(|t| curve.point(t).vec2()).collect())
}

/// A piece of a path: `_path_elements(path)`.
enum Element {
    Line(Vec2, Vec2),
    Curve(Bezier4P),
}

/// `_path_elements(path)`: its lines and cubic curves, with the line that closes it.
fn path_elements(path: &Path) -> Vec<Element> {
    let mut out = Vec::new();
    if path.is_empty() {
        return out;
    }
    let near = |a: Vec3, b: Vec3| a.isclose(b, 1e-9, 1e-12);
    let mut start = path.start();
    let mut path_start = start;
    for (command, v) in path.elements() {
        let end = v[v.len() - 1];
        match command {
            Command::MoveTo => {
                if !near(path_start, start) {
                    out.push(Element::Line(start.vec2(), path_start.vec2()));
                }
                path_start = end;
            }
            Command::LineTo => {
                if !near(start, end) {
                    out.push(Element::Line(start.vec2(), end.vec2()));
                }
            }
            Command::Curve4To => out.push(Element::Curve(Bezier4P { points: [start, v[0], v[1], end] })),
            Command::Curve3To => {
                // `quadratic_to_cubic_bezier`: `start + 2 * (control - start) / 3`
                let ctrl = v[0];
                let third = 1.0 / 3.0;
                let c1 = start + ((ctrl - start) * 2.0) * third;
                let c2 = end + ((ctrl - end) * 2.0) * third;
                out.push(Element::Curve(Bezier4P { points: [start, c1, c2, end] }));
            }
        }
        start = end;
    }
    if !near(path_start, start) {
        out.push(Element::Line(start.vec2(), path_start.vec2()));
    }
    out
}

/// `intersect_path(baseline, path)`: the crossings of the hatch lines with a path, each with the distance of its
/// line.
///
/// ezdxf looks at its clock only between the paths: it goes on to the end of a path, but draws none of the lines once
/// the time is up. Here the crossings after that are neither looked for nor kept, which a path of billions of lines
/// would take hours for; only the numbers of the lines are still worked out, whose failures do not hang on the time.
/// A crossing of a curve that fails after the time is up fails in ezdxf, not here.
fn intersect_path(base: &BaseLine, path: &Path, clock: &mut Clock, out: &mut Vec<(Vec2, f64)>) -> Result<(), Fail> {
    for element in path_elements(path) {
        match element {
            Element::Curve(curve) => {
                let distances: Vec<f64> = curve.points.iter().map(|p| base.signed_distance(p.vec2())).collect();
                for n in line_numbers(&distances, base.normal_distance)? {
                    if clock.out() {
                        break;
                    }
                    clock.spend(CROSSING_NS);
                    let d = base.normal_distance * n as f64;
                    let origin = base.line_origin(d);
                    for p in intersect_ray_bezier(origin, origin + base.direction, &curve)? {
                        out.push((p, d));
                    }
                }
            }
            Element::Line(a, b) => {
                let dist_a = base.signed_distance(a);
                let dist_b = base.signed_distance(b);
                for n in line_numbers(&[dist_a, dist_b], base.normal_distance)? {
                    if clock.out() {
                        break;
                    }
                    clock.spend(CROSSING_NS);
                    let d = base.normal_distance * n as f64;
                    if let Some(p) = intersect_line(d, a, b, dist_a, dist_b) {
                        out.push((p, d));
                    }
                }
            }
        }
    }
    Ok(())
}

/// `Vec2.__lt__` of the points rounded to `SORT_NDIGITS`.
fn before(a: Vec2, b: Vec2) -> bool {
    if a.x == b.x { a.y < b.y } else { a.x < b.x }
}

/// A stable sort by `less`, which never panics on an order that is not total.
fn stable_sort<T: Clone>(items: &mut Vec<T>, less: &impl Fn(&T, &T) -> bool) {
    if items.len() < 2 {
        return;
    }
    let right = items.split_off(items.len() / 2);
    let mut left = std::mem::take(items);
    let mut right = right;
    stable_sort(&mut left, less);
    stable_sort(&mut right, less);
    let (mut i, mut j) = (0, 0);
    while i < left.len() && j < right.len() {
        if less(&right[j], &left[i]) {
            items.push(right[j].clone());
            j += 1;
        } else {
            items.push(left[i].clone());
            i += 1;
        }
    }
    items.extend_from_slice(&left[i..]);
    items.extend_from_slice(&right[j..]);
}

/// `_hatch_geometry(baseline, paths, intersect_path, timeout)`: the hatch lines inside the paths, line by line in the
/// order the distances first came, the pieces that touch joined, each given to `visit` with its distance. The clock is
/// looked at where ezdxf looks at it: before each path and before each distance.
fn hatch_paths<E>(
    base: &BaseLine,
    paths: &[Path],
    clock: &mut Clock,
    visit: &mut impl FnMut(Vec2, Vec2, f64, &mut Clock) -> Result<(), Stop<E>>,
) -> Result<(), Stop<E>> {
    let mut groups: Vec<(f64, Vec<Vec2>)> = Vec::new();
    // the place of each distance in `groups`; 0 and -0 are one key, as in a dictionary of Python
    let mut index: HashMap<u64, usize> = HashMap::new();
    let mut crossings = Vec::new();
    for path in paths {
        if clock.out() {
            return Ok(());
        }
        crossings.clear();
        intersect_path(base, path, clock, &mut crossings)?;
        for &(p, d) in &crossings {
            let key = python::round_to(d, KEY_NDIGITS);
            match index.entry((key + 0.0).to_bits()) {
                Entry::Occupied(at) => groups[*at.get()].1.push(p),
                Entry::Vacant(at) => {
                    at.insert(groups.len());
                    groups.push((key, vec![p]));
                }
            }
        }
    }
    drop(index);
    for (distance, mut points) in groups {
        if clock.out() {
            return Ok(());
        }
        // `_line_segments`: in and out along the line
        let mut segments: Vec<(Vec2, Vec2)> = Vec::new();
        if points.len() >= 2 {
            let round = |p: &Vec2| Vec2::new(python::round_to(p.x, SORT_NDIGITS), python::round_to(p.y, SORT_NDIGITS));
            stable_sort(&mut points, &|a: &Vec2, b: &Vec2| before(round(a), round(b)));
            let mut inside = false;
            let mut prev: Option<Vec2> = None;
            for p in points {
                let Some(q) = prev else {
                    inside = true;
                    prev = Some(p);
                    continue;
                };
                if inside {
                    segments.push((q, p));
                }
                inside = !inside;
                prev = Some(p);
            }
        }
        let mut current: Option<(Vec2, Vec2)> = None;
        for (s, e) in segments {
            match current {
                None => current = Some((s, e)),
                Some((cs, ce)) => {
                    if s.near(ce) {
                        current = Some((cs, e));
                    } else {
                        clock.spend(LINE_NS);
                        visit(cs, ce, distance, clock)?;
                        current = Some((s, e));
                    }
                }
            }
        }
        if let Some((cs, ce)) = current {
            clock.spend(LINE_NS);
            visit(cs, ce, distance, clock)?;
        }
    }
    Ok(())
}

/// `PatternRenderer`: the dashes of a hatch line.
struct Renderer<'a> {
    origin: Vec2,
    direction: Vec2,
    pattern: &'a [f64],
    length: f64,
}

impl Renderer<'_> {
    fn sequence_origin(&self, index: f64) -> Vec2 {
        self.origin + self.direction * (self.length * index)
    }

    fn render<E>(&self, start: Vec2, end: Vec2, out: &mut impl FnMut(Vec2, Vec2) -> Result<(), E>) -> Result<(), E> {
        if start.near(end) {
            return Ok(());
        }
        if self.length < 1e-9 {
            out(start, end)?;
            return Ok(());
        }
        let (start, end) = if self.direction.dot(end - start) < 0.0 { (end, start) } else { (start, end) };
        let s_dist = self.direction.dot(start - self.origin);
        let e_dist = self.direction.dot(end - self.origin);
        let (Some((mut s_index, s_offset)), Some((e_index, e_offset))) =
            (python::divmod(s_dist, self.length), python::divmod(e_dist, self.length))
        else {
            return Ok(());
        };
        if s_index == e_index {
            return self.offset_to_offset(s_index, s_offset, e_offset, out);
        }
        if s_offset > 0.0 {
            self.offset_to_offset(s_index, s_offset, self.length, out)?;
            s_index += 1.0;
        }
        while s_index < e_index {
            self.full_pattern(s_index, out)?;
            s_index += 1.0;
        }
        if e_offset > 0.0 {
            self.offset_to_offset(s_index, 0.0, e_offset, out)?;
        }
        Ok(())
    }

    fn full_pattern<E>(&self, index: f64, out: &mut impl FnMut(Vec2, Vec2) -> Result<(), E>) -> Result<(), E> {
        let mut start = self.sequence_origin(index);
        for &dash in self.pattern {
            if dash == 0.0 {
                out(start, start)?;
            } else {
                let end = start + self.direction * dash.abs();
                if dash > 0.0 {
                    out(start, end)?;
                }
                start = end;
            }
        }
        Ok(())
    }

    fn offset_to_offset<E>(
        &self,
        index: f64,
        s_offset: f64,
        e_offset: f64,
        out: &mut impl FnMut(Vec2, Vec2) -> Result<(), E>,
    ) -> Result<(), E> {
        let origin = self.sequence_origin(index);
        let mut start = origin + self.direction * s_offset;
        let mut distance = 0.0;
        for &dash in self.pattern {
            distance += dash.abs();
            if distance < s_offset {
                continue;
            }
            if dash == 0.0 {
                out(start, start)?;
            } else {
                let end = origin + self.direction * python::min(distance, e_offset);
                if dash > 0.0 {
                    out(start, end)?;
                }
                if distance >= e_offset {
                    return Ok(());
                }
                start = end;
            }
        }
        Ok(())
    }
}

/// `_jiggle_factor()`.
fn jiggle_factor(random: &mut PythonRandom) -> f64 {
    random.random() * 0.0007 + 0.0003
}

/// The move of the origins of the pattern lines, by a chance of less than a thousandth: two numbers of `random`, as
/// ezdxf takes them of the `random` of Python; none for a hatch without a pattern, which takes none.
pub fn jiggle(h: &Hatch, random: &mut PythonRandom) -> Option<Vec2> {
    let pattern = h.pattern.as_ref().filter(|p| !p.is_empty())?;
    let offsets: Vec<f64> = pattern.iter().map(|l| Vec2::new(l.offset.0, l.offset.1).magnitude()).collect();
    let mean = python::sum(offsets.iter().copied()) / offsets.len() as f64;
    let x = jiggle_factor(random) * mean;
    let y = jiggle_factor(random) * mean;
    Some(Vec2::new(x, y))
}

/// The dashes of the pattern of a hatch inside its `loops` (without an OCS), given to `emit` one by one as
/// `draw_hatch_pattern` makes them, its origins moved by `jiggle`.
///
/// ezdxf draws them once all are made, so a failure or a pattern line too dense found late draws none: the dashes
/// are made twice, first only counted, and given to `emit` only when all of them can be made.
///
/// # Errors
/// `Stop::Dense` for lines too narrow, which the frontend fills instead, the exceptions of ezdxf, and what `emit` gives
/// back.
pub fn pattern_lines<E>(
    h: &Hatch,
    loops: &[Path],
    jiggle: Vec2,
    mut emit: impl FnMut(Vec2, Vec2) -> Result<(), E>,
) -> Result<(), Stop<E>> {
    match walk(h, loops, jiggle, &mut |_, _| Ok::<(), std::convert::Infallible>(())) {
        Ok(()) => {}
        Err(Stop::Dense) => return Err(Stop::Dense),
        Err(Stop::Fail(f)) => return Err(Stop::Fail(f)),
        Err(Stop::Emit(never)) => match never {},
    }
    walk(h, loops, jiggle, &mut emit)
}

/// The dashes of all pattern lines, each line of the pattern after the other.
fn walk<E>(h: &Hatch, loops: &[Path], jiggle: Vec2, emit: &mut impl FnMut(Vec2, Vec2) -> Result<(), E>) -> Result<(), Stop<E>> {
    let Some(pattern) = h.pattern.as_ref().filter(|p| !p.is_empty()) else { return Ok(()) };
    let mut clock = Clock::default();
    for line in pattern {
        let direction = Vec2::from_angle(line.angle * DEG2RAD, 1.0);
        let base = BaseLine::new(
            Vec2::new(line.base_point.0, line.base_point.1) + jiggle,
            direction,
            Vec2::new(line.offset.0, line.offset.1),
            line.dashes.clone(),
        )
        .ok_or(Stop::Dense)?;
        // `PatternRenderer` of the first line: the length of the pattern
        let mut length: Option<f64> = None;
        hatch_paths(&base, loops, &mut clock, &mut |start, end, distance, clock: &mut Clock| {
            let length = match length {
                Some(length) => length,
                None => *length.insert(python::fsum(base.pattern.iter().map(|e| e.abs())).map_err(|(k, m)| fail(k, m))?),
            };
            let renderer =
                Renderer { origin: base.line_origin(distance), direction: base.direction, pattern: &base.pattern, length };
            renderer
                .render(start, end, &mut |s, e| {
                    clock.spend(DASH_NS);
                    emit(s, e)
                })
                .map_err(Stop::Emit)
        })?;
    }
    Ok(())
}
