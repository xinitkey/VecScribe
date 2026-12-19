//! `transform(m)` of the entities ezdxf draws from blocks: the content of a block placed where an INSERT puts it.

use std::collections::HashSet;

use vecscribe_geometry::python;

use crate::doc::{BoundaryPath, Data, Doc, Edge, Entity, Graphic, Hatch, Insert, MText, PatternLine, Text, Wipeout};
use crate::math::{
    DEG2RAD, Matrix44, NULLVEC, PI, RAD2DEG, TAU, Vec2, Vec3, X_AXIS, Y_AXIS, Z_AXIS, arc_angle_span_deg, isclose as near,
};
use crate::path::{ConstructionEllipse, Ocs, bulge_to_arc};

/// Why an entity was not transformed.
#[derive(Debug)]
pub enum TransformError {
    /// `NotImplementedError`: the entity is left out.
    NotImplemented,
    /// `NonUniformScalingError`.
    NonUniformScaling,
    /// `InsertTransformationError`: a block reference that cannot be placed so; its content is placed instead.
    InsertTransformation,
    /// What stops the drawing (or what is not ported yet).
    Fail(String, String),
}

/// `math.isclose` with the tolerances of Python's defaults or given.
fn isclose(a: f64, b: f64, rel_tol: f64, abs_tol: f64) -> bool {
    crate::math::isclose(a, b, rel_tol, abs_tol)
}

/// `sign`: −1 below zero, else +1.
fn sign(f: f64) -> f64 {
    if f < 0.0 { -1.0 } else { 1.0 }
}

/// `transform_extrusion`: the extrusion after the transformation, and whether it scales x and y alike.
fn transform_extrusion(extrusion: Vec3, m: &Matrix44) -> (Vec3, bool) {
    let ocs = Ocs::new(extrusion);
    let x_axis = m.transform_direction(ocs.to_wcs(X_AXIS));
    let y_axis = m.transform_direction(ocs.to_wcs(Y_AXIS));
    let is_uniform = isclose(x_axis.magnitude_square(), y_axis.magnitude_square(), 1e-9, 1e-9);
    (x_axis.cross(y_axis).normalize(1.0), is_uniform)
}

/// `OCSTransform`.
struct OcsTransform<'m> {
    m: &'m Matrix44,
    old: Ocs,
    new: Ocs,
    scale_uniform: bool,
}

impl<'m> OcsTransform<'m> {
    fn new(extrusion: Vec3, m: &'m Matrix44) -> Self {
        let (new_extrusion, scale_uniform) = transform_extrusion(extrusion, m);
        Self { m, old: Ocs::new(extrusion), new: Ocs::new(new_extrusion), scale_uniform }
    }

    fn from_ocs(old: Ocs, new: Ocs, m: &'m Matrix44) -> Self {
        Self { m, old, new, scale_uniform: true }
    }

    fn new_extrusion(&self) -> Vec3 {
        self.new.uz()
    }

    fn transform_length(&self, length: Vec3) -> f64 {
        self.m.transform_direction(self.old.to_wcs(length)).magnitude() * sign(1.0)
    }

    fn transform_width(&self, width: f64) -> f64 {
        let abs_width = width.abs();
        if abs_width > 1e-12 {
            python::max(
                self.transform_length(Vec3::new(abs_width, 0.0, 0.0)),
                self.transform_length(Vec3::new(0.0, abs_width, 0.0)),
            )
        } else {
            0.0
        }
    }

    fn transform_vertex(&self, vertex: Vec3) -> Vec3 {
        self.new.from_wcs(self.m.transform(self.old.to_wcs(vertex)))
    }

    fn transform_direction(&self, direction: Vec3) -> Vec3 {
        self.new.from_wcs(self.m.transform_direction(self.old.to_wcs(direction)))
    }

    fn transform_angle(&self, angle: f64) -> f64 {
        self.transform_direction(Vec3::from_angle(angle, 1.0)).angle()
    }

    fn transform_deg_angle(&self, angle: f64) -> f64 {
        self.transform_angle(angle * DEG2RAD) * RAD2DEG
    }

    fn transform_ccw_arc_angles(&self, start: f64, end: f64) -> (f64, f64) {
        let mut old_span = crate::math::arc_angle_span_rad(start, end);
        let new_start = self.transform_angle(start);
        let new_end = self.transform_angle(end);
        let new_span = if isclose(old_span, PI, 1e-9, 0.0) {
            old_span = 1.0;
            let check = self.transform_angle(start + old_span);
            crate::math::arc_angle_span_rad(new_start, check)
        } else if isclose(old_span, TAU, 1e-9, 0.0) {
            return (new_start, new_start + TAU);
        } else {
            crate::math::arc_angle_span_rad(new_start, new_end)
        };
        if isclose(old_span, new_span, 1e-8, 0.0) { (new_start, new_end) } else { (new_end, new_start) }
    }

