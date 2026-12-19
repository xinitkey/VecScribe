//! The few things of numpy that graphs use, element by element as numpy 2 does them; public only for comparing.

/// `np.minimum`: not a number wins.
pub fn minimum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}

/// `np.maximum`: not a number wins.
pub fn maximum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

/// `np.clip`.
pub fn clip(x: f64, lo: f64, hi: f64) -> f64 {
    minimum(maximum(x, lo), hi)
}

/// `np.nan_to_num(x, nan=inf)`: the endless become the largest numbers.
pub fn nan_to_inf(x: f64) -> f64 {
    if x.is_nan() {
        f64::INFINITY
    } else if x.is_infinite() {
        f64::MAX.copysign(x)
    } else {
        x
    }
}

/// `np.linspace(start, stop, num)`.
pub fn linspace(start: f64, stop: f64, num: usize) -> Vec<f64> {
    if num == 0 {
        return Vec::new();
    }
    let div = num - 1;
    let delta = stop - start;
    let mut out: Vec<f64> = (0..num).map(|k| k as f64).collect();
    if div > 0 {
        let step = delta / div as f64;
        if step == 0.0 {
            for y in &mut out {
                *y = *y / div as f64 * delta;
            }
        } else {
            for y in &mut out {
                *y *= step;
            }
        }
    } else {
        for y in &mut out {
            *y *= delta;
        }
    }
    for y in &mut out {
        *y += start;
    }
    if num > 1 {
        out[num - 1] = stop;
    }
    out
}

/// `np.percentile(values, q)` of the default (linear) method; the values sorted, none of them NaN.
pub fn percentile(sorted: &[f64], q: f64) -> f64 {
    let n = sorted.len();
    let Some(&last) = sorted.last() else { return f64::NAN };
    let index = (n - 1) as f64 * (q / 100.0);
    let (previous, next, gamma) = if index >= (n - 1) as f64 {
        (last, last, index + 1.0)
    } else if index < 0.0 {
        (sorted[0], sorted[0], index)
    } else {
        let below = index.floor();
        let i = below as usize;
        (sorted[i], sorted[i + 1], index - below)
    };
    let diff = next - previous;
    if gamma >= 0.5 { next - diff * (1.0 - gamma) } else { previous + diff * gamma }
}

/// `np.interp(x, xp, fp)` for `xp` in order; between two points the line is multiplied and added in one, as numpy on
/// arm64 is compiled.
pub fn interp(xs: &[f64], xp: &[f64], fp: &[f64]) -> Vec<f64> {
    let n = xp.len();
    let (Some(&left), Some(&right)) = (fp.first(), fp.last()) else { return vec![f64::NAN; xs.len()] };
    xs.iter()
        .map(|&x| {
            if x.is_nan() {
                return x;
            }
            if n == 1 {
                return if x < xp[0] {
                    left
                } else if x > xp[0] {
                    right
                } else {
                    fp[0]
                };
            }
            if x > xp[n - 1] {
                return right;
            }
            if x < xp[0] {
                return left;
            }
            let j = xp.partition_point(|&v| v <= x) - 1;
            if j == n - 1 || xp[j] == x {
                return fp[j];
            }
            let slope = (fp[j + 1] - fp[j]) / (xp[j + 1] - xp[j]);
            let mut found = slope.mul_add(x - xp[j], fp[j]);
            if found.is_nan() {
                found = slope.mul_add(x - xp[j + 1], fp[j + 1]);
                if found.is_nan() && fp[j] == fp[j + 1] {
                    found = fp[j];
                }
            }
            found
        })
        .collect()
}

/// `np.insert(values, at, new)`: each new value before the old one at its place, in the order given.
pub fn insert<T: Copy>(values: &[T], at: &[usize], new: &[T]) -> Vec<T> {
    let mut out = Vec::with_capacity(values.len() + new.len());
    let mut k = 0;
    for (i, &value) in values.iter().enumerate() {
        while k < at.len() && at[k] == i {
            out.push(new[k]);
            k += 1;
        }
        out.push(value);
    }
    out.extend_from_slice(&new[k..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_numpy() {
        assert_eq!(linspace(0.0, 1.0, 5), [0.0, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(linspace(2.0, 2.0, 1), [2.0]);
        assert_eq!(linspace(0.0, 0.0, 3), [0.0, 0.0, 0.0]);
        let sorted = [1.0, 2.0, 3.0, 4.0, 10.0];
        assert_eq!(percentile(&sorted, 50.0), 3.0);
        assert_eq!(percentile(&sorted, 95.0), 8.799999999999999);
        assert_eq!(percentile(&sorted, 100.0), 10.0);
        assert_eq!(interp(&[0.5, -1.0, 3.0, 1.0], &[0.0, 1.0, 1.0, 2.0], &[0.0, 2.0, 3.0, 4.0]), [1.0, 0.0, 4.0, 3.0]);
        assert_eq!(insert(&[1, 2, 3], &[1, 1, 3], &[7, 8, 9]), [1, 7, 8, 2, 3, 9]);
        assert!(minimum(1.0, f64::NAN).is_nan() && clip(f64::NAN, 0.0, 1.0).is_nan());
        assert_eq!((nan_to_inf(f64::NAN), nan_to_inf(f64::NEG_INFINITY)), (f64::INFINITY, -f64::MAX));
    }
}
