//! Vectors, matrices and curves of ezdxf, as its C extensions compute them.
//!
//! The extensions are C compiled with clang, which fuses a multiplication with the addition after it in the same
//! expression (`-ffp-contract=on`): `a*b + c*d` is `fma(a, b, c*d)`, the multiplication on the left being fused when
//! both are. Every such place here is a `mul_add`, or the last bit would differ now and then.

use std::ops::{Add, Mul, Neg, Sub};

use vecscribe_geometry::python::modulo;

/// `ABS_TOL` of the extensions.
pub const ABS_TOL: f64 = 1e-12;
/// `REL_TOL` of the extensions.
pub const REL_TOL: f64 = 1e-9;
/// `M_TAU` of the extensions, and `math.tau`.
pub const TAU: f64 = std::f64::consts::TAU;
/// `math.pi`.
pub const PI: f64 = std::f64::consts::PI;

/// `math.isclose(a, b, rel_tol, abs_tol)`, also what the extensions do.
#[must_use]
pub fn isclose(a: f64, b: f64, rel_tol: f64, abs_tol: f64) -> bool {
    if a == b {
        return true;
    }
    if a.is_infinite() || b.is_infinite() {
        return false;
    }
    let diff = (b - a).abs();
    diff <= (rel_tol * b).abs() || diff <= (rel_tol * a).abs() || diff <= abs_tol
}

/// `math.isclose(a, b)` with its own defaults.
#[must_use]
pub fn close(a: f64, b: f64) -> bool {
    isclose(a, b, 1e-9, 0.0)
}

/// `cos(angle), sin(angle)` in C, where clang makes one call of `__sincos_stret` of both; its sine now and then
/// differs in the last bit from `sin` alone.
#[must_use]
pub fn sincos(angle: f64) -> (f64, f64) {
    (angle.cos(), angle.sin())
}

/// `math.cos(angle), math.sin(angle)` of Python: two calls.
#[must_use]
pub fn cos_sin(angle: f64) -> (f64, f64) {
    vecscribe_geometry::python::cos_sin(angle)
}

/// `Vec3` of ezdxf.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

/// `X_AXIS`.
pub const X_AXIS: Vec3 = Vec3 { x: 1.0, y: 0.0, z: 0.0 };
/// `Y_AXIS`.
pub const Y_AXIS: Vec3 = Vec3 { x: 0.0, y: 1.0, z: 0.0 };
/// `Z_AXIS`.
pub const Z_AXIS: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 1.0 };
/// `NULLVEC`.
pub const NULLVEC: Vec3 = Vec3 { x: 0.0, y: 0.0, z: 0.0 };

impl std::ops::Div<f64> for Vec3 {
    type Output = Self;

    /// `__truediv__`: a multiplication by the reciprocal.
    fn div(self, factor: f64) -> Self {
        self * (1.0 / factor)
    }
}

impl std::ops::Div<f64> for Vec2 {
    type Output = Self;

    /// `__truediv__`: a multiplication by the reciprocal.
    fn div(self, factor: f64) -> Self {
        self * (1.0 / factor)
    }
}

impl Vec3 {
    #[must_use]
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    /// `Vec3(x, y)`.
    #[must_use]
    pub const fn xy(x: f64, y: f64) -> Self {
        Self { x, y, z: 0.0 }
    }

    /// `Vec3.from_angle(angle, length)`.
    #[must_use]
    pub fn from_angle(angle: f64, length: f64) -> Self {
        let (c, s) = sincos(angle);
        Self { x: c * length, y: s * length, z: 0.0 }
    }

    /// `Vec3.from_deg_angle(angle, length)`.
    #[must_use]
    pub fn from_deg_angle(angle: f64, length: f64) -> Self {
        Self::from_angle(angle * DEG2RAD, length)
    }

    #[must_use]
    pub fn dot(self, o: Self) -> f64 {
        self.z.mul_add(o.z, self.x.mul_add(o.x, self.y * o.y))
    }

    #[must_use]
    pub fn cross(self, o: Self) -> Self {
        Self {
            x: self.y.mul_add(o.z, -(self.z * o.y)),
            y: self.z.mul_add(o.x, -(self.x * o.z)),
            z: self.x.mul_add(o.y, -(self.y * o.x)),
        }
    }

    /// `magnitude_square`.
    #[must_use]
    pub fn magnitude_square(self) -> f64 {
        self.z.mul_add(self.z, self.x.mul_add(self.x, self.y * self.y))
    }