    fn transform_ccw_arc_angles_deg(&self, start: f64, end: f64) -> (f64, f64) {
        let (s, e) = self.transform_ccw_arc_angles(start * DEG2RAD, end * DEG2RAD);
        (s * RAD2DEG, e * RAD2DEG)
    }
}

/// `transform_thickness_and_extrusion_without_ocs`: the extrusion of an entity of world coordinates.
fn extrusion_without_ocs(extrusion: Vec3, m: &Matrix44) -> Vec3 {
    let extrusion = if extrusion.is_null() { Z_AXIS } else { extrusion };
    let e = m.transform_direction(extrusion);
    if e.magnitude() == 0.0 { Z_AXIS } else { e.normalize(1.0) }
}

/// What `Vec3(None)` raises, for an entity without a place.
pub(crate) fn without_place() -> TransformError {
    TransformError::Fail("TypeError".to_owned(), "object of type 'NoneType' has no len()".to_owned())
}

/// `Insert.matrix44()`.
#[must_use]
pub fn insert_matrix(doc: &Doc, ins: &Insert) -> Matrix44 {
    let ocs = Ocs::new(ins.extrusion);
    let extrusion = ocs.uz();
    let ux = ocs.to_wcs(X_AXIS);
    let uy = ocs.to_wcs(Y_AXIS);
    let mut m = Matrix44::ucs(ux * ins.xscale, uy * ins.yscale, extrusion * ins.zscale, NULLVEC);
    let angle = ins.rotation * DEG2RAD;
    if angle != 0.0 {
        m = m.then(&Matrix44::axis_rotate(extrusion, angle));
    }
    let mut insert = ocs.to_wcs(ins.insert);
    if let Some(block) = doc.block(&ins.name) {
        insert = insert - m.transform_direction(block.base_point);
    }
    m.m[12] = insert.x;
    m.m[13] = insert.y;
    m.m[14] = insert.z;
    m
}

/// `Insert.mcount`.
#[must_use]
pub fn mcount(ins: &Insert) -> i64 {
    (if ins.row_spacing != 0.0 { ins.row_count } else { 1 }) * (if ins.column_spacing != 0.0 { ins.column_count } else { 1 })
}

/// `Insert.multi_insert()`: one INSERT for each place of the grid.
#[must_use]
pub fn multi_insert(ins: &Insert) -> Vec<Insert> {
    let mut done: HashSet<[u64; 2]> = HashSet::new();
    let mut out = Vec::new();
    for row in 0..ins.row_count.max(0) {
        for col in 0..ins.column_count.max(0) {
            let mut offset = Vec3::new(col as f64 * ins.column_spacing, row as f64 * ins.row_spacing, 0.0);
            // equal as numbers: 0 and -0 are one place
            if !done.insert([offset.x + 0.0, offset.y + 0.0].map(f64::to_bits)) {
                continue;
            }
            if ins.rotation != 0.0 {
                offset = offset.rotate_deg(ins.rotation);
            }
            let mut insert = ins.clone();
            insert.insert = insert.insert + offset;
            (insert.row_count, insert.column_count, insert.row_spacing, insert.column_spacing) = (1, 1, 0.0, 0.0);
            for a in &mut insert.attribs {
                if let Data::Text(t) = &mut a.data {
                    t.insert = t.insert + offset;
                }
            }
            out.push(insert);
        }
    }
    out
}

fn failed((name, message): (String, String)) -> TransformError {
    TransformError::Fail(name, message)
}

