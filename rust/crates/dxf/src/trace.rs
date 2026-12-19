//! `TraceBuilder` of ezdxf: the outline of a polyline with widths, as filled polygons.

use crate::math::{ABS_TOL, DEG2RAD, RAD2DEG, REL_TOL, Vec2};
use crate::path::{bulge_to_arc, linspace};
use vecscribe_geometry::python;

/// `Vec2.angle_between`.
fn angle_between(a: Vec2, b: Vec2) -> f64 {
    a.normalize(1.0).dot(b.normalize(1.0)).clamp(-1.0, 1.0).acos()
}

/// `Vec2.from_deg_angle`.
fn from_deg_angle(angle: f64, length: f64) -> Vec2 {
    Vec2::from_angle(angle * DEG2RAD, length)
}

/// `ConstructionRay`: a line through a point.
#[derive(Debug, Clone, Copy)]
struct Ray {
    location: Vec2,
    direction: Vec2,
    slope: Option<f64>,
    yof0: f64,
    is_horizontal: bool,
}

impl Ray {
    fn through(p1: Vec2, p2: Vec2) -> Self {
        let direction = if p1.x < p2.x { (p2 - p1).normalize(1.0) } else { (p1 - p2).normalize(1.0) };
        Self::new(p1, direction)
    }

    fn at_angle(p1: Vec2, angle: f64) -> Self {
        Self::new(p1, Vec2::from_angle(angle, 1.0))
    }

    fn new(location: Vec2, direction: Vec2) -> Self {
        let (slope, yof0) = if direction.x.abs() <= ABS_TOL {
            (None, 0.0)
        } else {
            let slope = direction.y / direction.x;
            (Some(slope), location.y - slope * location.x)
        };
        Self { location, direction, slope, yof0, is_horizontal: direction.y.abs() <= ABS_TOL }
    }

    fn is_parallel(&self, other: &Self) -> bool {
        match (self.slope, other.slope) {
            (None, o) => o.is_none(),
            (Some(_), None) => false,
            (Some(a), Some(b)) => {
                if self.is_horizontal {
                    other.is_horizontal
                } else {
                    crate::math::isclose(a, b, 1e-9, ABS_TOL)
                }
            }
        }
    }

    fn yof(&self, x: f64) -> f64 {
        self.yof0 + x * self.slope.unwrap_or(0.0)
    }

    fn xof(&self, y: f64) -> f64 {
        match self.slope {
            None => self.location.x,
            Some(slope) => (y - self.yof0) / slope,
        }
    }

    /// `intersect`, `None` for parallel rays.
    fn intersect(&self, other: &Self) -> Option<Vec2> {
        if self.is_parallel(other) {
            return None;
        }
        let (r1, r2) = (self, other);
        let (x, y) = if r1.slope.is_none() {
            let x = r1.location.x;
            (x, if r2.is_horizontal { r2.location.y } else { r2.yof(x) })
        } else if r2.slope.is_none() {
            let x = r2.location.x;
            (x, if r1.is_horizontal { r1.location.y } else { r1.yof(x) })
        } else if r1.is_horizontal {
            let y = r1.location.y;
            (r2.xof(y), y)
        } else if r2.is_horizontal {
            let y = r2.location.y;
            (r1.xof(y), y)
        } else {
            let o = r2.location - r1.location;
            let (d1, d2) = (r1.direction, r2.direction);
            let denom = d1.x * d2.y - d1.y * d2.x;
            let t = (o.x * d2.y - o.y * d2.x) / denom;
            let p = r1.location + d1 * t;
            (p.x, p.y)
        };
        Some(Vec2::new(x, y))
    }
}

type Face = [Vec2; 4];

/// A piece of the outline: straight or curved.
enum Trace {
    /// `LinearTrace`: stations of a point and its widths.
    Linear(Vec<(Vec2, f64, f64)>),
    /// `CurvedTrace`: stations of the two sides.
    Curved(Vec<(Vec2, Vec2)>),
}

/// `LinearTrace.add_station`.
fn add_station(stations: &mut Vec<(Vec2, f64, f64)>, point: Vec2, start_width: f64, end_width: f64) {
    if stations.last().is_some_and(|s| s.0.isclose(point, REL_TOL, 1e-12)) {
        stations.pop();
    }
    stations.push((point, start_width, end_width));
}

