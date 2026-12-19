//! SPLINE: the `BSpline` of ezdxf with the `Basis` and `Evaluator` of its C extension, the Bézier curves `add_spline`
//! makes of it, and the interpolation through fit points of `fit_points_to_cad_cv`.

use crate::doc::Spline;
use crate::math::{ABS_TOL, Bezier4P, NULLVEC, REL_TOL, Vec3, isclose};
use crate::path::{Path, add_bezier4p};
use vecscribe_geometry::python;

/// `MAX_SPLINE_ORDER` of the extension: AutoCAD keeps the degree at 11 or below.
const MAX_SPLINE_ORDER: i64 = 12;
/// `DBL_MIN`, below which LAPACK divides by a pivot rather than multiplying by its reciprocal.
const SFMIN: f64 = f64::MIN_POSITIVE;

/// A Python exception: its type and message.
pub type Fail = (String, String);

fn fail(kind: &str, message: impl Into<String>) -> Fail {
    (kind.to_owned(), message.into())
}

/// What C raises for a division by nought where Cython checks it.
fn float_division() -> Fail {
    fail("ZeroDivisionError", "float division")
}

/// `BSpline`: control points, order, knots and weights, checked as `Basis` checks them.
#[derive(Debug, Clone)]
pub struct BSpline {
    points: Vec<Vec3>,
    order: usize,
    knots: Vec<f64>,
    weights: Vec<f64>,
    clamped: bool,
}

/// `open_uniform_knot_vector(count, order, normalize=True)`.
fn open_uniform_knot_vector(count: i64, order: i64) -> Vec<f64> {
    let k = count - order;
    let max_value = (count - order + 1) as f64;
    let mut knots = vec![0.0; order.max(0) as usize];
    knots.extend((0..k.max(0)).map(|v| (1.0 + v as f64) / max_value));
    knots.extend(std::iter::repeat_n(1.0, order.max(0) as usize));
    knots
}

impl BSpline {
    /// The control points.
    #[must_use]
    pub fn control_points(&self) -> &[Vec3] {
        &self.points
    }

    /// `knots()`.
    #[must_use]
    pub fn knots(&self) -> &[f64] {
        &self.knots
    }

    /// `weights()`: none for a spline that is not rational.
    #[must_use]
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    /// `degree`.
    #[must_use]
    pub fn degree_of(&self) -> usize {
        self.degree()
    }

    /// `BSpline(control_points, order, knots, weights)`.
    ///
    /// # Errors
    /// The exceptions of ezdxf for a spline it cannot make.
    pub fn new(points: Vec<Vec3>, order: i64, knots: Option<Vec<f64>>, weights: Option<Vec<f64>>) -> Result<Self, Fail> {
        let count = points.len() as i64;
        if order > count {
            return Err(fail("DXFValueError", format!("got {count} control points, need {order} or more for order of {order}")));
        }
        let knots = match knots {
            None => open_uniform_knot_vector(count, order),
            Some(knots) => {
                let required = count + order;
                if knots.len() as i64 != required {
                    return Err(fail("ValueError", format!("{required} knot values required, got {}.", knots.len())));
                }
                let Some(&first) = knots.first() else { return Err(fail("IndexError", "tuple index out of range")) };
                if first == 0.0 {
                    knots
                } else {
                    // `normalize_knots`
                    let max_value = knots[knots.len() - 1] - first;
                    if max_value == 0.0 {
                        return Err(fail("ZeroDivisionError", "float division by zero"));
                    }
                    knots.iter().map(|v| (v - first) / max_value).collect()
                }
            }
        };
        if !(2..MAX_SPLINE_ORDER).contains(&order) {
            return Err(fail("ValueError", "invalid order"));
        }
        if count < 2 {
            return Err(fail("ValueError", "invalid count"));
        }
        let weights = weights.unwrap_or_default();
        if !weights.is_empty() && weights.len() as i64 != count {
            return Err(fail("ValueError", "invalid weight count"));
        }
        if knots.len() as i64 != count + order {
            return Err(fail("ValueError", "invalid knot count"));
        }
        let order = order as usize;
        let all_same = |ks: &[f64]| ks.iter().all(|k| *k == ks[0]);
        let clamped = all_same(&knots[..order]) && all_same(&knots[knots.len() - order..]);
        Ok(Self { points, order, knots, weights, clamped })
    }