    #[must_use]
    pub fn magnitude(self) -> f64 {
        self.magnitude_square().sqrt()
    }

    /// `magnitude_xy`: the C library's `hypot`.
    #[must_use]
    pub fn magnitude_xy(self) -> f64 {
        self.x.hypot(self.y)
    }

    #[must_use]
    pub fn distance(self, o: Self) -> f64 {
        let (dx, dy, dz) = (self.x - o.x, self.y - o.y, self.z - o.z);
        dz.mul_add(dz, dx.mul_add(dx, dy * dy)).sqrt()
    }

    #[must_use]
    pub fn normalize(self, length: f64) -> Self {
        self * (length / self.magnitude())
    }

    #[must_use]
    pub fn lerp(self, o: Self, factor: f64) -> Self {
        Self {
            x: (o.x - self.x).mul_add(factor, self.x),
            y: (o.y - self.y).mul_add(factor, self.y),
            z: (o.z - self.z).mul_add(factor, self.z),
        }
    }

    /// `angle`: of the projection onto the xy-plane.
    #[must_use]
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }

    /// `angle_deg`.
    #[must_use]
    pub fn angle_deg(self) -> f64 {
        self.y.atan2(self.x) * RAD2DEG
    }

    #[must_use]
    pub fn isclose(self, o: Self, rel_tol: f64, abs_tol: f64) -> bool {
        isclose(self.x, o.x, rel_tol, abs_tol) && isclose(self.y, o.y, rel_tol, abs_tol) && isclose(self.z, o.z, rel_tol, abs_tol)
    }

    /// `isclose` with the defaults of the extensions.
    #[must_use]
    pub fn near(self, o: Self) -> bool {
        self.isclose(o, REL_TOL, ABS_TOL)
    }

    #[must_use]
    pub fn is_null(self) -> bool {
        self.x.abs() <= ABS_TOL && self.y.abs() <= ABS_TOL && self.z.abs() <= ABS_TOL
    }

    /// `orthogonal(ccw)`.
    #[must_use]
    pub fn orthogonal(self, ccw: bool) -> Self {
        if ccw { Self::new(-self.y, self.x, self.z) } else { Self::new(self.y, -self.x, self.z) }
    }

    /// `rotate(angle)` about the z-axis.
    #[must_use]
    pub fn rotate(self, angle: f64) -> Self {
        let a = self.y.atan2(self.x) + angle;
        let m = self.x.hypot(self.y);
        Self { z: self.z, ..Self::from_angle(a, m) }
    }

    /// `rotate_deg(angle)`.
    #[must_use]
    pub fn rotate_deg(self, angle: f64) -> Self {
        self.rotate(angle * DEG2RAD)
    }

    /// `project(other)`.
    #[must_use]
    pub fn project(self, o: Self) -> Self {
        let uv = self.normalize(1.0);
        uv * uv.dot(o)
    }

    /// `angle_between(other)`.
    #[must_use]
    pub fn angle_between(self, o: Self) -> f64 {
        self.normalize(1.0).dot(o.normalize(1.0)).clamp(-1.0, 1.0).acos()
    }

    /// `replace(z=…)`.
    #[must_use]
    pub const fn with_z(self, z: f64) -> Self {
        Self { z, ..self }
    }

    /// `vec2`.
    #[must_use]
    pub const fn vec2(self) -> Vec2 {
        Vec2 { x: self.x, y: self.y }
    }

    /// `is_parallel(other)`.
    #[must_use]
    pub fn is_parallel(self, o: Self, rel_tol: f64, abs_tol: f64) -> bool {
        let (v1, v2) = (self.normalize(1.0), o.normalize(1.0));
        v1.isclose(v2, rel_tol, abs_tol) || v1.isclose(-v2, rel_tol, abs_tol)
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f64> for Vec3 {
    type Output = Self;
    fn mul(self, f: f64) -> Self {
        Self::new(self.x * f, self.y * f, self.z * f)
    }
}

impl Neg for Vec3 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y, -self.z)
    }
}

/// `Vec2` of ezdxf.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2 {
    pub x: f64,
    pub y: f64,
}

impl Vec2 {
    #[must_use]
    pub const fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// `Vec2.from_angle(angle, length)`.
    #[must_use]
    pub fn from_angle(angle: f64, length: f64) -> Self {
        let (c, s) = sincos(angle);
        Self { x: c * length, y: s * length }
    }

    #[must_use]
    pub fn dot(self, o: Self) -> f64 {
        self.x.mul_add(o.x, self.y * o.y)
    }