/// `entity.transform(m)`.
///
/// # Errors
/// As ezdxf raises.
pub fn transform(e: &mut Entity, m: &Matrix44) -> Result<(), TransformError> {
    let kind = e.kind.clone();
    match &mut e.data {
        Data::Line { start, end, extrusion } => {
            *start = m.transform(*start);
            *end = m.transform(*end);
            *extrusion = extrusion_without_ocs(*extrusion, m);
        }
        Data::Point { location, extrusion, .. } => {
            *location = m.transform(*location);
            *extrusion = extrusion_without_ocs(*extrusion, m);
        }
        Data::Circle { center, radius, extrusion } => {
            let ocs = OcsTransform::new(*extrusion, m);
            transform_circle(&ocs, center, radius, extrusion)?;
        }
        Data::Arc { center, radius, start_angle, end_angle, extrusion } => {
            let ocs = OcsTransform::new(*extrusion, m);
            transform_circle(&ocs, center, radius, extrusion)?;
            if !isclose(arc_angle_span_deg(*start_angle, *end_angle), 360.0, 1e-9, 0.0) {
                (*start_angle, *end_angle) = ocs.transform_ccw_arc_angles_deg(*start_angle, *end_angle);
            }
        }
        Data::Solid { vtx, extrusion, given, .. } => {
            if kind == "3DFACE" {
                for v in vtx.iter_mut() {
                    *v = m.transform(*v);
                }
            } else {
                let ocs = OcsTransform::new(*extrusion, m);
                for (i, v) in vtx.iter_mut().enumerate() {
                    if *given & (1 << i) != 0 {
                        *v = ocs.transform_vertex(*v);
                    }
                }
                *extrusion = ocs.new_extrusion();
            }
        }
        Data::LwPolyline { points, const_width, elevation, extrusion, .. } => {
            let ocs = OcsTransform::new(*extrusion, m);
            if !ocs.scale_uniform && points.iter().any(|p| p[4] != 0.0) {
                return Err(TransformError::NonUniformScaling);
            }
            let vertices: Vec<Vec3> = points.iter().map(|p| ocs.transform_vertex(Vec3::new(p[0], p[1], *elevation))).collect();
            for (p, v) in points.iter_mut().zip(&vertices) {
                *p = [v.x, v.y, ocs.transform_width(p[2]), ocs.transform_width(p[3]), p[4]];
            }
            if let Some(v) = vertices.first() {
                *elevation = v.z;
            }
            if let Some(w) = const_width {
                *w = ocs.transform_width(*w);
            }
            *extrusion = ocs.new_extrusion();
        }
        Data::Text(t) => match &mut t.embedded_mtext {
            Some(mtext) => {
                crate::mtext::check_embedded(mtext).map_err(failed)?;
                transform_mtext(mtext, m)?;
                (t.height, t.insert, t.align_point) = (mtext.char_height, mtext.insert, Some(mtext.insert));
            }
            None => transform_text(t, m),
        },
        Data::MText(t) => transform_mtext(t, m)?,
        Data::Insert(ins) => {
            transform_insert(ins, m)?;
            for a in &mut ins.attribs {
                transform(a, m)?;
            }
        }
        Data::Spline(sp) => {
            for p in sp.control_points.iter_mut().chain(sp.fit_points.iter_mut()) {
                *p = m.transform(*p);
            }
            for t in [&mut sp.start_tangent, &mut sp.end_tangent].into_iter().flatten() {
                *t = m.transform_direction(*t);
            }
            sp.extrusion = m.transform_direction(sp.extrusion);
        }
        Data::Leader(l) => {
            for v in &mut l.vertices {
                *v = m.transform(*v);
            }
            l.extrusion = transform_extrusion(l.extrusion, m).0;
            l.horizontal_direction = m.transform_direction(l.horizontal_direction);
        }
        Data::XLine { start, unit_vector } => {
            *start = m.transform(*start);
            let v = m.transform_direction(*unit_vector).normalize(1.0);
            // a null vector is replaced by its default
            *unit_vector = if NULLVEC.isclose(v, 1e-9, 1e-12) { Z_AXIS } else { v };
        }
        Data::MLine(mline) => mline.transform(m).map_err(|(name, message)| TransformError::Fail(name, message))?,
        Data::Mesh(mesh) => mesh.vertices.iter_mut().for_each(|v| *v = m.transform(*v)),
        Data::Viewport | Data::Other | Data::Ole2Frame(_) | Data::Table { .. } | Data::Proxy { .. } => {
            return Err(TransformError::NotImplemented);
        }
        Data::Wipeout(w) => transform_wipeout(w, m)?,
        Data::Undrawn(u) => u.transform(m)?,
        Data::Hatch(h) => transform_hatch(h, m)?,
        Data::Ellipse { center, major_axis, ratio, start_param, end_param, extrusion } => {
            // `Ellipse.transform`: the construction tool transformed, its attributes set as ezdxf sets them
            let mut e = ConstructionEllipse::new(*center, *major_axis, *extrusion, *ratio, *start_param, *end_param, true)
                .ok_or_else(|| TransformError::Fail("ValueError".to_owned(), "Invalid major axis (null vector).".to_owned()))?;
            e.transform(m).map_err(|(name, message)| TransformError::Fail(name, message))?;
            *center = e.center;
            *major_axis = e.major_axis;
            // a null extrusion is replaced by its default
            *extrusion = if NULLVEC.isclose(e.extrusion, 1e-9, 1e-12) { Z_AXIS } else { e.extrusion };
            *ratio = valid_axis_ratio(python::max(e.ratio, 1e-6));
            *start_param = e.start_param;
            *end_param = e.end_param;
        }
        Data::Polyline { flags, elevation, start_width, end_width, extrusion, vertices, .. } => {
            if *flags & (8 | 16 | 64) == 0 {
                // a 2D polyline: in its OCS, all vertices at the height of the first
                let ocs = OcsTransform::new(*extrusion, m);
                if !ocs.scale_uniform && vertices.iter().any(|v| v.bulge != 0.0) {
                    return Err(TransformError::NonUniformScaling);
                }
                let z = elevation.map(|e| e.z);
                if vertices.iter().any(|v| !v.placed) {
                    return Err(if z.is_some() {
                        TransformError::Fail(
                            "AttributeError".to_owned(),
                            "'NoneType' object has no attribute 'replace'".to_owned(),
                        )
                    } else {
                        without_place()
                    });
                }
                let locations: Vec<Vec3> =
                    vertices.iter().map(|v| ocs.transform_vertex(z.map_or(v.location, |z| v.location.with_z(z)))).collect();
                if let Some(first) = locations.first() {
                    *elevation = Some(Vec3::new(0.0, 0.0, first.z));
                }
                for (v, location) in vertices.iter_mut().zip(locations) {
                    v.location = location;
                    if v.start_width_set {
                        v.start_width = ocs.transform_width(v.start_width);
                    }
                    if v.end_width_set {
                        v.end_width = ocs.transform_width(v.end_width);
                    }
                }
                *start_width = ocs.transform_width(*start_width);
                *end_width = ocs.transform_width(*end_width);
                *extrusion = ocs.new_extrusion();
            } else {
                // `DXFVertex.transform`: the face records stay
                for v in vertices.iter_mut().filter(|v| v.flags & (64 | 128) != 128) {
                    if !v.placed {
                        return Err(without_place());
                    }
                    v.location = m.transform(v.location);
                }
            }
        }
        Data::Dimension(d) => {
            // `Dimension.transform`: its points; the entities it took along only when it has no insertion point
            let ocs = OcsTransform::new(d.extrusion, m);
            d.text_midpoint = d.text_midpoint.map(|p| ocs.transform_vertex(p));
            d.insert = d.insert.map(|p| ocs.transform_vertex(p));
            d.extrusion = ocs.new_extrusion();
            if d.insert.is_none()
                && let Some(content) = &mut d.content
            {
                for e in content.iter_mut() {
                    match transform(e, m) {
                        Ok(()) | Err(TransformError::NotImplemented | TransformError::NonUniformScaling) => {}
                        Err(TransformError::InsertTransformation) => {
                            // ezdxf asks for the block reference of a DIMENSION then
                            return Err(TransformError::Fail("AssertionError".to_owned(), String::new()));
                        }
                        Err(f) => return Err(f),
                    }
                }
            }
        }
    }
    Ok(())
}