    fn count(&self) -> usize {
        self.points.len()
    }

    fn degree(&self) -> usize {
        self.order - 1
    }

    fn max_t(&self) -> f64 {
        self.knots[self.knots.len() - 1]
    }

    fn is_rational(&self) -> bool {
        !self.weights.is_empty()
    }

    /// `Basis.find_span`.
    fn find_span(&self, u: f64) -> i64 {
        let knots = &self.knots;
        let count = self.count();
        let p = self.degree();
        if u >= knots[count] {
            return count as i64 - 1;
        }
        if knots[p] == 0.0 {
            // bisect_right
            let (mut lo, mut hi) = (p, count);
            while lo < hi {
                let mid = (lo + hi) / 2;
                if u < knots[mid] {
                    hi = mid;
                } else {
                    lo = mid + 1;
                }
            }
            lo as i64 - 1
        } else {
            let mut span = 0;
            while knots[span] <= u && span < count {
                span += 1;
            }
            span as i64 - 1
        }
    }

    /// `Basis.basis_funcs`, weighted for a rational spline.
    fn basis_funcs(&self, span: i64, u: f64) -> Result<Vec<f64>, Fail> {
        let order = self.order;
        let knots = &self.knots;
        let mut n = vec![0.0; order];
        let mut left = vec![0.0; order];
        let mut right = vec![0.0; order];
        n[0] = 1.0;
        for j in 1..order {
            let i1 = (span + 1 - j as i64).max(0) as usize;
            left[j] = u - knots[i1];
            right[j] = knots[(span + j as i64) as usize] - u;
            let mut saved = 0.0;
            for r in 0..j {
                let temp_r = right[r + 1];
                let temp_l = left[j - r];
                let divisor = temp_r + temp_l;
                if divisor == 0.0 {
                    return Err(float_division());
                }
                let temp = n[r] / divisor;
                n[r] = temp_r.mul_add(temp, saved);
                saved = temp_l * temp;
            }
            n[j] = saved;
        }
        if self.is_rational() { Ok(self.span_weighting(n, span)) } else { Ok(n) }
    }

    /// `Basis.span_weighting`: Python slicing of the weights, and Python's `sum`.
    fn span_weighting(&self, nbasis: Vec<f64>, span: i64) -> Vec<f64> {
        let len = self.weights.len() as i64;
        let slice = |i: i64| if i < 0 { (i + len).max(0) } else { i.min(len) };
        let (a, b) = (slice(span - self.order as i64 + 1), slice(span + 1));
        let weights = if a < b { &self.weights[a as usize..b as usize] } else { &[][..] };
        let products: Vec<f64> = nbasis.iter().zip(weights).map(|(nb, w)| nb * w).collect();
        if products.len() != nbasis.len() {
            return nbasis;
        }
        let s = python::sum(products.iter().copied());
        if s == 0.0 { nbasis } else { products.iter().map(|p| p / s).collect() }
    }

    /// `Basis.basis_vector`.
    fn basis_vector(&self, t: f64) -> Result<Vec<f64>, Fail> {
        let span = self.find_span(t);
        let p = self.degree() as i64;
        let front = span - p;
        let back = self.count() as i64 - span - 1;
        let mut result = vec![0.0; front.max(0) as usize];
        result.extend(self.basis_funcs(span, t)?);
        result.extend(std::iter::repeat_n(0.0, back.max(0) as usize));
        Ok(result)
    }

    /// `Evaluator.point`.
    ///
    /// # Errors
    /// What the C extension raises for a spline it cannot evaluate there.
    pub fn point(&self, u: f64) -> Result<Vec3, Fail> {
        let u = if isclose(u, self.max_t(), REL_TOL, ABS_TOL) { self.max_t() } else { u };
        let p = self.degree() as i64;
        let span = self.find_span(u);
        let n = self.basis_funcs(span, u)?;
        let count = self.count() as i64;
        let mut sum = NULLVEC;
        for (i, factor) in n.iter().enumerate().take(self.order) {
            // tuple indexing in Cython: a negative index counts from the end
            let mut index = span - p + i as i64;
            if index < 0 {
                index += count;
            }
            let Some(cpoint) = self.points.get(index as usize) else {
                return Err(fail("IndexError", "tuple index out of range"));
            };
            sum = Vec3::new(cpoint.x.mul_add(*factor, sum.x), cpoint.y.mul_add(*factor, sum.y), cpoint.z.mul_add(*factor, sum.z));
        }
        Ok(sum)
    }