    #[must_use]
    pub fn det(self, o: Self) -> f64 {
        self.x.mul_add(o.y, -(self.y * o.x))
    }

    /// `magnitude`: the C library's `hypot`.
    #[must_use]
    pub fn magnitude(self) -> f64 {
        self.x.hypot(self.y)
    }

    #[must_use]
    pub fn distance(self, o: Self) -> f64 {
        (self.x - o.x).hypot(self.y - o.y)
    }

    #[must_use]
    pub fn normalize(self, length: f64) -> Self {
        let f = length / self.x.hypot(self.y);
        Self::new(self.x * f, self.y * f)
    }

    #[must_use]
    pub fn lerp(self, o: Self, factor: f64) -> Self {
        Self { x: (o.x - self.x).mul_add(factor, self.x), y: (o.y - self.y).mul_add(factor, self.y) }
    }

    #[must_use]
    pub fn angle(self) -> f64 {
        self.y.atan2(self.x)
    }

    /// `orthogonal(ccw)`.
    #[must_use]
    pub fn orthogonal(self, ccw: bool) -> Self {
        if ccw { Self::new(-self.y, self.x) } else { Self::new(self.y, -self.x) }
    }

    /// `rotate(angle)`.
    #[must_use]
    pub fn rotate(self, angle: f64) -> Self {
        Self::from_angle(self.y.atan2(self.x) + angle, self.x.hypot(self.y))
    }

    #[must_use]
    pub fn isclose(self, o: Self, rel_tol: f64, abs_tol: f64) -> bool {
        isclose(self.x, o.x, rel_tol, abs_tol) && isclose(self.y, o.y, rel_tol, abs_tol)
    }

    /// `isclose` with the defaults of the extensions.
    #[must_use]
    pub fn near(self, o: Self) -> bool {
        self.isclose(o, REL_TOL, ABS_TOL)
    }

    #[must_use]
    pub fn is_null(self) -> bool {
        self.x.abs() <= ABS_TOL && self.y.abs() <= ABS_TOL
    }

    /// `Vec3(self)`.
    #[must_use]
    pub const fn vec3(self) -> Vec3 {
        Vec3 { x: self.x, y: self.y, z: 0.0 }
    }

    /// `project(other)`.
    #[must_use]
    pub fn project(self, o: Self) -> Self {
        let uv = self.normalize(1.0);
        uv * uv.dot(o)
    }
}

impl Add for Vec2 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        Self::new(self.x + o.x, self.y + o.y)
    }
}

impl Sub for Vec2 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y)
    }
}

impl Mul<f64> for Vec2 {
    type Output = Self;
    fn mul(self, f: f64) -> Self {
        Self::new(self.x * f, self.y * f)
    }
}

impl Neg for Vec2 {
    type Output = Self;
    fn neg(self) -> Self {
        Self::new(-self.x, -self.y)
    }
}

/// `RAD2DEG` of the extensions.
pub const RAD2DEG: f64 = 180.0 / PI;
/// `DEG2RAD` of the extensions.
pub const DEG2RAD: f64 = PI / 180.0;

/// `normalize_rad_angle` of the extensions: `a % math.tau`.
#[must_use]
pub fn normalize_rad_angle(a: f64) -> f64 {
    let r = a % TAU;
    if r < 0.0 { r + TAU } else { r }
}

/// `normalize_deg_angle` of the extensions: `a % 360`.
#[must_use]
pub fn normalize_deg_angle(a: f64) -> f64 {
    let r = a % 360.0;
    if r < 0.0 { r + 360.0 } else { r }
}

/// `arc_angle_span_deg(start, end)`.
#[must_use]
pub fn arc_angle_span_deg(start: f64, end: f64) -> f64 {
    const DEG_ABS_TOL: f64 = 1e-13;
    if isclose(start, end, REL_TOL, DEG_ABS_TOL) {
        return 0.0;
    }
    let start = modulo(start, 360.0);
    if isclose(start, modulo(end, 360.0), REL_TOL, DEG_ABS_TOL) {
        return 360.0;
    }
    let mut end = if isclose(end, 360.0, REL_TOL, DEG_ABS_TOL) { end } else { modulo(end, 360.0) };
    if end < start {
        end += 360.0;
    }
    end - start
}