/// The smallest ratio of the axes of an ELLIPSE.
const MIN_RATIO: f64 = 1e-10;

/// The ratio of an ELLIPSE as its validator leaves it: `clamp_axis_ratio` of one out of range.
fn valid_axis_ratio(ratio: f64) -> f64 {
    if (MIN_RATIO..1.0 + 1e-9).contains(&ratio.abs()) { ratio } else { clamp_axis_ratio(ratio) }
}

/// `clamp_axis_ratio`: into the range from 1e-10 to 1, the sign kept.
pub(crate) fn clamp_axis_ratio(ratio: f64) -> f64 {
    let sign = if ratio < 0.0 { -1.0 } else { 1.0 };
    let r = ratio.abs();
    if r < MIN_RATIO {
        MIN_RATIO * sign
    } else if r > 1.0 {
        sign
    } else {
        r * sign
    }
}

/// `Ellipse.from_arc(entity)`: the ELLIPSE ezdxf makes of a CIRCLE or ARC a scaling that is not uniform cannot
/// transform.
///
/// # Errors
/// `ValueError` of ezdxf for a null extrusion.
pub fn ellipse_of_arc(data: &Data) -> Result<Data, TransformError> {
    let (center, radius, extrusion, start_angle, end_angle) = match *data {
        Data::Circle { center, radius, extrusion } => (center, radius, extrusion, 0.0, 360.0),
        Data::Arc { center, radius, start_angle, end_angle, extrusion } => (center, radius, extrusion, start_angle, end_angle),
        _ => return Err(TransformError::NotImplemented),
    };
    let e = ConstructionEllipse::from_arc(center, radius, extrusion, start_angle, end_angle).ok_or_else(|| {
        let Vec3 { x, y, z } = extrusion;
        TransformError::Fail("ValueError".to_owned(), format!("Invalid extrusion: ({x:?}, {y:?}, {z:?})"))
    })?;
    Ok(Data::Ellipse {
        center: e.center,
        major_axis: e.major_axis,
        ratio: python::max(e.ratio, 1e-6),
        start_param: e.start_param,
        end_param: e.end_param,
        extrusion: e.extrusion,
    })
}