    /// `bezier_decomposition` of a clamped spline of degree 3 without weights.
    fn bezier_decomposition(&self) -> Result<Vec<Bezier4P>, Fail> {
        let n = self.count() - 1;
        let p = self.degree();
        let knots = &self.knots;
        let control_points = &self.points;
        let mut alphas = vec![0.0; knots.len()];
        let m = n + p + 1;
        let mut a = p;
        let mut b = p + 1;
        let mut bezier_points: Vec<Vec3> = control_points[..=p].to_vec();
        let mut curves = Vec::new();
        while b < m {
            let mut next_bezier_points = vec![NULLVEC; p + 1];
            let i = b;
            while b < m && crate::math::close(knots[b + 1], knots[b]) {
                b += 1;
            }
            let mult = b - i + 1;
            if mult < p {
                let numer = knots[b] - knots[a];
                for j in (mult + 1..=p).rev() {
                    let divisor = knots[a + j] - knots[a];
                    if divisor == 0.0 {
                        return Err(fail("ZeroDivisionError", "float division by zero"));
                    }
                    alphas[j - mult - 1] = numer / divisor;
                }
                let r = p - mult;
                for j in 1..=r {
                    let save = r - j;
                    let s = mult + j;
                    for k in (s..=p).rev() {
                        let alpha = alphas[k - s];
                        bezier_points[k] = bezier_points[k] * alpha + bezier_points[k - 1] * (1.0 - alpha);
                    }
                    if b < m {
                        next_bezier_points[save] = bezier_points[p];
                    }
                }
            }
            curves.push(Bezier4P { points: [bezier_points[0], bezier_points[1], bezier_points[2], bezier_points[3]] });
            if b < m {
                // Python indexing: a knot repeated more often than the degree makes negative indices
                let wrap = |i: i64, len: usize| if i < 0 { (i + len as i64) as usize } else { i as usize };
                for i in p as i64 - mult as i64..=p as i64 {
                    let source = wrap(b as i64 - p as i64 + i, control_points.len());
                    next_bezier_points[wrap(i, p + 1)] = control_points[source];
                }
                a = b;
                b += 1;
                bezier_points = next_bezier_points;
            }
        }
        Ok(curves)
    }

    /// `approximation_params(level)`.
    fn approximation_params(&self, level: usize) -> Vec<f64> {
        let mut params = chord_t_vector(&self.points);
        if params.is_empty() {
            return params;
        }
        let max_t = self.max_t();
        if max_t != 1.0 {
            params = params.iter().map(|p| p * max_t).collect();
        }
        for _ in 1..level {
            // `subdivide_params`
            let mut finer = Vec::with_capacity(params.len() * 2);
            for pair in params.windows(2) {
                finer.push(pair[0]);
                finer.push((pair[0] + pair[1]) / 2.0);
            }
            finer.push(params[params.len() - 1]);
            params = finer;
        }
        params
    }

    /// `cubic_bezier_approximation(level)`.
    fn cubic_bezier_approximation(&self, level: usize) -> Result<Vec<Bezier4P>, Fail> {
        let points = self.approximation_params(level).into_iter().map(|t| self.point(t)).collect::<Result<Vec<_>, _>>()?;
        Ok(cubic_bezier_interpolation(&points))
    }
}

/// `create_t_vector(points, "chord")`: the distances along the points, from 0 to 1; nothing if they all coincide.
fn chord_t_vector(points: &[Vec3]) -> Vec<f64> {
    let distances: Vec<f64> = points.windows(2).map(|w| w[0].distance(w[1])).collect();
    let total_length = python::sum(distances.iter().copied());
    if total_length.abs() <= 1e-12 {
        return Vec::new();
    }
    let mut params = vec![0.0];
    let mut s = 0.0;
    for d in &distances[..distances.len().saturating_sub(1)] {
        s += d;
        params.push(s / total_length);
    }
    params.push(1.0);
    params
}