/// `arc_angle_span_rad(start, end)`.
#[must_use]
pub fn arc_angle_span_rad(start: f64, end: f64) -> f64 {
    const RAD_ABS_TOL: f64 = 1e-15;
    if isclose(start, end, REL_TOL, RAD_ABS_TOL) {
        return 0.0;
    }
    let start = modulo(start, TAU);
    if isclose(start, modulo(end, TAU), REL_TOL, RAD_ABS_TOL) {
        return TAU;
    }
    let mut end = if isclose(end, TAU, REL_TOL, RAD_ABS_TOL) { end } else { modulo(end, TAU) };
    if end < start {
        end += TAU;
    }
    end - start
}

/// `Matrix44` of ezdxf: row vectors, the translation in the last row.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Matrix44 {
    pub m: [f64; 16],
}

impl Default for Matrix44 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Matrix44 {
    pub const IDENTITY: Self = Self { m: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0] };

    /// `Matrix44.scale(sx, sy, sz)`.
    #[must_use]
    pub fn scale(sx: f64, sy: f64, sz: f64) -> Self {
        let mut m = Self::IDENTITY;
        m.m[0] = sx;
        m.m[5] = sy;
        m.m[10] = sz;
        m
    }

    /// `Matrix44.translate(dx, dy, dz)`.
    #[must_use]
    pub fn translate(dx: f64, dy: f64, dz: f64) -> Self {
        let mut m = Self::IDENTITY;
        m.m[12] = dx;
        m.m[13] = dy;
        m.m[14] = dz;
        m
    }

    /// `Matrix44.z_rotate(angle)`.
    #[must_use]
    pub fn z_rotate(angle: f64) -> Self {
        let (c, s) = sincos(angle);
        let mut m = Self::IDENTITY;
        m.m[0] = c;
        m.m[1] = s;
        m.m[4] = -s;
        m.m[5] = c;
        m
    }

    /// `Matrix44.axis_rotate(axis, angle)`.
    #[must_use]
    pub fn axis_rotate(axis: Vec3, angle: f64) -> Self {
        let (c, s) = sincos(angle);
        let one_m_cos = 1.0 - c;
        let a = axis.normalize(1.0);
        let (x, y, z) = (a.x, a.y, a.z);
        let mut m = Self::IDENTITY;
        m.m[0] = (x * x).mul_add(one_m_cos, c);
        m.m[1] = (y * x).mul_add(one_m_cos, z * s);
        m.m[2] = (x * z).mul_add(one_m_cos, -(y * s));
        m.m[4] = (x * y).mul_add(one_m_cos, -(z * s));
        m.m[5] = (y * y).mul_add(one_m_cos, c);
        m.m[6] = (y * z).mul_add(one_m_cos, x * s);
        m.m[8] = (x * z).mul_add(one_m_cos, y * s);
        m.m[9] = (y * z).mul_add(one_m_cos, -(x * s));
        m.m[10] = (z * z).mul_add(one_m_cos, c);
        m
    }

    /// `Matrix44.ucs(ux, uy, uz, origin)`.
    #[must_use]
    pub fn ucs(ux: Vec3, uy: Vec3, uz: Vec3, origin: Vec3) -> Self {
        Self { m: [ux.x, ux.y, ux.z, 0.0, uy.x, uy.y, uy.z, 0.0, uz.x, uz.y, uz.z, 0.0, origin.x, origin.y, origin.z, 1.0] }
    }

    /// `self @ other`: first `self`, then `other`.
    #[must_use]
    pub fn then(&self, other: &Self) -> Self {
        let (a, b) = (&self.m, &other.m);
        let mut r = [0.0; 16];
        for i in 0..4 {
            for j in 0..4 {
                let row = i * 4;
                r[row + j] =
                    a[row + 3].mul_add(b[12 + j], a[row + 2].mul_add(b[8 + j], a[row].mul_add(b[j], a[row + 1] * b[4 + j])));
            }
        }
        Self { m: r }
    }

    /// `Matrix44.chain(*matrices)`.
    #[must_use]
    pub fn chain(matrices: &[Self]) -> Self {
        matrices.iter().fold(Self::IDENTITY, |acc, m| acc.then(m))
    }

    /// `transform(vector)`.
    #[must_use]
    pub fn transform(&self, v: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3 {
            x: v.z.mul_add(m[8], v.x.mul_add(m[0], v.y * m[4])) + m[12],
            y: v.z.mul_add(m[9], v.x.mul_add(m[1], v.y * m[5])) + m[13],
            z: v.z.mul_add(m[10], v.x.mul_add(m[2], v.y * m[6])) + m[14],
        }
    }

    /// `transform_direction(vector)`.
    #[must_use]
    pub fn transform_direction(&self, v: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3 {
            x: v.z.mul_add(m[8], v.x.mul_add(m[0], v.y * m[4])),
            y: v.z.mul_add(m[9], v.x.mul_add(m[1], v.y * m[5])),
            z: v.z.mul_add(m[10], v.x.mul_add(m[2], v.y * m[6])),
        }
    }

    /// `ucs_direction_from_wcs(vector)`, also `ocs_from_wcs`.
    #[must_use]
    pub fn ucs_direction_from_wcs(&self, v: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3 {
            x: v.z.mul_add(m[2], v.x.mul_add(m[0], v.y * m[1])),
            y: v.z.mul_add(m[6], v.x.mul_add(m[4], v.y * m[5])),
            z: v.z.mul_add(m[10], v.x.mul_add(m[8], v.y * m[9])),
        }
    }

    /// `fast_2d_transform` of one point.
    #[must_use]
    pub fn transform_2d(&self, p: Vec2) -> Vec2 {
        let m = &self.m;
        Vec2 { x: p.x.mul_add(m[0], p.y * m[4]) + m[12], y: p.x.mul_add(m[1], p.y * m[5]) + m[13] }
    }

    /// `ux`.
    #[must_use]
    pub const fn ux(&self) -> Vec3 {
        Vec3::new(self.m[0], self.m[1], self.m[2])
    }

    /// `uy`.
    #[must_use]
    pub const fn uy(&self) -> Vec3 {
        Vec3::new(self.m[4], self.m[5], self.m[6])
    }

    /// `uz`.
    #[must_use]
    pub const fn uz(&self) -> Vec3 {
        Vec3::new(self.m[8], self.m[9], self.m[10])
    }

    /// `origin`.
    #[must_use]
    pub const fn origin(&self) -> Vec3 {
        Vec3::new(self.m[12], self.m[13], self.m[14])
    }

    /// `is_cartesian`.
    #[must_use]
    pub fn is_cartesian(&self) -> bool {
        self.uy().cross(self.uz()).near(self.ux())
    }
}