/// `virtual_lwpolyline_entities` and `virtual_polyline2d_entities`: the LINEs and ARCs of a 2D polyline, which
/// ezdxf transforms instead of a polyline with arcs a scaling that is not uniform cannot transform.
///
/// # Errors
/// `DXFValueError` of ezdxf for a transparency it does not take.
pub fn virtual_polyline_entities(e: &Entity) -> Result<Vec<Entity>, TransformError> {
    let (mut points, closed, elevation, extrusion) = match &e.data {
        Data::LwPolyline { points, flags, elevation, extrusion, .. } => {
            (points.iter().map(|p| (p[0], p[1], p[4])).collect::<Vec<_>>(), flags & 1 != 0, *elevation, *extrusion)
        }
        Data::Polyline { flags, elevation, extrusion, vertices, .. } if flags & (8 | 16 | 64) == 0 => (
            vertices.iter().map(|v| (v.location.x, v.location.y, v.bulge)).collect(),
            flags & 1 != 0,
            elevation.map_or(0.0, |e| e.z),
            *extrusion,
        ),
        _ => return Ok(Vec::new()),
    };
    if points.len() < 2 {
        return Ok(Vec::new());
    }
    if closed {
        points.push(points[0]);
    }
    // `graphic_properties()`, as `factory.new` takes them
    let g = &e.graphic;
    let graphic = Graphic {
        layer: g.layer.clone(),
        linetype: g.linetype.clone(),
        color: g.color,
        paperspace: None,
        lineweight: g.lineweight,
        ltscale: g.ltscale.map(|s| if s > 0.0 { s } else { 1.0 }),
        invisible: None,
        true_color: g.true_color,
        transparency: g.transparency,
    };
    let given = !extrusion.is_null();
    let ocs = Ocs::new(if given { extrusion } else { Z_AXIS });
    let mut out = Vec::new();
    let mut prev: Option<(Vec3, f64)> = None;
    for (x, y, bulge) in points {
        let point = Vec3::new(x, y, elevation);
        let Some((prev_point, prev_bulge)) = prev else {
            prev = Some((point, bulge));
            continue;
        };
        let part = if prev_bulge == 0.0 {
            Some(("LINE", Data::Line { start: ocs.to_wcs(prev_point), end: ocs.to_wcs(point), extrusion: Z_AXIS }))
        } else {
            let (center, start, end, radius) = bulge_to_arc(prev_point.vec2(), point.vec2(), prev_bulge);
            (radius > 0.0).then(|| {
                let data = Data::Arc {
                    center: Vec3::new(center.x, center.y, elevation),
                    radius,
                    start_angle: start * RAD2DEG,
                    end_angle: end * RAD2DEG,
                    extrusion: if given { extrusion } else { Z_AXIS },
                };
                ("ARC", data)
            })
        };
        if let Some((kind, data)) = part {
            if let Some(t) = graphic.transparency
                && t != 0x0100_0000
                && t & 0x0200_0000 == 0
            {
                return Err(TransformError::Fail(
                    "DXFValueError".to_owned(),
                    format!("Invalid value {t} for attribute \"transparency\" in entity {kind}(#None)."),
                ));
            }
            out.push(Entity {
                kind: kind.to_owned(),
                handle: String::new(),
                owner: String::new(),
                graphic: graphic.clone(),
                data,
                xdata: Vec::new(),
            });
        }
        prev = Some((point, bulge));
    }
    Ok(out)
}

/// `OCSTransform.transform_2d_vertex(vertex, elevation)`.
fn transform_2d_vertex(ocs: &OcsTransform<'_>, v: Vec3, elevation: f64) -> Vec3 {
    ocs.transform_vertex(v.with_z(elevation)).with_z(0.0)
}

/// `BoundaryPaths.polyline_to_edge_paths(just_with_bulge=True)`: a polyline path with arcs as an edge path, which
/// keeps no flags.
fn polyline_to_edge_path(closed: bool, vertices: &[(f64, f64, f64)]) -> BoundaryPath {
    let mut vertices = vertices.to_vec();
    if closed && let Some(&first) = vertices.first() {
        vertices.push(first);
    }
    let mut edges = Vec::new();
    let mut prev: Option<(Vec3, f64)> = None;
    for &(x, y, bulge) in &vertices {
        let point = Vec3::new(x, y, 0.0);
        let Some((prev_point, prev_bulge)) = prev else {
            prev = Some((point, bulge));
            continue;
        };
        if prev_bulge == 0.0 {
            edges.push(Edge::Line { start: prev_point, end: point });
        } else {
            let (center, start, end, radius) = bulge_to_arc(prev_point.vec2(), point.vec2(), prev_bulge);
            let check = center + Vec2::from_angle(start, radius);
            let ccw = check.isclose(prev_point.vec2(), 1e-9, 1e-9);
            let start_angle = python::modulo(start * RAD2DEG, 360.0);
            let mut end_angle = python::modulo(end * RAD2DEG, 360.0);
            if near(start_angle, end_angle, 1e-9, 0.0) && near(start_angle, 0.0, 1e-9, 0.0) {
                end_angle = 360.0;
            }
            edges.push(Edge::Arc { center: center.vec3(), radius, start_angle, end_angle, ccw });
        }
        prev = Some((point, bulge));
    }
    BoundaryPath::Edges { flags: 0, edges }
}