/// `_solve_tridiagonal_matrix`, in Python.
fn solve_tridiagonal(a: &[f64], b: &[f64], c: &[f64], r: &[f64]) -> Vec<f64> {
    let n = a.len();
    let mut u = vec![0.0; n];
    let mut gam = vec![0.0; n];
    let mut bet = b[0];
    u[0] = r[0] / bet;
    for j in 1..n {
        gam[j] = c[j - 1] / bet;
        bet = b[j] - a[j] * gam[j];
        u[j] = (r[j] - a[j] * u[j - 1]) / bet;
    }
    for j in (0..n.saturating_sub(1)).rev() {
        u[j] -= gam[j + 1] * u[j + 1];
    }
    u
}

/// `cubic_bezier_interpolation(points)`: cubic Bézier curves through the points, nothing for fewer than 3.
fn cubic_bezier_interpolation(pnts: &[Vec3]) -> Vec<Bezier4P> {
    if pnts.len() < 3 {
        return Vec::new();
    }
    let num = pnts.len() - 1;
    let mut b = vec![4.0; num];
    let mut a = vec![1.0; num];
    let c = vec![1.0; num];
    b[0] = 2.0;
    b[num - 1] = 7.0;
    a[num - 1] = 2.0;
    let mut points_vector = vec![pnts[0] + pnts[1] * 2.0];
    points_vector.extend((1..num - 1).map(|i| (pnts[i] * 2.0 + pnts[i + 1]) * 2.0));
    points_vector.push(pnts[num - 1] * 8.0 + pnts[num]);
    let column = |f: fn(&Vec3) -> f64| solve_tridiagonal(&a, &b, &c, &points_vector.iter().map(f).collect::<Vec<_>>());
    let (xs, ys, zs) = (column(|v| v.x), column(|v| v.y), column(|v| v.z));
    let control_points_1: Vec<Vec3> = (0..num).map(|i| Vec3::new(xs[i], ys[i], zs[i])).collect();
    let mut control_points_2: Vec<Vec3> = (1..num).map(|i| pnts[i] * 2.0 - control_points_1[i]).collect();
    control_points_2.push((control_points_1[num - 1] + pnts[num]) * 0.5);
    (0..num).map(|i| Bezier4P { points: [pnts[i], control_points_1[i], control_points_2[i], pnts[i + 1]] }).collect()
}

/// `numpy.linalg.solve(a, b)` of the small systems here, as Accelerate's `dgesv` of macOS solves them: recursive LU
/// with partial pivoting, then substitution in blocks of four rows.
fn solve_dense(mut a: Vec<Vec<f64>>, b: &[Vec3]) -> Result<Vec<Vec3>, Fail> {
    let n = a.len();
    let mut pivots = Vec::with_capacity(n);
    if !factor(&mut a, 0, n, n, &mut pivots) {
        return Err(fail("LinAlgError", "Singular matrix"));
    }
    let mut rows: Vec<Vec3> = b.to_vec();
    for (j, p) in pivots.iter().enumerate() {
        rows.swap(j, *p);
    }
    let column = |f: fn(&Vec3) -> f64| upper_solve(&a, &lower_solve(&a, &rows.iter().map(f).collect::<Vec<_>>()));
    let (xs, ys, zs) = (column(|v| v.x), column(|v| v.y), column(|v| v.z));
    Ok((0..n).map(|i| Vec3::new(xs[i], ys[i], zs[i])).collect())
}

