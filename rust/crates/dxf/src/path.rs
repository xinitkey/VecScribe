//! `ezdxf.path`: a path of lines and cubic curves, what entities become before they are flattened to lines, with the
//! object coordinate system and the construction ellipse its converters use.

use crate::math::{
    Bezier4P, DEG2RAD, EllipseParts, FlatteningError, Matrix44, NULLVEC, TAU, Vec2, Vec3, X_AXIS, Y_AXIS, Z_AXIS,
    arc_angle_span_rad, cubic_bezier_from_ellipse,
};

/// `OCS(extrusion)`: the object coordinate system of an entity.
#[derive(Debug, Clone, Copy)]
pub struct Ocs {
    pub transform: bool,
    pub matrix: Matrix44,
}

impl Ocs {
    #[must_use]
    pub fn new(extrusion: Vec3) -> Self {
        let az = extrusion.normalize(1.0);
        let transform = !az.isclose(Z_AXIS, 1e-9, 1e-12);
        if !transform {
            return Self { transform, matrix: Matrix44::IDENTITY };
        }
        const ONE_OVER_64: f64 = 1.0 / 64.0;
        let ax = if az.x.abs() < ONE_OVER_64 && az.y.abs() < ONE_OVER_64 { Y_AXIS.cross(az) } else { Z_AXIS.cross(az) };
        let ax = ax.normalize(1.0);
        let ay = az.cross(ax).normalize(1.0);
        Self { transform, matrix: Matrix44::ucs(ax, ay, az, NULLVEC) }
    }

    /// `to_wcs(point)`.
    #[must_use]
    pub fn to_wcs(&self, p: Vec3) -> Vec3 {
        if self.transform { self.matrix.transform_direction(p) } else { p }
    }

    /// `from_wcs(point)`.
    #[must_use]
    pub fn from_wcs(&self, p: Vec3) -> Vec3 {
        if self.transform { self.matrix.ucs_direction_from_wcs(p) } else { p }
    }

    /// `ux`.
    #[must_use]
    pub fn ux(&self) -> Vec3 {
        if self.transform { self.matrix.ux() } else { X_AXIS }
    }

    /// `uy`.
    #[must_use]
    pub fn uy(&self) -> Vec3 {
        if self.transform { self.matrix.uy() } else { Y_AXIS }
    }

    /// `uz`.
    #[must_use]
    pub fn uz(&self) -> Vec3 {
        if self.transform { self.matrix.uz() } else { Z_AXIS }
    }
}

/// `minor_axis(major_axis, extrusion, ratio)`.
#[must_use]
pub fn minor_axis(major_axis: Vec3, extrusion: Vec3, ratio: f64) -> Vec3 {
    extrusion.cross(major_axis).normalize(major_axis.magnitude() * ratio)
}

/// `vertex(param, major_axis, minor_axis, center, ratio)`: a point of an ellipse.
#[must_use]
pub fn ellipse_vertex(param: f64, major_axis: Vec3, minor_axis: Vec3, center: Vec3, ratio: f64) -> Vec3 {
    let x_axis = major_axis.normalize(1.0);
    let y_axis = minor_axis.normalize(1.0);
    let radius_x = major_axis.magnitude();
    let radius_y = radius_x * ratio;
    // `math.cos`, `math.sin`: two calls, as Python makes them
    let (cos, sin) = crate::math::cos_sin(param);
    let x = x_axis * (cos * radius_x);
    let y = y_axis * (sin * radius_y);
    center + x + y
}

