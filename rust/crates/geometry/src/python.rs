//! Numbers as Python treats them, so that what is drawn comes out the same to the last bit.

/// `max(a, b)`: the first of two equal ones, and the first when the other is not a number.
#[must_use]
pub fn max(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

/// `min(a, b)`, likewise.
#[must_use]
pub fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `max(values)` of a sequence; none for an empty one.
pub fn largest(values: impl IntoIterator<Item = f64>) -> Option<f64> {
    values.into_iter().reduce(max)
}

/// `min(values)` of a sequence; none for an empty one.
pub fn smallest(values: impl IntoIterator<Item = f64>) -> Option<f64> {
    values.into_iter().reduce(min)
}

/// `sum(values)` of Python 3.12 and later, which keeps what is lost in rounding (Neumaier) and adds it at the end.
///
/// The program is shipped with Python 3.13; 3.10 and 3.11 add plainly and may differ in the last bit.
pub fn sum(values: impl IntoIterator<Item = f64>) -> f64 {
    let mut values = values.into_iter();
    let Some(first) = values.next() else { return 0.0 };
    let mut total = 0.0 + first; // the 0 a sum begins with
    let mut lost = 0.0;
    for x in values {
        let t = total + x;
        lost += if total.abs() >= x.abs() { (total - t) + x } else { (x - t) + total };
        total = t;
    }
    // keeps the sign of a negative sum, and an endless one from becoming NaN
    if lost != 0.0 && lost.is_finite() {
        total += lost;
    }
    total
}

/// `math.cos(angle), math.sin(angle)`: two calls of the C library, as Python makes them.
///
/// Asked for both of one angle, the compiler on macOS calls `__sincos_stret` instead, whose sine is now and then one
/// unit in the last place off (found by `tools/fuzz_notes.py`).
#[must_use]
pub fn cos_sin(angle: f64) -> (f64, f64) {
    (angle.cos(), std::hint::black_box(angle).sin())
}

/// `round(value, places)`: the nearest decimal to the exact value, halves to the even one.
#[must_use]
pub fn round_to(value: f64, places: usize) -> f64 {
    format!("{value:.places$}").parse().unwrap_or(value)
}

/// `int(value)`: the whole part, towards nought.
#[must_use]
pub fn whole(value: f64) -> i64 {
    value.trunc() as i64
}

/// `math.hypot(x, y)` of Python 3.10 and later, which is CPython's own and nearly always exact; `f64::hypot` (and
/// numpy's) is the C library's, off by the last bit now and then.
#[must_use]
pub fn hypot(x: f64, y: f64) -> f64 {
    crate::distance(crate::Point::new(x, y), crate::Point::ORIGIN)
}

/// `a % b` of Python: the rest has the sign of `b`.
#[must_use]
pub fn modulo(a: f64, b: f64) -> f64 {
    let rest = a % b;
    if rest != 0.0 && (rest < 0.0) != (b < 0.0) {
        rest + b
    } else if rest == 0.0 {
        0.0_f64.copysign(b)
    } else {
        rest
    }
}

/// `repr` of a float: the shortest text that reads back as the same number.
#[must_use]
pub fn repr(value: f64) -> String {
    if value.is_nan() {
        return "nan".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf".to_owned() } else { "-inf".to_owned() };
    }
    let scientific = format!("{value:e}");
    let (figures, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..16).contains(&exponent) {
        let text = format!("{value}");
        if text.contains('.') { text } else { text + ".0" }
    } else {
        format!("{figures}e{}{:02}", if exponent < 0 { '-' } else { '+' }, exponent.abs())
    }
}

/// `float(text)` of Python: spaces around, `_` between figures, `inf` and `nan` too.
#[must_use]
pub fn python_float(text: &str) -> Option<f64> {
    let t = text.trim();
    // nearly every number is plain, and is read as it stands
    if t.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'e' | b'E')) {
        return t.parse().ok();
    }
    if t.contains('_') {
        let b = t.as_bytes();
        let fine = (0..b.len())
            .all(|i| b[i] != b'_' || (i > 0 && i + 1 < b.len() && b[i - 1].is_ascii_digit() && b[i + 1].is_ascii_digit()));
        if !fine {
            return None;
        }
    }
    let t = t.replace('_', "");
    let lower = t.to_ascii_lowercase();
    let body = lower.trim_start_matches(['+', '-']);
    if !["inf", "infinity", "nan"].contains(&body) && !body.chars().all(|c| c.is_ascii_digit() || "e.+-".contains(c)) {
        return None;
    }
    t.parse().ok()
}

/// `int(text)` of Python.
#[must_use]
pub fn python_int(text: &str) -> Option<i64> {
    let t = text.trim();
    if !t.contains('_') {
        return t.parse().ok();
    }
    let t = t.replace('_', "");
    let digits = t.trim_start_matches(['+', '-']);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) || text.trim().starts_with('_') {
        return None;
    }
    t.parse().ok()
}