/// `dgetrf2`: the LU of the `rows` rows and `columns` columns from the diagonal element `at`: of the left half, then
/// of what the product of it leaves of the right one. Whether no pivot is nought.
fn factor(a: &mut [Vec<f64>], at: usize, rows: usize, columns: usize, pivots: &mut Vec<usize>) -> bool {
    if columns == 1 {
        let mut p = at;
        for i in at + 1..at + rows {
            if a[i][at].abs() > a[p][at].abs() {
                p = i;
            }
        }
        pivots.push(p);
        let pivot = a[p][at];
        if pivot == 0.0 {
            return false;
        }
        let (x, y) = (a[at][at], a[p][at]);
        (a[at][at], a[p][at]) = (y, x);
        let scale = (pivot.abs() >= SFMIN).then(|| 1.0 / pivot);
        for row in &mut a[at + 1..at + rows] {
            row[at] = scale.map_or(row[at] / pivot, |r| row[at] * r);
        }
        return true;
    }
    let left = rows.min(columns) / 2;
    let swap = |a: &mut [Vec<f64>], pivots: &[usize], from: usize, span: std::ops::Range<usize>| {
        for (k, &p) in pivots[from..].iter().enumerate() {
            for j in span.clone() {
                let (x, y) = (a[from + k][j], a[p][j]);
                (a[from + k][j], a[p][j]) = (y, x);
            }
        }
    };
    let mut whole = factor(a, at, rows, left, pivots);
    swap(a, pivots, at, at + left..at + columns);
    for j in at + left..at + columns {
        for i in at + 1..at + left {
            for k in at..i {
                a[i][j] = (-a[i][k]).mul_add(a[k][j], a[i][j]);
            }
        }
    }
    // `dgemm`: blocks of four rows and two columns sum the even and the odd products apart, the rest of the rows
    // and columns one after another
    let (below, right) = (rows - left, columns - left);
    for i in 0..below {
        for j in 0..right {
            let (row, column) = (at + left + i, at + left + j);
            let products = (at..at + left).map(|k| (a[row][k], a[k][column]));
            let block = j < right - right % 2 && (i < below - below % 4 || below == 1);
            let products: Vec<(f64, f64)> = products.collect();
            a[row][column] = minus_products(a[row][column], &products, block);
        }
    }
    whole &= factor(a, at + left, below, right, pivots);
    swap(a, pivots, at + left, at..at + left);
    whole
}

/// `c` without the sum of the products, summed as in a block of the kernel or as in the rest.
fn minus_products(c: f64, products: &[(f64, f64)], block: bool) -> f64 {
    let sum = |from: usize, step: usize, to: usize| {
        let (x, y) = products[from];
        products[..to].iter().skip(from + step).step_by(step).fold(x * y, |s, (x, y)| x.mul_add(*y, s))
    };
    let n = products.len();
    match (n, block) {
        (0, _) => c,
        (1, _) => (-products[0].0).mul_add(products[0].1, c),
        (_, false) => c - sum(0, 1, n),
        (_, true) => {
            let even = n - n % 2;
            let both = sum(0, 2, even) + sum(1, 2, even);
            c - products[even..].iter().fold(both, |s, (x, y)| x.mul_add(*y, s))
        }
    }
}

/// A dot product as the kernels of Accelerate sum it: the first product, then fused multiply-adds.
fn kernel_dot(row: &[f64], x: &[f64], ks: impl Iterator<Item = usize>) -> f64 {
    let mut sum: Option<f64> = None;
    for k in ks {
        sum = Some(match sum {
            None => row[k] * x[k],
            Some(s) => row[k].mul_add(x[k], s),
        });
    }
    sum.unwrap_or(0.0)
}

/// `dtrsm` of Accelerate with the unit lower triangle: the first `n mod 4` rows, then blocks of four, each after
/// one dot product of all the rows before it.
fn lower_solve(lu: &[Vec<f64>], b: &[f64]) -> Vec<f64> {
    let n = b.len();
    let mut x = b.to_vec();
    let r = n % 4;
    for i in 1..r {
        x[i] = b[i] - kernel_dot(&lu[i], &x, (0..i).rev());
    }
    for s in (r..n).step_by(4) {
        for i in s..(s + 4).min(n) {
            let mut acc = b[i];
            if s > 0 {
                acc -= kernel_dot(&lu[i], &x, 0..s);
            }
            for k in s..i {
                acc = (-lu[i][k]).mul_add(x[k], acc);
            }
            x[i] = acc;
        }
    }
    x
}

/// `dtrsm` of Accelerate with the upper triangle: the last `n mod 4` rows, then blocks of four upwards; each row
/// multiplied by the reciprocal of its pivot.
fn upper_solve(lu: &[Vec<f64>], b: &[f64]) -> Vec<f64> {
    let n = b.len();
    let mut x = b.to_vec();
    let r = n % 4;
    for i in (n - r..n).rev() {
        let mut acc = b[i];
        if i + 1 < n {
            acc -= kernel_dot(&lu[i], &x, i + 1..n);
        }
        x[i] = acc * (1.0 / lu[i][i]);
    }
    let mut e = n - r;
    while e > 0 {
        for i in (e - 4..e).rev() {
            let mut acc = b[i];
            if e < n {
                acc -= kernel_dot(&lu[i], &x, e..n);
            }
            for k in (i + 1..e).rev() {
                acc = (-lu[i][k]).mul_add(x[k], acc);
            }
            x[i] = acc * (1.0 / lu[i][i]);
        }
        e -= 4;
    }
    x
}