/// `rytz_axis_construction(d1, d2)`: the axes and ratio of an ellipse of two conjugated half-diameters.
///
/// # Errors
/// `ArithmeticError` of ezdxf for half-diameters that are not conjugated.
fn rytz_axis_construction(d1: Vec3, d2: Vec3) -> Result<(Vec3, Vec3, f64), (String, String)> {
    let fail = || ("ArithmeticError".to_owned(), "Conjugated axis required, invalid source data.".to_owned());
    let q = d1;
    let p1 = if crate::math::isclose(d1.z, 0.0, 1e-9, 1e-9) && crate::math::isclose(d2.z, 0.0, 1e-9, 1e-9) {
        d2.orthogonal(false)
    } else {
        let extrusion = d1.cross(d2);
        extrusion.cross(d2).normalize(d2.magnitude())
    };
    let d = p1.lerp(q, 0.5);
    let radius = d.magnitude();
    let radius_vector = (q - p1).normalize(radius);
    let a = d - radius_vector;
    let b = d + radius_vector;
    if a.isclose(NULLVEC, 1e-9, 1e-12) || b.isclose(NULLVEC, 1e-9, 1e-12) {
        return Err(fail());
    }
    let major_axis_length = (a - q).magnitude();
    let minor_axis_length = (b - q).magnitude();
    if crate::math::isclose(major_axis_length, 0.0, 1e-9, 0.0) || crate::math::isclose(minor_axis_length, 0.0, 1e-9, 0.0) {
        return Err(fail());
    }
    let ratio = minor_axis_length / major_axis_length;
    Ok((b.normalize(major_axis_length), a.normalize(minor_axis_length), ratio))
}

/// `mid_param(start, end)`.
fn mid_param(start: f64, mut end: f64) -> f64 {
    if end < start {
        end += TAU;
    }
    (start + end) / 2.0
}

/// `ConstructionEllipse`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ConstructionEllipse {
    pub center: Vec3,
    pub major_axis: Vec3,
    pub extrusion: Vec3,
    pub ratio: f64,
    pub start_param: f64,
    pub end_param: f64,
    pub minor_axis: Vec3,
}

impl ConstructionEllipse {
    /// `ConstructionEllipse(center, major_axis, extrusion, ratio, start_param, end_param, ccw)`; `None` for a null
    /// major axis.
    #[must_use]
    pub fn new(
        center: Vec3,
        major_axis: Vec3,
        extrusion: Vec3,
        ratio: f64,
        start_param: f64,
        end_param: f64,
        ccw: bool,
    ) -> Option<Self> {
        if major_axis.isclose(NULLVEC, 1e-9, 1e-12) {
            return None;
        }
        let (start_param, end_param) = if ccw { (start_param, end_param) } else { (end_param, start_param) };
        Some(Self {
            center,
            major_axis,
            extrusion,
            ratio,
            start_param,
            end_param,
            minor_axis: minor_axis(major_axis, extrusion, ratio),
        })
    }

    /// `swap_axis()`: the minor axis becomes the major one.
    pub fn swap_axis(&mut self) {
        use std::f64::consts::FRAC_PI_2;
        self.major_axis = self.minor_axis;
        self.ratio = vecscribe_geometry::python::max(1.0 / self.ratio, 1e-6);
        self.minor_axis = minor_axis(self.major_axis, self.extrusion, self.ratio);
        // `math.isclose`
        let full = self.start_param == 0.0 && (self.end_param - TAU).abs() <= 1e-9 * self.end_param.abs().max(TAU);
        if !full {
            self.start_param = vecscribe_geometry::python::modulo(self.start_param - FRAC_PI_2, TAU);
            self.end_param = vecscribe_geometry::python::modulo(self.end_param - FRAC_PI_2, TAU);
        }
    }