/// `EllipseEdge.transform(ocs, elevation)`.
fn transform_ellipse_edge(ocs: &OcsTransform<'_>, edge: &mut Edge, elevation: f64) -> Result<(), TransformError> {
    let Edge::Ellipse { center, major_axis, ratio, start_angle, end_angle, .. } = edge else { return Ok(()) };
    let fail = |(name, message): (String, String)| TransformError::Fail(name, message);
    let angle_to_param = |ratio: f64, angle: f64| -> Result<f64, TransformError> {
        if ratio == 0.0 {
            return Err(TransformError::Fail("ZeroDivisionError".to_owned(), "float division by zero".to_owned()));
        }
        let (cos, sin) = python::cos_sin(angle);
        Ok(python::modulo((sin / ratio).atan2(cos), TAU))
    };
    let start_param = angle_to_param(*ratio, *start_angle * DEG2RAD)?;
    let end_param = angle_to_param(*ratio, *end_angle * DEG2RAD)?;
    let mut e = ConstructionEllipse::new(*center, *major_axis, Z_AXIS, *ratio, start_param, end_param, true)
        .ok_or_else(|| TransformError::Fail("ValueError".to_owned(), "Invalid major axis (null vector).".to_owned()))?;
    e.center = ocs.old.to_wcs(e.center.with_z(elevation));
    e.major_axis = ocs.old.to_wcs(e.major_axis);
    e.extrusion = ocs.old.uz();
    e.transform(ocs.m).map_err(fail)?;
    *center = ocs.new.from_wcs(e.center).with_z(0.0);
    *major_axis = ocs.new.from_wcs(e.major_axis).with_z(0.0);
    *ratio = e.ratio;
    // `param_to_angle` of the new ratio, in degrees from 0 to 360
    let param_to_angle = |param: f64| {
        let (cos, sin) = python::cos_sin(param);
        (sin * e.ratio).atan2(cos) * RAD2DEG
    };
    *start_angle = python::modulo(param_to_angle(e.start_param), 360.0);
    *end_angle = python::modulo(param_to_angle(e.end_param), 360.0);
    if near(*end_angle, 0.0, 1e-9, 0.0) {
        *end_angle = 360.0;
    }
    Ok(())
}

/// `round(value, 10)` of `scale_pattern`.
fn round10(value: f64) -> f64 {
    python::round_to(value, 10)
}