/// `_normal_offset_points`.
fn normal_offset_points(start: Vec2, end: Vec2, start_width: f64, end_width: f64) -> Face {
    let dir_vector = (end - start).normalize(1.0);
    let ortho = dir_vector.orthogonal(true);
    let offset_start = ortho.normalize(start_width / 2.0);
    let offset_end = ortho.normalize(end_width / 2.0);
    [start + offset_start, end + offset_end, start - offset_start, end - offset_end]
}

/// `intersect` of `LinearTrace.faces`: where two offset lines meet, unless they run (nearly) alike.
fn intersect(ray1: &Ray, ray2: &Ray, default: Vec2) -> Vec2 {
    let angle = angle_between(ray1.direction, ray2.direction).abs();
    if angle < 0.031415 || (std::f64::consts::PI - angle).abs() < 0.031415 {
        return default;
    }
    ray1.intersect(ray2).unwrap_or(default)
}

impl Trace {
    fn faces(&self) -> Vec<Face> {
        match self {
            Self::Linear(stations) => linear_faces(stations),
            Self::Curved(stations) => {
                let mut faces = Vec::new();
                let mut previous: Option<(Vec2, Vec2)> = None;
                for &(vtx2, vtx3) in stations {
                    if let Some((vtx0, vtx1)) = previous {
                        faces.push([vtx0, vtx1, vtx2, vtx3]);
                    }
                    previous = Some((vtx3, vtx2));
                }
                if stations.len() < 2 { Vec::new() } else { faces }
            }
        }
    }

    /// `AbstractTrace.polygon`.
    fn polygon(&self) -> Vec<Vec2> {
        fn merge(vertices: &[Vec2]) -> Vec<Vec2> {
            let mut out: Vec<Vec2> = Vec::new();
            let mut it = vertices.iter();
            let Some(&first) = it.next() else { return out };
            out.push(first);
            let mut prev = first;
            for &v in it {
                if !prev.near(v) {
                    out.push(v);
                    prev = v;
                }
            }
            out
        }
        let mut forward = Vec::new();
        let mut backward = Vec::new();
        for [up1, down1, down2, up2] in self.faces() {
            forward.extend([down1, down2]);
            backward.extend([up1, up2]);
        }
        let mut contour = merge(&forward);
        contour.extend(merge(&backward).into_iter().rev());
        contour
    }
}

/// `LinearTrace.faces`.
fn linear_faces(stations: &[(Vec2, f64, f64)]) -> Vec<Face> {
    let count = stations.len();
    if count < 2 {
        return Vec::new();
    }
    let segments: Vec<Face> =
        (0..count - 1).map(|i| normal_offset_points(stations[i].0, stations[i + 1].0, stations[i].1, stations[i].2)).collect();
    let offset_rays = |segment: usize| -> (Ray, Ray) {
        let ray = |v1: Vec2, v2: Vec2| {
            if v1.near(v2) {
                Ray::at_angle(v1, (stations[segment].0 - stations[segment + 1].0).angle())
            } else {
                Ray::through(v1, v2)
            }
        };
        let [left1, left2, right1, right2] = segments[segment];
        (ray(left1, left2), ray(right1, right2))
    };
    let is_closed = stations[0].0.near(stations[count - 1].0);
    let (mut offset_ray1, mut offset_ray2) = offset_rays(0);
    let (mut prev_offset_ray1, mut prev_offset_ray2) = (offset_ray1, offset_ray2);
    let [_, mut last_up2, _, mut last_down2] = segments[segments.len() - 1];
    let mut faces = Vec::with_capacity(segments.len());
    for i in 0..segments.len() {
        let [up1, up2, down1, down2] = segments[i];
        let (vtx0, vtx1);
        if i == 0 {
            if is_closed {
                let (last_offset_ray1, last_offset_ray2) = offset_rays(segments.len() - 1);
                vtx0 = intersect(&last_offset_ray1, &offset_ray1, up1);
                vtx1 = intersect(&last_offset_ray2, &offset_ray2, down1);
                last_up2 = vtx0;
                last_down2 = vtx1;
            } else {
                vtx0 = up1;
                vtx1 = down1;
            }
            prev_offset_ray1 = offset_ray1;
            prev_offset_ray2 = offset_ray2;
        } else {
            vtx0 = intersect(&prev_offset_ray1, &offset_ray1, up1);
            vtx1 = intersect(&prev_offset_ray2, &offset_ray2, down1);
        }
        let (vtx2, vtx3);
        if i < segments.len() - 1 {
            let (next_offset_ray1, next_offset_ray2) = offset_rays(i + 1);
            vtx2 = intersect(&next_offset_ray2, &offset_ray2, down2);
            vtx3 = intersect(&next_offset_ray1, &offset_ray1, up2);
            prev_offset_ray1 = offset_ray1;
            prev_offset_ray2 = offset_ray2;
            offset_ray1 = next_offset_ray1;
            offset_ray2 = next_offset_ray2;
        } else {
            vtx2 = last_down2;
            vtx3 = last_up2;
        }
        faces.push([vtx0, vtx1, vtx2, vtx3]);
    }
    faces
}