    /// `transform(m)` in place.
    ///
    /// # Errors
    /// `ArithmeticError` of ezdxf for an ellipse flattened to a line.
    pub fn transform(&mut self, m: &Matrix44) -> Result<(), (String, String)> {
        let modulo = vecscribe_geometry::python::modulo;
        let isclose = crate::math::isclose;
        let new_center = m.transform(self.center);
        let (old_start_param, old_end_param) = (self.start_param, self.end_param);
        let (mut start_param, mut end_param) = (self.start_param, self.end_param);
        let old_minor_axis = minor_axis(self.major_axis, self.extrusion, self.ratio);
        let mut new_major_axis = m.transform_direction(self.major_axis);
        let mut new_minor_axis = m.transform_direction(old_minor_axis);
        let dot_product = new_major_axis.normalize(1.0).dot(new_minor_axis.normalize(1.0));
        let (mut new_ratio, new_extrusion, adjust_params);
        if dot_product.abs() > 1e-6 {
            (new_major_axis, new_minor_axis, new_ratio) = rytz_axis_construction(new_major_axis, new_minor_axis)?;
            new_extrusion = new_major_axis.cross(new_minor_axis).normalize(1.0);
            adjust_params = true;
        } else {
            new_ratio = new_minor_axis.magnitude() / new_major_axis.magnitude();
            new_extrusion = new_major_axis.cross(new_minor_axis).normalize(1.0);
            new_minor_axis = minor_axis(new_major_axis, new_extrusion, new_ratio);
            adjust_params = false;
        }
        if adjust_params && !isclose(start_param, end_param, 1e-9, 1e-9) {
            let x_axis = new_major_axis.normalize(1.0);
            let y_axis = new_minor_axis.normalize(1.0);
            let old_param_span = modulo(end_param - start_param, TAU);
            let param = |v: Vec3| {
                let dy = y_axis.dot(v) / new_ratio;
                let dx = x_axis.dot(v);
                modulo(dy.atan2(dx), TAU)
            };
            let start_point = m.transform(ellipse_vertex(start_param, self.major_axis, old_minor_axis, self.center, self.ratio));
            let end_point = m.transform(ellipse_vertex(end_param, self.major_axis, old_minor_axis, self.center, self.ratio));
            start_param = param(start_point - new_center);
            end_param = param(end_point - new_center);
            if isclose(old_param_span, std::f64::consts::PI, 1e-9, 1e-9) {
                let old_chk_point = m.transform(ellipse_vertex(
                    mid_param(old_start_param, old_end_param),
                    self.major_axis,
                    old_minor_axis,
                    self.center,
                    self.ratio,
                ));
                let new_chk_point =
                    ellipse_vertex(mid_param(start_param, end_param), new_major_axis, new_minor_axis, new_center, new_ratio);
                if !old_chk_point.isclose(new_chk_point, 1e-9, 1e-9) {
                    std::mem::swap(&mut start_param, &mut end_param);
                }
            } else {
                let new_param_span = modulo(end_param - start_param, TAU);
                if !isclose(old_param_span, new_param_span, 1e-9, 1e-9) {
                    std::mem::swap(&mut start_param, &mut end_param);
                }
            }
        }
        if new_ratio > 1.0 {
            new_major_axis = minor_axis(new_major_axis, new_extrusion, new_ratio);
            new_ratio = 1.0 / new_ratio;
            new_minor_axis = minor_axis(new_major_axis, new_extrusion, new_ratio);
            if !(isclose(start_param, 0.0, 1e-9, 0.0) && isclose(end_param, TAU, 1e-9, 0.0)) {
                let half_pi = std::f64::consts::PI / 2.0;
                start_param -= half_pi;
                end_param -= half_pi;
            }
        }
        start_param = modulo(start_param, TAU);
        end_param = modulo(end_param, TAU);
        if isclose(start_param, end_param, 1e-9, 0.0) {
            start_param = 0.0;
            end_param = TAU;
        }
        self.center = new_center;
        self.major_axis = new_major_axis;
        self.minor_axis = new_minor_axis;
        self.extrusion = new_extrusion;
        self.ratio = new_ratio;
        self.start_param = start_param;
        self.end_param = end_param;
        Ok(())
    }

    /// `ConstructionEllipse.from_arc(center, radius, extrusion, start_angle, end_angle)`, angles in degrees.
    #[must_use]
    pub fn from_arc(center: Vec3, radius: f64, extrusion: Vec3, start_angle: f64, end_angle: f64) -> Option<Self> {
        let radius = radius.abs();
        if NULLVEC.isclose(extrusion, 1e-9, 1e-12) {
            return None;
        }
        let ocs = Ocs::new(extrusion);
        let center = ocs.to_wcs(center);
        let major_axis = ocs.to_wcs(Vec3::new(radius, 0.0, 0.0));
        Self::new(center, major_axis, extrusion, 1.0, start_angle * DEG2RAD, end_angle * DEG2RAD, true)
    }

    /// `start_point`.
    #[must_use]
    pub fn start_point(&self) -> Vec3 {
        ellipse_vertex(self.start_param, self.major_axis, self.minor_axis, self.center, self.ratio)
    }