/// The four control points of a cubic Bézier curve, `Bezier4P`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bezier4P {
    pub points: [Vec3; 4],
}

impl Bezier4P {
    /// `point(t)` of the extension's `FastCubicCurve`.
    #[must_use]
    pub fn point(&self, t: f64) -> Vec3 {
        let [p0, p1, p2, p3] = self.points;
        let (d1, d2, d3) = (p1 - p0, p2 - p0, p3 - p0);
        let t2 = t * t;
        let one_minus_t = 1.0 - t;
        let b = 3.0 * one_minus_t * one_minus_t * t;
        let c = 3.0 * one_minus_t * t2;
        let d = t2 * t;
        let along = |a: f64, b1: f64, c1: f64| -> f64 {
            let r = a.mul_add(b, 0.0);
            let r = b1.mul_add(c, r);
            c1.mul_add(d, r)
        };
        Vec3 { x: along(d1.x, d2.x, d3.x) + p0.x, y: along(d1.y, d2.y, d3.y) + p0.y, z: along(d1.z, d2.z, d3.z) + p0.z }
    }

    /// `flattening(distance, segments)`: the start point too.
    ///
    /// # Errors
    /// A curve ezdxf cannot flatten: deeper than 1000 halvings, or more points than memory holds.
    pub fn flattening(&self, distance: f64, segments: u32) -> Result<Vec<Vec3>, FlatteningError> {
        let dt = 1.0 / f64::from(segments);
        let mut t0 = 0.0;
        let mut start = self.points[0];
        let mut points = vec![start];
        while t0 < 1.0 {
            let mut t1 = t0 + dt;
            let end = if isclose(t1, 1.0, REL_TOL, ABS_TOL) {
                t1 = 1.0;
                self.points[3]
            } else {
                self.point(t1)
            };
            self.flatten(&mut points, start, end, t0, t1, distance, 0)?;
            t0 = t1;
            start = end;
        }
        Ok(points)
    }