/// `BandedMatrixLU(...).solve_matrix(b)` of the C extension, for the systems of 20 rows and more.
fn solve_banded(a: &[Vec<f64>], b: &[Vec3]) -> Result<Vec<Vec3>, Fail> {
    let n = a.len();
    // `detect_banded_matrix(check_all=False)`
    let band = |below: bool| {
        let mut m = 0;
        for d in 1..n {
            let any = (0..n - d).any(|i| if below { a[i + d][i] != 0.0 } else { a[i][i + d] != 0.0 });
            if !any {
                break;
            }
            m = d;
        }
        m
    };
    let (m1, m2) = (band(true), band(false));
    let mm = m1 + m2 + 1;
    // `compact_banded_matrix`
    let mut upper: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            (0..mm)
                .map(|c| {
                    let j = i as i64 + c as i64 - m1 as i64;
                    if (0..n as i64).contains(&j) { a[i][j as usize] } else { 0.0 }
                })
                .collect()
        })
        .collect();
    let mut lower = vec![vec![0.0; m1]; n];
    let mut index = vec![0usize; n];
    // `_lu_decompose_cext`
    let mut l = m1;
    for (i, row) in upper.iter_mut().enumerate().take(m1) {
        for j in m1 - i..mm {
            row[j - l] = row[j];
        }
        l -= 1;
        row[mm - l - 1..].fill(0.0);
    }
    l = m1;
    for k in 0..n {
        let mut dum = upper[k][0];
        let mut i = k;
        if l < n {
            l += 1;
        }
        for (j, row) in upper.iter().enumerate().take(l).skip(k + 1) {
            if row[0].abs() > dum.abs() {
                dum = row[0];
                i = j;
            }
        }
        index[k] = i;
        upper.swap(k, i);
        for i in k + 1..l {
            if upper[k][0] == 0.0 {
                return Err(float_division());
            }
            let dum = upper[i][0] / upper[k][0];
            lower[k][i - k - 1] = dum;
            for j in 1..mm {
                upper[i][j - 1] = (-dum).mul_add(upper[k][j], upper[i][j]);
            }
            upper[i][mm - 1] = 0.0;
        }
    }
    // `_solve_vector_banded_matrix_cext` for each column
    let solve = |mut x: Vec<f64>| -> Result<Vec<f64>, Fail> {
        let mut l = m1;
        for k in 0..n {
            x.swap(k, index[k]);
            if l < n {
                l += 1;
            }
            for j in k + 1..l {
                x[j] = (-lower[k][j - k - 1]).mul_add(x[k], x[j]);
            }
        }
        l = 1;
        for i in (0..n).rev() {
            let mut dum = x[i];
            for k in 1..l {
                dum = (-upper[i][k]).mul_add(x[k + i], dum);
            }
            if upper[i][0] == 0.0 {
                return Err(float_division());
            }
            x[i] = dum / upper[i][0];
            if l < mm {
                l += 1;
            }
        }
        Ok(x)
    };
    let xs = solve(b.iter().map(|v| v.x).collect())?;
    let ys = solve(b.iter().map(|v| v.y).collect())?;
    let zs = solve(b.iter().map(|v| v.z).collect())?;
    Ok((0..n).map(|i| Vec3::new(xs[i], ys[i], zs[i])).collect())
}