    /// `end_point`.
    #[must_use]
    pub fn end_point(&self) -> Vec3 {
        ellipse_vertex(self.end_param, self.major_axis, self.minor_axis, self.center, self.ratio)
    }

    /// `param_span`.
    #[must_use]
    pub fn param_span(&self) -> f64 {
        arc_angle_span_rad(self.start_param, self.end_param)
    }

    /// The curves of `cubic_bezier_from_ellipse(self, segments)`.
    ///
    /// # Errors
    /// The `ValueError` of ezdxf for a span of NaN.
    pub fn beziers(&self, segments: u32) -> Result<Vec<Bezier4P>, (String, String)> {
        cubic_bezier_from_ellipse(
            &EllipseParts {
                center: self.center,
                major_axis: self.major_axis,
                minor_axis: self.minor_axis,
                start_param: self.start_param,
                param_span: self.param_span(),
            },
            segments,
        )
    }
}

/// A command of a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    LineTo,
    MoveTo,
    Curve3To,
    Curve4To,
}

impl Command {
    const fn size(self) -> usize {
        match self {
            Self::LineTo | Self::MoveTo => 1,
            Self::Curve3To => 2,
            Self::Curve4To => 3,
        }
    }
}

/// `BoundaryPathState`: what a boundary path of a hatch is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BoundaryState {
    pub external: bool,
    pub derived: bool,
    pub textbox: bool,
    pub outermost: bool,
}

impl BoundaryState {
    /// `BoundaryPathState.from_flags(flags)`.
    #[must_use]
    pub fn from_flags(flags: i64) -> Self {
        Self { external: flags & 1 != 0, derived: flags & 4 != 0, textbox: flags & 8 != 0, outermost: flags & 16 != 0 }
    }
}

/// `ezdxf.path.Path`.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    vertices: Vec<Vec3>,
    start_index: Vec<usize>,
    commands: Vec<Command>,
    has_sub_paths: bool,
    pub user_data: Option<BoundaryState>,
}

impl Default for Path {
    fn default() -> Self {
        Self::new(NULLVEC)
    }
}

fn vertex_index(commands: &[Command]) -> Vec<usize> {
    let mut start = 1;
    commands
        .iter()
        .map(|c| {
            let s = start;
            start += c.size();
            s
        })
        .collect()
}

impl Path {
    #[must_use]
    pub fn new(start: Vec3) -> Self {
        Self { vertices: vec![start], start_index: Vec::new(), commands: Vec::new(), has_sub_paths: false, user_data: None }
    }

    /// `Path.from_vertices_and_commands(vertices, commands)`.
    #[must_use]
    pub fn from_vertices_and_commands(vertices: Vec<Vec3>, commands: Vec<Command>) -> Self {
        if vertices.is_empty() {
            return Self::default();
        }
        let has_sub_paths = commands.contains(&Command::MoveTo);
        Self { start_index: vertex_index(&commands), vertices, commands, has_sub_paths, user_data: None }
    }

    /// The number of commands.
    #[must_use]
    pub fn len(&self) -> usize {
        self.commands.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.commands.is_empty()
    }

    #[must_use]
    pub fn start(&self) -> Vec3 {
        self.vertices[0]
    }

    /// Sets the start of an empty path.
    pub fn set_start(&mut self, p: Vec3) {
        if self.commands.is_empty() {
            self.vertices[0] = p;
        }
    }

    #[must_use]
    pub fn end(&self) -> Vec3 {
        *self.vertices.last().expect("a path has a start")
    }