/// `DXFPolygon.transform(m)` of a HATCH: its boundary paths, elevation, extrusion and pattern.
fn transform_hatch(h: &mut Hatch, m: &Matrix44) -> Result<(), TransformError> {
    let ocs = OcsTransform::new(h.extrusion, m);
    let elevation = h.elevation.z;
    // `BoundaryPaths.transform(ocs, elevation)`: arcs become ellipses under a scaling that is not uniform
    if !ocs.scale_uniform {
        for path in &mut h.paths {
            if let BoundaryPath::Polyline { closed, vertices, .. } = path
                && vertices.iter().any(|v| v.2 != 0.0)
            {
                *path = polyline_to_edge_path(*closed, vertices);
            }
        }
        for path in &mut h.paths {
            if let BoundaryPath::Edges { edges, .. } = path {
                for edge in edges.iter_mut() {
                    if let Edge::Arc { center, radius, start_angle, end_angle, ccw } = *edge {
                        *edge = Edge::Ellipse {
                            center,
                            major_axis: Vec3::new(radius, 0.0, 0.0),
                            ratio: 1.0,
                            start_angle,
                            end_angle,
                            ccw,
                        };
                    }
                }
            }
        }
    }
    for path in &mut h.paths {
        match path {
            BoundaryPath::Polyline { vertices, .. } => {
                for v in vertices.iter_mut() {
                    if v.2 != 0.0 && !ocs.scale_uniform {
                        return Err(TransformError::NonUniformScaling);
                    }
                    let p = ocs.transform_vertex(Vec3::new(v.0, v.1, elevation));
                    *v = (p.x, p.y, v.2);
                }
            }
            BoundaryPath::Edges { edges, .. } => {
                for edge in edges.iter_mut() {
                    match edge {
                        Edge::Line { start, end } => {
                            *start = transform_2d_vertex(&ocs, *start, elevation);
                            *end = transform_2d_vertex(&ocs, *end, elevation);
                        }
                        Edge::Arc { center, radius, start_angle, end_angle, .. } => {
                            *center = transform_2d_vertex(&ocs, *center, elevation);
                            *radius = ocs.transform_length(Vec3::new(*radius, 0.0, 0.0));
                            if near(arc_angle_span_deg(*start_angle, *end_angle), 360.0, 1e-9, 0.0) {
                                *start_angle = ocs.transform_deg_angle(*start_angle);
                                *end_angle = *start_angle + 360.0;
                            } else {
                                *start_angle = ocs.transform_deg_angle(*start_angle);
                                *end_angle = ocs.transform_deg_angle(*end_angle);
                            }
                        }
                        Edge::Ellipse { .. } => transform_ellipse_edge(&ocs, edge, elevation)?,
                        Edge::Spline { control_points, fit_points, start_tangent, end_tangent, .. } => {
                            for p in control_points.iter_mut().chain(fit_points.iter_mut()) {
                                *p = transform_2d_vertex(&ocs, *p, elevation);
                            }
                            for t in [start_tangent, end_tangent].into_iter().flatten() {
                                *t = ocs.transform_direction(t.with_z(elevation)).with_z(0.0);
                            }
                        }
                    }
                }
            }
        }
    }
    h.elevation = Vec3::new(0.0, 0.0, ocs.transform_vertex(Vec3::new(0.0, 0.0, elevation)).z);
    h.extrusion = ocs.new_extrusion();
    if let Some(pattern) = &mut h.pattern {
        let factor = ocs.transform_length(X_AXIS);
        let angle = ocs.transform_deg_angle(0.0);
        for line in pattern.iter_mut() {
            // `Pattern.scale(factor, angle)`; the base points are then placed as the vertices are, from where they were
            let mut offset = Vec2::new(line.offset.0, line.offset.1);
            let mut angle0 = line.angle;
            if angle != 0.0 {
                offset = offset.rotate(angle * DEG2RAD);
                angle0 = python::modulo(angle0 + angle, 360.0);
            }
            let placed = ocs.transform_vertex(Vec3::new(line.base_point.0, line.base_point.1, elevation));
            *line = PatternLine {
                angle: round10(angle0),
                base_point: (placed.x, placed.y),
                offset: (round10(offset.x * factor), round10(offset.y * factor)),
                dashes: line.dashes.iter().map(|d| round10(d * factor)).collect(),
            };
        }
        h.pattern_scale *= factor;
        h.pattern_angle += angle;
    }
    Ok(())
}

/// `Circle._transform`.
fn transform_circle(
    ocs: &OcsTransform<'_>,
    center: &mut Vec3,
    radius: &mut f64,
    extrusion: &mut Vec3,
) -> Result<(), TransformError> {
    if !ocs.scale_uniform {
        return Err(TransformError::NonUniformScaling);
    }
    *extrusion = ocs.new_extrusion();
    *center = ocs.transform_vertex(*center);
    *radius = ocs.transform_length(Vec3::new(*radius, 0.0, 0.0));
    Ok(())
}

/// `Text.transform`, of ATTRIB and ATTDEF, too.
fn transform_text(t: &mut Text, m: &Matrix44) {
    if t.align_point.is_none() {
        t.align_point = Some(t.insert);
    }
    let ocs = OcsTransform::new(t.extrusion, m);
    t.insert = ocs.transform_vertex(t.insert);
    t.align_point = t.align_point.map(|p| ocs.transform_vertex(p));
    let old_rotation = t.rotation;
    let new_rotation = ocs.transform_deg_angle(old_rotation);
    let x_scale = ocs.transform_length(Vec3::from_deg_angle(old_rotation, 1.0));
    let mut y_scale = ocs.transform_length(Vec3::from_deg_angle(old_rotation + 90.0, 1.0));
    if !ocs.scale_uniform {
        let oblique_vec = Vec3::from_deg_angle(old_rotation + 90.0 - t.oblique, 1.0);
        let new_oblique_deg = new_rotation + 90.0 - ocs.transform_direction(oblique_vec).angle_deg();
        t.oblique = new_oblique_deg;
        y_scale *= (new_oblique_deg * DEG2RAD).cos();
    }
    t.width *= x_scale / y_scale;
    t.height *= y_scale;
    t.rotation = new_rotation;
    t.extrusion = ocs.new_extrusion();
}