/// `cad_fit_point_interpolation`: the cubic spline through the points with no curvature at its ends, as AutoCAD and
/// BricsCAD make it.
fn cad_fit_point_interpolation(fit_points: &[Vec3]) -> Result<BSpline, Fail> {
    let n = fit_points.len() - 1;
    let p = 3;
    let (knots, mut rows) = constrained_rows(fit_points)?;
    let div = |a: f64, b: f64| if b == 0.0 { Err(fail("ZeroDivisionError", "float division by zero")) } else { Ok(a / b) };
    let (up1, up2) = (knots[p + 1], knots[p + 2]);
    let f = div(6.0, up1)?;
    let mut first = vec![div(f, up1)?, div(-f * (up1 + up2), up1 * up2)?, div(f, up2)?];
    first.extend(vec![0.0; n]);
    let m = knots.len() - 1;
    let (ump1, ump2) = (knots[m - p - 1], knots[m - p - 2]);
    let f = div(6.0, 1.0 - ump1)?;
    let mut last = vec![0.0; n];
    last.extend([div(f, 1.0 - ump2)?, div(div(-f * (2.0 - ump1 - ump2), 1.0 - ump1)?, 1.0 - ump2)?, div(f, 1.0 - ump1)?]);
    rows.insert(1, first);
    let at = rows.len() - 1;
    rows.insert(at, last);
    let mut points = fit_points.to_vec();
    points.insert(1, NULLVEC);
    let at = points.len() - 1;
    points.insert(at, NULLVEC);
    solve_spline(rows, &points, knots)
}

/// The knots of `knots_from_parametrization(n + 2, 3, chord t vector, "natural", constrained=True)` for the fit
/// points, and the rows of the basis at the parameters of the points, before the two rows of the constraints.
fn constrained_rows(fit_points: &[Vec3]) -> Result<(Vec<f64>, Vec<Vec<f64>>), Fail> {
    let t_vector = chord_t_vector(fit_points);
    let n = fit_points.len() - 1;
    if t_vector.is_empty() {
        return Err(fail("IndexError", "list index out of range"));
    }
    let mut knots = vec![0.0; 4];
    knots.extend_from_slice(&t_vector[1..n]);
    knots.extend([1.0; 4]);
    let basis = BSpline::new(vec![NULLVEC; n + 3], 4, Some(knots.clone()), None)?;
    let rows = t_vector.iter().map(|u| basis.basis_vector(*u)).collect::<Result<Vec<_>, _>>()?;
    Ok((knots, rows))
}

/// `_get_best_solver(rows, 3).solve_matrix(points)`, a cubic B-spline of the solution.
fn solve_spline(rows: Vec<Vec<f64>>, points: &[Vec3], knots: Vec<f64>) -> Result<BSpline, Fail> {
    let control_points = if rows.len() < 20 { solve_dense(rows, points)? } else { solve_banded(&rows, points)? };
    BSpline::new(control_points, 4, Some(knots), None)
}

/// `global_bspline_interpolation(points, degree=3, tangents=(start, end), method="chord")` with the tangents
/// `fit_points_to_cad_cv` makes of the end tangents: as long as the line through the points.
fn end_tangents_interpolation(fit_points: &[Vec3], start: Vec3, end: Vec3) -> Result<BSpline, Fail> {
    // `estimate_end_tangent_magnitude(points, "chord")`
    let total = python::sum(fit_points.windows(2).map(|w| w[0].distance(w[1])));
    let normalize = |v: Vec3| {
        if v.magnitude() == 0.0 { Err(fail("ZeroDivisionError", "float division")) } else { Ok(v.normalize(total)) }
    };
    let (start, end) = (normalize(start)?, normalize(end)?);
    let n = fit_points.len() - 1;
    let p = 3;
    let (knots, mut rows) = constrained_rows(fit_points)?;
    let spacing = vec![0.0; n + 1];
    let mut first = vec![-1.0, 1.0];
    first.extend_from_slice(&spacing);
    let mut last = spacing;
    last.extend([-1.0, 1.0]);
    rows.insert(1, first);
    let at = rows.len() - 1;
    rows.insert(at, last);
    let mut points = fit_points.to_vec();
    points.insert(1, start * (knots[p + 1] / 3.0));
    let at = points.len() - 1;
    points.insert(at, end * ((1.0 - knots[knots.len() - (p + 2)]) / 3.0));
    solve_spline(rows, &points, knots)
}

/// `round_knots(knots, tolerance)`.
fn round_knots(knots: Vec<f64>, tolerance: f64) -> Result<Vec<f64>, Fail> {
    if tolerance == f64::INFINITY {
        return Err(fail("OverflowError", "cannot convert float infinity to integer"));
    }
    if tolerance.is_nan() || tolerance <= 0.0 {
        return Ok(knots);
    }
    let ndigits = -(tolerance.log10().trunc() as i64);
    if ndigits <= 0 {
        return Ok(knots);
    }
    if ndigits > 323 {
        return Ok(knots);
    }
    Ok(knots.into_iter().map(|k| python::round_to(k, ndigits as usize)).collect())
}