    #[must_use]
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }

    #[must_use]
    pub fn has_sub_paths(&self) -> bool {
        self.has_sub_paths
    }

    #[must_use]
    pub fn has_curves(&self) -> bool {
        self.commands.iter().any(|c| matches!(c, Command::Curve3To | Command::Curve4To))
    }

    /// `control_vertices()`.
    #[must_use]
    pub fn control_vertices(&self) -> Vec<Vec3> {
        if self.commands.is_empty() { Vec::new() } else { self.vertices.clone() }
    }

    /// All vertices, the start of an empty path too.
    #[must_use]
    pub fn vertices(&self) -> &[Vec3] {
        &self.vertices
    }

    /// `is_closed`.
    #[must_use]
    pub fn is_closed(&self) -> bool {
        self.vertices.len() > 1 && self.vertices[0].isclose(self.end(), 1e-9, 1e-12)
    }

    pub fn line_to(&mut self, p: Vec3) {
        self.commands.push(Command::LineTo);
        self.start_index.push(self.vertices.len());
        self.vertices.push(p);
    }

    pub fn move_to(&mut self, p: Vec3) {
        if self.commands.is_empty() {
            self.vertices[0] = p;
            return;
        }
        self.has_sub_paths = true;
        if self.commands.last() == Some(&Command::MoveTo) {
            self.commands.pop();
            self.vertices.pop();
            self.start_index.pop();
        }
        self.commands.push(Command::MoveTo);
        self.start_index.push(self.vertices.len());
        self.vertices.push(p);
    }

    pub fn curve3_to(&mut self, p: Vec3, ctrl: Vec3) {
        self.commands.push(Command::Curve3To);
        self.start_index.push(self.vertices.len());
        self.vertices.extend([ctrl, p]);
    }

    pub fn curve4_to(&mut self, p: Vec3, ctrl1: Vec3, ctrl2: Vec3) {
        self.commands.push(Command::Curve4To);
        self.start_index.push(self.vertices.len());
        self.vertices.extend([ctrl1, ctrl2, p]);
    }

    /// `close()`: a line to the start when the path is not closed.
    pub fn close(&mut self) {
        if !self.is_closed() {
            self.line_to(self.start());
        }
    }

    /// The elements: command, its vertices.
    pub fn elements(&self) -> impl Iterator<Item = (Command, &[Vec3])> + '_ {
        self.commands.iter().zip(&self.start_index).map(|(c, &si)| (*c, &self.vertices[si..si + c.size()]))
    }

    fn append_element(&mut self, c: Command, v: &[Vec3]) {
        match c {
            Command::LineTo => self.line_to(v[0]),
            Command::MoveTo => self.move_to(v[0]),
            Command::Curve3To => self.curve3_to(v[1], v[0]),
            Command::Curve4To => self.curve4_to(v[2], v[0], v[1]),
        }
    }

    /// `reversed()`.
    #[must_use]
    pub fn reversed(&self) -> Self {
        let mut path = self.clone();
        if path.commands.is_empty() {
            return path;
        }
        if path.commands.last() == Some(&Command::MoveTo) {
            path.commands.pop();
            path.vertices.pop();
            path.start_index.pop();
            path.has_sub_paths = path.commands.contains(&Command::MoveTo);
        }
        path.commands.reverse();
        path.vertices.reverse();
        path.start_index = vertex_index(&path.commands);
        path
    }

    /// `flattening(distance, segments)`: the points of the path, its curves flattened.
    ///
    /// # Errors
    /// A curve that cannot be flattened.
    pub fn flattening(&self, distance: f64, segments: u32) -> Result<Vec<Vec3>, FlatteningError> {
        let mut out = Vec::new();
        if self.commands.is_empty() {
            return Ok(out);
        }
        let mut start = self.vertices[0];
        out.push(start);
        for (c, v) in self.elements() {
            let end = match c {
                Command::LineTo | Command::MoveTo => {
                    out.push(v[0]);
                    v[0]
                }
                Command::Curve3To => {
                    // a quadratic curve as the cubic one of the same shape is not the same in numbers; text glyphs
                    // only have them and are not drawn here
                    let (ctrl, end) = (v[0], v[1]);
                    let c1 = start + (ctrl - start) * (2.0 / 3.0);
                    let c2 = end + (ctrl - end) * (2.0 / 3.0);
                    out.extend(Bezier4P { points: [start, c1, c2, end] }.flattening(distance, segments)?.into_iter().skip(1));
                    end
                }
                Command::Curve4To => {
                    let pts = Bezier4P { points: [start, v[0], v[1], v[2]] }.flattening(distance, segments)?;
                    out.extend(pts.into_iter().skip(1));
                    v[2]
                }
            };
            start = end;
        }
        Ok(out)
    }

    /// `to_wcs(ocs, elevation)`.
    pub fn to_wcs(&mut self, ocs: &Ocs, elevation: f64) {
        for v in &mut self.vertices {
            *v = ocs.to_wcs(v.with_z(elevation));
        }
    }

    /// `transform(m)`: a new path.
    #[must_use]
    pub fn transform(&self, m: &Matrix44) -> Self {
        let mut path = self.clone();
        for v in &mut path.vertices {
            *v = m.transform(*v);
        }
        path
    }

    /// `sub_paths()`.
    #[must_use]
    pub fn sub_paths(&self) -> Vec<Self> {
        let mut out = Vec::new();
        let mut path = Self::new(self.start());
        path.user_data = self.user_data;
        for (c, v) in self.elements() {
            if c == Command::MoveTo {
                out.push(std::mem::replace(&mut path, Self::new(v[0])));
                path.user_data = self.user_data;
            } else {
                path.append_element(c, v);
            }
        }
        out.push(path);
        out
    }

    /// `extend_multi_path(path)`.
    pub fn extend_multi_path(&mut self, path: &Self) {
        if path.is_empty() {
            return;
        }
        self.move_to(path.start());
        for (c, v) in path.elements() {
            self.append_element(c, v);
        }
    }

    /// `append_path(path)`.
    pub fn append_path(&mut self, path: &Self) {
        if path.is_empty() {
            return;
        }
        if self.commands.is_empty() {
            self.set_start(path.start());
        } else if !self.end().isclose(path.start(), 1e-9, 1e-12) {
            self.line_to(path.start());
        }
        for (c, v) in path.elements() {
            self.append_element(c, v);
        }
    }

    /// The path as `NumpyPath2d(path).to_path()` makes it: without its heights.
    #[must_use]
    pub fn flat(&self) -> Self {
        let mut path = self.clone();
        if path.commands.is_empty() {
            path.vertices.truncate(1);
        }
        for v in &mut path.vertices {
            v.z = 0.0;
        }
        path
    }
}