    /// `_Flattening.flatten`. ezdxf goes on halving the other parts after one went too deep and raises its
    /// `RecursionError` at the end; for a curve as large as that the rest would take for ever, so it is raised at once.
    #[allow(clippy::too_many_arguments)]
    fn flatten(
        &self,
        out: &mut Vec<Vec3>,
        start: Vec3,
        end: Vec3,
        t0: f64,
        t1: f64,
        distance: f64,
        depth: u32,
    ) -> Result<(), FlatteningError> {
        if depth > 1000 {
            return Err(FlatteningError::Recursion);
        }
        let mid_t = (t0 + t1) * 0.5;
        let mid = self.point(mid_t);
        let d = mid.distance(start.lerp(end, 0.5));
        if d < distance {
            if out.len() >= MAX_FLAT_POINTS {
                return Err(FlatteningError::Memory);
            }
            out.push(end);
            Ok(())
        } else {
            self.flatten(out, start, mid, t0, mid_t, distance, depth + 1)?;
            self.flatten(out, mid, end, mid_t, t1, distance, depth + 1)
        }
    }

    /// `reverse()`.
    #[must_use]
    pub fn reverse(&self) -> Self {
        let [a, b, c, d] = self.points;
        Self { points: [d, c, b, a] }
    }
}

/// Why a curve was not flattened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlatteningError {
    /// `RecursionError`: a part halved more than 1000 times, as for very large or endless coordinates.
    Recursion,
    /// More points than [`MAX_FLAT_POINTS`]: ezdxf would go on for hours until its memory ran out.
    Memory,
}

impl FlatteningError {
    /// The name of the exception and its message, as ezdxf gives them.
    #[must_use]
    pub fn raised(self) -> (String, String) {
        match self {
            Self::Recursion => {
                ("RecursionError".to_owned(), "Bezier4P flattening error, check for very large coordinates".to_owned())
            }
            Self::Memory => ("MemoryError".to_owned(), String::new()),
        }
    }
}

/// The most points one curve is flattened to; no drawing comes near it.
pub const MAX_FLAT_POINTS: usize = 1 << 22;

/// `cubic_bezier_arc_parameters(start, end, segments)`: control points of a unit arc, angles in radians.
///
/// # Errors
/// The `ValueError` of ezdxf for an arc that does not turn forward, or turns by NaN.
pub fn cubic_bezier_arc_parameters(start: f64, end: f64, segments: u32) -> Result<Vec<[Vec3; 4]>, (String, String)> {
    let delta = end - start;
    if delta.is_nan() || delta <= 0.0 {
        return Err(("ValueError".to_owned(), "Delta angle from start- to end angle has to be > 0.".to_owned()));
    }
    let mut count = (delta / PI * 2.0).ceil() as i32;
    let segments = i32::try_from(segments).unwrap_or(i32::MAX);
    if segments > count {
        count = segments;
    }
    let segment_angle = delta / f64::from(count);
    let tangent_length = (4.0 / 3.0) * (segment_angle / 4.0).tan();
    let mut angle = start;
    let mut end_point = Vec3::from_angle(angle, 1.0);
    let mut out = Vec::with_capacity(count.max(0) as usize);
    for _ in 0..count {
        let s = end_point;
        angle += segment_angle;
        end_point = Vec3::from_angle(angle, 1.0);
        let e = end_point;
        let cp1 = Vec3::xy((-s.y).mul_add(tangent_length, s.x), s.x.mul_add(tangent_length, s.y));
        let cp2 = Vec3::xy(e.y.mul_add(tangent_length, e.x), (-e.x).mul_add(tangent_length, e.y));
        out.push([s, cp1, cp2, e]);
    }
    Ok(out)
}

/// The parts of an ellipse `cubic_bezier_from_ellipse` needs.
#[derive(Debug, Clone, Copy)]
pub struct EllipseParts {
    pub center: Vec3,
    pub major_axis: Vec3,
    pub minor_axis: Vec3,
    pub start_param: f64,
    pub param_span: f64,
}

/// `cubic_bezier_from_ellipse(ellipse, segments)`.
///
/// # Errors
/// That of `cubic_bezier_arc_parameters`, for a span of NaN.
pub fn cubic_bezier_from_ellipse(e: &EllipseParts, segments: u32) -> Result<Vec<Bezier4P>, (String, String)> {
    if e.param_span.abs() < 1e-9 {
        return Ok(Vec::new());
    }
    let start = normalize_rad_angle(e.start_param);
    let mut end = start + e.param_span;
    while start > end {
        end += TAU;
    }
    Ok(cubic_bezier_arc_parameters(start, end, segments)?
        .into_iter()
        .map(|cps| Bezier4P {
            points: cps.map(|cp| {
                let (b, c) = (e.major_axis * cp.x, e.minor_axis * cp.y);
                Vec3::new(e.center.x + b.x + c.x, e.center.y + b.y + c.y, e.center.z + b.z + c.z)
            }),
        })
        .collect())
}