/// `CurvedTrace.from_arc` of the arc `ConstructionArc(center, radius, start, end)`, angles in degrees.
fn curved_from_arc(
    center: Vec2,
    radius: f64,
    start_angle: f64,
    end_angle: f64,
    start_width: f64,
    end_width: f64,
    segments: usize,
) -> Trace {
    let mut end = end_angle;
    if end < start_angle {
        end += 360.0;
    }
    let angle_span = end - start_angle;
    let count = python::max((angle_span / 360.0 * segments as f64).ceil(), 3.0) as usize + 1;
    let start = python::modulo(start_angle, 360.0);
    let mut stop = python::modulo(end_angle, 360.0);
    if stop <= start {
        stop += 360.0;
    }
    let widths = linspace(start_width, end_width, count);
    let stations = linspace(start, stop, count)
        .into_iter()
        .zip(widths)
        .map(|(angle, width)| {
            let point = center + from_deg_angle(python::modulo(angle, 360.0), radius);
            let normal = point - center;
            let normal = if Vec2::new(0.0, 0.0).near(normal) { Vec2::new(0.0, 0.0) } else { normal.normalize(width / 2.0) };
            (point + normal, point - normal)
        })
        .collect();
    Trace::Curved(stations)
}

/// `TraceBuilder.from_polyline(...).polygons()` of a 2D polyline: its points `(location, start width, end width,
/// bulge)` and whether it is closed.
///
/// # Errors
/// `IndexError` for a closed polyline without points, as Python raises it.
pub fn polygons(mut points: Vec<(Vec2, f64, f64, f64)>, closed: bool, segments: usize) -> Result<Vec<Vec<Vec2>>, String> {
    if closed {
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return Err("list index out of range".to_owned());
        };
        if !first.0.near(last.0) {
            points.push(*first);
        }
    }
    let mut traces: Vec<Trace> = Vec::new();
    let (mut store_bulge, mut store_start_width, mut store_end_width) = (0.0, 0.0, 0.0);
    let mut store_point = Vec2::new(0.0, 0.0);
    let mut linear: Vec<(Vec2, f64, f64)> = Vec::new();
    for (point, start_width, end_width, bulge) in points {
        if store_bulge != 0.0 {
            let (center, start_angle, end_angle, radius) = bulge_to_arc(store_point, point, store_bulge);
            if radius > 0.0 {
                let (start_deg, end_deg) = (start_angle * RAD2DEG, end_angle * RAD2DEG);
                let arc_start = center + from_deg_angle(start_deg, radius);
                let (sw, ew) = if arc_start.near(point) {
                    (store_end_width, store_start_width)
                } else {
                    (store_start_width, store_end_width)
                };
                traces.push(curved_from_arc(center, radius, start_deg, end_deg, sw, ew, segments));
            }
            store_bulge = 0.0;
        }
        if bulge != 0.0 {
            if !linear.is_empty() {
                add_station(&mut linear, point, start_width, end_width);
                traces.push(Trace::Linear(std::mem::take(&mut linear)));
            }
            store_bulge = bulge;
            store_start_width = start_width;
            store_end_width = end_width;
            store_point = point;
            continue;
        }
        add_station(&mut linear, point, start_width, end_width);
    }
    if !linear.is_empty() {
        traces.push(Trace::Linear(linear));
    }
    // `TraceBuilder.close`: a closed polyline goes on where it starts
    if closed
        && traces.len() > 1
        && matches!(traces.first(), Some(Trace::Linear(_)))
        && matches!(traces.last(), Some(Trace::Linear(_)))
    {
        let Trace::Linear(first) = traces.remove(0) else { unreachable!("checked above") };
        if let Some(Trace::Linear(last)) = traces.last_mut() {
            for (point, start_width, end_width) in first {
                add_station(last, point, start_width, end_width);
            }
        }
    }
    Ok(traces.iter().map(Trace::polygon).collect())
}