/// `add_bezier4p(path, curves)`.
pub fn add_bezier4p(path: &mut Path, curves: Vec<Bezier4P>) {
    let Some(last) = curves.last() else { return };
    let curves = if path.end().isclose(last.points[3], 1e-9, 1e-12) {
        curves.iter().rev().map(Bezier4P::reverse).collect()
    } else {
        curves
    };
    for curve in curves {
        let [start, ctrl1, ctrl2, end] = curve.points;
        if !start.isclose(path.end(), 1e-9, 1e-12) {
            path.line_to(start);
        }
        if start.isclose(ctrl1, 1e-15, 0.0) && end.isclose(ctrl2, 1e-15, 0.0) {
            path.line_to(end);
        } else {
            path.curve4_to(end, ctrl1, ctrl2);
        }
    }
}

/// `add_ellipse(path, ellipse, segments, reset=True)`.
///
/// # Errors
/// The `ValueError` of ezdxf for a span of NaN.
pub fn add_ellipse(path: &mut Path, ellipse: &ConstructionEllipse, segments: u32) -> Result<(), (String, String)> {
    if ellipse.param_span().abs() < 1e-9 {
        return Ok(());
    }
    if path.is_empty() {
        path.set_start(ellipse.start_point());
    }
    add_bezier4p(path, ellipse.beziers(segments)?);
    Ok(())
}

/// `bulge_to_arc(start, end, bulge)`: center, start angle, end angle (radians), radius.
#[must_use]
pub fn bulge_to_arc(start: Vec2, end: Vec2, bulge: f64) -> (Vec2, f64, f64, f64) {
    let angle = |a: Vec2, b: Vec2| (b - a).angle();
    let r = start.distance(end) * (1.0 + bulge * bulge) / 4.0 / bulge;
    let a = angle(start, end) + (std::f64::consts::PI / 2.0 - bulge.atan() * 2.0);
    let c = start + Vec2::from_angle(a, r);
    if bulge < 0.0 { (c, angle(c, end), angle(c, start), r.abs()) } else { (c, angle(c, start), angle(c, end), r.abs()) }
}