/// `Spline.construction_tool()`.
///
/// # Errors
/// The exceptions of ezdxf for a SPLINE it cannot make a curve of.
pub fn construction_tool(sp: &Spline) -> Result<BSpline, Fail> {
    if !sp.control_points.is_empty() {
        let weights = if sp.weights.is_empty() { None } else { Some(sp.weights.clone()) };
        let knots = if sp.knots.is_empty() { None } else { Some(round_knots(sp.knots.clone(), sp.knot_tolerance)?) };
        return BSpline::new(sp.control_points.clone(), sp.degree + 1, knots, weights);
    }
    if !sp.fit_points.is_empty() {
        return fit_points_spline(&sp.fit_points, sp.start_tangent.zip(sp.end_tangent));
    }
    Err(fail("ValueError", "Construction tool requires control- or fit points."))
}

/// `fit_points_to_cad_cv(points, tangents)`: a cubic B-spline through the points, of the given end tangents or
/// of no second derivative at the ends.
///
/// # Errors
/// `ValueError` for less than two points, and what ezdxf raises for points it cannot make a curve of.
pub fn fit_points_spline(points: &[Vec3], tangents: Option<(Vec3, Vec3)>) -> Result<BSpline, Fail> {
    if points.len() < 2 {
        return Err(fail("ValueError", "two or more points required "));
    }
    match tangents {
        Some((start, end)) => end_tangents_interpolation(points, start, end),
        None => cad_fit_point_interpolation(points),
    }
}

/// `add_spline(path, spline, level=4, reset=True)`.
///
/// # Errors
/// What ezdxf raises for the spline.
pub fn add_spline(path: &mut Path, spline: &BSpline) -> Result<(), Fail> {
    if path.is_empty() {
        path.set_start(spline.point(0.0)?);
    }
    let curves = if spline.degree() == 3 && !spline.is_rational() && spline.clamped {
        spline.bezier_decomposition()?
    } else {
        spline.cubic_bezier_approximation(4)?
    };
    add_bezier4p(path, curves);
    Ok(())
}

/// `make_path(spline)`: `add_spline(Path(), spline.construction_tool(), level=4, reset=True)`.
///
/// # Errors
/// What ezdxf raises for the SPLINE.
pub fn spline_path(sp: &Spline) -> Result<Path, Fail> {
    let spline = construction_tool(sp)?;
    let mut path = Path::default();
    add_spline(&mut path, &spline)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The control points of ezdxf on a Mac, where numpy solves with Accelerate, to the last bit.
    #[test]
    fn splines_through_points_as_numpy_solves_them() {
        let points: Vec<Vec3> = [
            (0.0, 0.0),
            (13.1, 7.7),
            (21.9, -3.3),
            (40.7, 5.1),
            (52.3, 19.9),
            (61.1, 2.3),
            (77.7, -11.3),
            (80.9, 4.1),
            (99.1, 0.7),
            (120.3, 33.3),
            (131.9, 9.1),
        ]
        .map(|(x, y)| Vec3::new(x, y, 0.0))
        .to_vec();
        let natural = fit_points_spline(&points, None).unwrap();
        assert_eq!(natural.points[0], Vec3::new(-1.2783685853752837e-16, -2.1227873316880377e-16, 0.0));
        assert_eq!(natural.points[6], Vec3::new(58.0423903734882, 0.8280784182232508, 0.0));
        assert_eq!(natural.points[11], Vec3::new(127.7536313993267, 21.765855646533172, 0.0));
        let ends = (Vec3::new(1.0, 2.0, 0.0), Vec3::new(-1.0, 0.5, 0.0));
        let tangents = fit_points_spline(&points, Some(ends)).unwrap();
        assert_eq!(tangents.points[1], Vec3::new(2.2651956010709338, 4.5303912021418675, 0.0));
        assert_eq!(tangents.points[6], Vec3::new(58.035106396840106, 0.8519180867856982, 0.0));
        assert_eq!(tangents.points[11], Vec3::new(139.90111103396134, 5.099444483019335, 0.0));
    }
}