/// `math.fsum(values)`: the sum rounded once, from the exact one (the partials of Shewchuk, as CPython keeps them).
///
/// # Errors
/// The exception of Python: `OverflowError` when a partial sum of finite numbers overflows, `ValueError` for both
/// endless signs.
pub fn fsum(values: impl IntoIterator<Item = f64>) -> Result<f64, (&'static str, &'static str)> {
    let mut partials: Vec<f64> = Vec::new();
    let (mut special, mut endless) = (0.0_f64, 0.0_f64);
    for value in values {
        let mut x = value;
        let mut i = 0;
        for j in 0..partials.len() {
            let mut y = partials[j];
            if x.abs() < y.abs() {
                std::mem::swap(&mut x, &mut y);
            }
            let hi = x + y;
            let yr = hi - x;
            let lo = y - yr;
            if lo != 0.0 {
                partials[i] = lo;
                i += 1;
            }
            x = hi;
        }
        partials.truncate(i);
        if x != 0.0 {
            if !x.is_finite() {
                if value.is_finite() {
                    return Err(("OverflowError", "intermediate overflow in fsum"));
                }
                if value.is_infinite() {
                    endless += value;
                }
                special += value;
                partials.clear();
            } else {
                partials.push(x);
            }
        }
    }
    if special != 0.0 {
        return if endless.is_nan() { Err(("ValueError", "-inf + inf in fsum")) } else { Ok(special) };
    }
    let mut hi = 0.0;
    let mut n = partials.len();
    if n > 0 {
        n -= 1;
        hi = partials[n];
        let mut lo = 0.0;
        while n > 0 {
            let x = hi;
            n -= 1;
            let y = partials[n];
            hi = x + y;
            let yr = hi - x;
            lo = y - yr;
            if lo != 0.0 {
                break;
            }
        }
        if n > 0 && ((lo < 0.0 && partials[n - 1] < 0.0) || (lo > 0.0 && partials[n - 1] > 0.0)) {
            let y = lo * 2.0;
            let x = hi + y;
            let yr = x - hi;
            if y == yr {
                hi = x;
            }
        }
    }
    Ok(hi)
}

/// `divmod(v, w)` of two floats: the quotient rounded down and the rest with the sign of `w`; none for `w` nought.
#[must_use]
pub fn divmod(v: f64, w: f64) -> Option<(f64, f64)> {
    if w == 0.0 {
        return None;
    }
    let mut rest = v % w;
    let mut div = (v - rest) / w;
    if rest != 0.0 {
        if (w < 0.0) != (rest < 0.0) {
            rest += w;
            div -= 1.0;
        }
    } else {
        rest = 0.0_f64.copysign(w);
    }
    let quotient = if div != 0.0 {
        let mut q = div.floor();
        if div - q > 0.5 {
            q += 1.0;
        }
        q
    } else {
        0.0_f64.copysign(v / w)
    };
    Some((quotient, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats_print_as_python_prints_them() {
        let shown =
            [0.0, -0.0, 1.0, 0.1, 1e15, 1e16, 1.5e16, 1e-4, 1.25e-5, 123456.789, 1e100, f64::INFINITY, f64::NAN].map(repr);
        let python = [
            "0.0",
            "-0.0",
            "1.0",
            "0.1",
            "1000000000000000.0",
            "1e+16",
            "1.5e+16",
            "0.0001",
            "1.25e-05",
            "123456.789",
            "1e+100",
            "inf",
            "nan",
        ];
        assert_eq!(shown, python);
    }

    #[test]
    fn as_python() {
        assert!(max(0.0, -0.0).is_sign_positive());
        assert!(max(-0.0, 0.0).is_sign_negative());
        assert_eq!(max(1.0, f64::NAN), 1.0);
        assert!(max(f64::NAN, 1.0).is_nan());
        assert_eq!(sum([]), 0.0);
        assert!(sum([-0.0]).is_sign_positive());
        assert!(sum([-0.0, -0.0]).is_sign_positive());
        assert_eq!(sum([0.1; 10]), 1.0);
        assert_eq!(sum([1e16, 1.0, -1e16]), 1.0);
        assert_eq!(sum([f64::INFINITY, 1.0]), f64::INFINITY);
        // an angle whose sine __sincos_stret gives one unit too large
        let angle = f64::from_bits(0xbf97_fea4_c65a_c22c);
        assert_eq!(cos_sin(angle), (std::hint::black_box(angle).cos(), std::hint::black_box(angle).sin()));
        if cfg!(target_os = "macos") {
            // other systems have libraries of their own, and Python there answers as they do
            assert_eq!(cos_sin(angle), (f64::from_bits(0x3fef_fdc0_47d7_6970), f64::from_bits(0xbf97_fe14_dfc6_57b9)));
        }
        assert_eq!(whole(-0.5), 0);
        assert_eq!(whole(2.9), 2);
        assert_eq!((modulo(7.5, 2.0), modulo(-7.5, 2.0), modulo(7.5, -2.0)), (1.5, 0.5, -0.5));
        assert!(modulo(-0.0, 3.0).is_sign_positive() && modulo(4.0, 2.0) == 0.0);
    }

    #[test]
    fn exact_sums_and_divisions_as_python() {
        // math.fsum([0.1] * 10) == 1.0, math.fsum([1e-16, 1, 1e16]) == 1.0000000000000002e16
        assert_eq!(fsum([0.1; 10]), Ok(1.0));
        assert_eq!(fsum([1e-16, 1.0, 1e16]), Ok(1.000_000_000_000_000_2e16));
        assert_eq!(fsum([f64::INFINITY, f64::NEG_INFINITY]), Err(("ValueError", "-inf + inf in fsum")));
        assert_eq!(fsum([f64::MAX, f64::MAX]), Err(("OverflowError", "intermediate overflow in fsum")));
        // divmod(7.5, 2) == (3.0, 1.5), divmod(-7.5, 2) == (-4.0, 0.5), divmod(0.3, 0.1) == (2.0, 0.09999999999999998)
        assert_eq!(divmod(7.5, 2.0), Some((3.0, 1.5)));
        assert_eq!(divmod(-7.5, 2.0), Some((-4.0, 0.5)));
        assert_eq!(divmod(0.3, 0.1), Some((2.0, 0.099_999_999_999_999_98)));
        assert_eq!(divmod(1.0, 0.0), None);
    }
}