/// `numpy.linspace(start, stop, num)`.
#[must_use]
pub fn linspace(start: f64, stop: f64, num: usize) -> Vec<f64> {
    if num == 0 {
        return Vec::new();
    }
    if num == 1 {
        return vec![start];
    }
    let div = (num - 1) as f64;
    let delta = stop - start;
    let step = delta / div;
    let mut out: Vec<f64> = if step == 0.0 {
        (0..num).map(|i| (i as f64 / div) * delta + start).collect()
    } else {
        (0..num).map(|i| i as f64 * step + start).collect()
    };
    out[num - 1] = stop;
    out
}

const IS_CLOSE_TOL: f64 = 1e-10;

/// `add_2d_polyline(path, points, close, ocs, elevation, segments)`: points as (x, y, bulge).
///
/// # Errors
/// The `ValueError` of ezdxf for an arc of a bulge that turns by NaN.
pub fn add_2d_polyline(
    path: &mut Path,
    points: &[(f64, f64, f64)],
    close: bool,
    ocs: &Ocs,
    elevation: f64,
    segments: u32,
) -> Result<(), (String, String)> {
    let bulge_to = |path: &mut Path, p1: Vec3, p2: Vec3, bulge: f64| -> Result<(), (String, String)> {
        if p1.isclose(p2, IS_CLOSE_TOL, 0.0) {
            return Ok(());
        }
        let num_bez = segments.div_ceil(3) as usize;
        let (center, start_angle, end_angle, radius) = bulge_to_arc(p1.vec2(), p2.vec2(), bulge);
        let start_angle = vecscribe_geometry::python::modulo(start_angle, TAU);
        let mut end_angle = vecscribe_geometry::python::modulo(end_angle, TAU);
        if start_angle > end_angle {
            end_angle += TAU;
        }
        let angles = linspace(start_angle, end_angle, num_bez + 1);
        let mut curves = Vec::new();
        for i in 0..num_bez {
            if let Some(e) = ConstructionEllipse::from_arc(
                center.vec3(),
                radius,
                Z_AXIS,
                angles[i] * crate::math::RAD2DEG,
                angles[i + 1] * crate::math::RAD2DEG,
            ) {
                curves.extend(e.beziers(1)?);
            }
        }
        let Some(first) = curves.first() else { return Ok(()) };
        if first.points[0].isclose(p2, IS_CLOSE_TOL, 0.0) {
            curves = curves.iter().rev().map(Bezier4P::reverse).collect();
        }
        add_bezier4p(path, curves);
        Ok(())
    };
    let mut prev: Option<Vec3> = None;
    let mut prev_bulge = 0.0;
    for &(x, y, bulge) in points {
        let bulge = if bulge.abs() < 1e-6 { 0.0 } else { bulge };
        let point = Vec3::xy(x, y);
        let Some(p) = prev else {
            path.set_start(point);
            prev = Some(point);
            prev_bulge = bulge;
            continue;
        };
        if prev_bulge != 0.0 {
            bulge_to(path, p, point, prev_bulge)?;
        } else {
            path.line_to(point);
        }
        prev = Some(point);
        prev_bulge = bulge;
    }
    if close && !path.start().isclose(path.end(), IS_CLOSE_TOL, 0.0) {
        if prev_bulge != 0.0 {
            let (end, start) = (path.end(), path.start());
            bulge_to(path, end, start, prev_bulge)?;
        } else {
            path.line_to(path.start());
        }
    }
    if ocs.transform || elevation != 0.0 {
        path.to_wcs(ocs, elevation);
    }
    Ok(())
}

/// `from_vertices(vertices, close)`.
#[must_use]
pub fn from_vertices(vertices: &[Vec3], close: bool) -> Path {
    if vertices.len() < 2 {
        return Path::default();
    }
    let mut path = Path::new(vertices[0]);
    for v in &vertices[1..] {
        if !path.end().isclose(*v, 1e-9, 1e-12) {
            path.line_to(*v);
        }
    }
    if close {
        path.close();
    }
    path
}