/// `MText.transform`.
fn transform_mtext(t: &mut MText, m: &Matrix44) -> Result<(), TransformError> {
    let old_extrusion = t.extrusion;
    let (new_extrusion, _) = transform_extrusion(old_extrusion, m);
    convert_rotation_to_text_direction(t);
    let divided = |v: Vec3| crate::mtext::divided(v).map_err(failed);
    let old_text_direction = t.text_direction.unwrap_or(X_AXIS);
    let new_text_direction = m.transform_direction(old_text_direction);
    let old_vertical_direction = old_extrusion.cross(old_text_direction);
    let old_char_height = t.char_height;
    let old_char_height_vec = divided(old_vertical_direction)?.normalize(old_char_height);
    let new_char_height_vec = m.transform_direction(old_char_height_vec);
    let oblique = divided(new_text_direction)?.angle_between(divided(new_char_height_vec)?);
    let new_char_height = new_char_height_vec.magnitude() * oblique.sin();
    // only a height above nought is valid
    t.char_height = if new_char_height > 0.0 { new_char_height } else { 2.5 };
    if !isclose(old_char_height, new_char_height, 1e-9, 0.0) && old_char_height.abs() > 1e-12 {
        t.text = crate::mtext::scale_heights(&t.text, new_char_height / old_char_height);
    }
    if let Some(width) = t.width {
        let width_vec = old_text_direction.normalize(width);
        t.width = Some(m.transform_direction(width_vec).magnitude());
    }
    t.insert = m.transform(t.insert);
    t.text_direction = Some(if new_text_direction.is_null() { X_AXIS } else { new_text_direction });
    t.extrusion = new_extrusion;
    if let Some(columns) = &mut t.columns {
        let hscale = m.transform_direction(old_text_direction.normalize(1.0)).magnitude();
        let vscale = m.transform_direction(old_vertical_direction.normalize(1.0)).magnitude();
        columns.scale(hscale, vscale);
        for mtext in &mut columns.linked {
            transform_mtext(mtext, m)?;
        }
    }
    Ok(())
}

/// `MText.convert_rotation_to_text_direction`.
pub fn convert_rotation_to_text_direction(t: &mut MText) {
    if let Some(rotation) = t.rotation {
        if t.text_direction.is_none() {
            t.text_direction = Some(Ocs::new(t.extrusion).to_wcs(Vec3::from_deg_angle(rotation, 1.0)));
        }
        t.rotation = None;
    }
}

/// `ImageBase.transform`: Python stops at an attribute the file leaves out.
pub(crate) fn transform_wipeout(w: &mut Wipeout, m: &Matrix44) -> Result<(), TransformError> {
    w.insert = Some(m.transform(w.insert.ok_or_else(without_place)?));
    w.u_pixel = Some(m.transform_direction(w.u_pixel.ok_or_else(without_place)?));
    w.v_pixel = Some(m.transform_direction(w.v_pixel.ok_or_else(without_place)?));
    Ok(())
}

/// `Insert.transform` without its attributes: `InsertCoordinateSystem.transform`.
pub(crate) fn transform_insert(ins: &mut Insert, m: &Matrix44) -> Result<(), TransformError> {
    if !ins.placed {
        return Err(without_place());
    }
    const TOL: f64 = 1e-12;
    let ocs = Ocs::new(ins.extrusion);
    let ux = m.transform_direction(ocs.ux());
    let uy = m.transform_direction(ocs.uy());
    let uz = m.transform_direction(ocs.uz());
    let x_scale = ux.magnitude() * ins.xscale;
    let mut y_scale = uy.magnitude() * ins.yscale;
    let z_scale = uz.magnitude() * ins.zscale;
    let (ux, uy, uz) = (ux.normalize(1.0), uy.normalize(1.0), uz.normalize(1.0));
    if ux.dot(uz).abs() > TOL || ux.dot(uy).abs() > TOL || uz.dot(uy).abs() > TOL {
        return Err(TransformError::InsertTransformation);
    }
    let expected_uy = uz.cross(ux);
    if !expected_uy.isclose(uy, 1e-9, TOL) {
        y_scale = -y_scale;
    }
    let ocs_transform = OcsTransform::from_ocs(Ocs::new(ins.extrusion), Ocs::new(uz), m);
    ins.insert = ocs_transform.transform_vertex(ins.insert);
    ins.rotation = ocs_transform.transform_deg_angle(ins.rotation);
    ins.extrusion = uz;
    // the attributes refuse a scale of zero (`is_not_zero`, within 1e-12), and take their default 1 instead
    let fixed = |s: f64| if s.abs() <= TOL { 1.0 } else { s };
    (ins.xscale, ins.yscale, ins.zscale) = (fixed(x_scale), fixed(y_scale), fixed(z_scale));
    Ok(())
}
