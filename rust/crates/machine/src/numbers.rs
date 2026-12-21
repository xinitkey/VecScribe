//! Numbers as the Python version prints and rounds them, so that the programs stay the same to the byte.

/// Digits after the point of a coordinate: 0.01 mm, and a step is 0.0125 mm.
const FIGURES: usize = 2;

/// The shortest decimal text with a resolution of 0.01 mm.
#[must_use]
pub fn coordinate(value: f64) -> String {
    let mut text = Vec::new();
    push_coordinate(&mut text, value);
    text.into_iter().map(char::from).collect()
}

/// Puts a [`coordinate`] at the end of a text in ASCII: a long note has millions of them, too many for `format!`.
pub(crate) fn push_coordinate(out: &mut Vec<u8>, value: f64) {
    let Some(hundredths) = hundredths(value) else {
        let text = format!("{value:.FIGURES$}");
        return out.extend(without_zeros(&text).as_bytes());
    };
    if hundredths == 0 {
        return out.push(b'0'); // without a sign
    }
    let digit = |n: u64| b'0' + (n % 10) as u8;
    let (mut whole, part) = (hundredths / 100, hundredths % 100);
    // from its end to its beginning
    let mut text = [0; 24];
    let mut first = text.len();
    let mut put = |byte| {
        first -= 1;
        text[first] = byte;
    };
    if part > 0 {
        if part % 10 > 0 {
            put(digit(part));
        }
        put(digit(part / 10));
        put(b'.');
    }
    put(digit(whole));
    while whole >= 10 {
        whole /= 10;
        put(digit(whole));
    }
    if value < 0.0 {
        put(b'-');
    }
    out.extend_from_slice(&text[first..]);
}

/// How many hundredths a value has without its sign: the nearest whole number to the exact value, halves to the even one,
/// as `format!` rounds. None from 2^52 on and for what is no number.
fn hundredths(value: f64) -> Option<u64> {
    const FRACTION: u32 = 52;
    let bits = value.abs().to_bits();
    // the value is mantissa / 2^shift; below the normal numbers it is not, but those are nought in any case
    let mantissa = bits & ((1 << FRACTION) - 1) | 1 << FRACTION;
    let shift = 1075_u64.checked_sub(bits >> FRACTION).filter(|&shift| shift > 0)?;
    if shift > 62 {
        return Some(0); // less than an eighth of one
    }
    let exact = mantissa * 100;
    let (whole, rest, half) = (exact >> shift, exact & ((1 << shift) - 1), 1 << (shift - 1));
    Some(whole + u64::from(rest > half || (rest == half && whole % 2 == 1)))
}

/// A whole number, halves to the even one: feeds.
#[must_use]
pub fn whole(value: f64) -> String {
    format!("{value:.0}")
}

/// Six significant figures without trailing zeros, like `%g` of C.
#[must_use]
pub fn general(value: f64) -> String {
    const SIGNIFICANT: i32 = 6;
    if !value.is_finite() {
        return match value {
            v if v.is_nan() => "nan".to_owned(),
            v if v > 0.0 => "inf".to_owned(),
            _ => "-inf".to_owned(),
        };
    }
    let scientific = format!("{value:.*e}", SIGNIFICANT as usize - 1);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..SIGNIFICANT).contains(&exponent) {
        let places = usize::try_from(SIGNIFICANT - 1 - exponent).unwrap_or(0);
        return without_zeros(&format!("{value:.places$}")).to_owned();
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{sign}{:02}", without_zeros(mantissa), exponent.abs())
}

fn without_zeros(text: &str) -> &str {
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { text }
}

/// The number a text begins with, `12`, `-1.5`, `.5` or `5.`, as `parse` reads it, and how many bytes it takes.
pub(crate) fn leading_number(text: &str) -> Option<(f64, usize)> {
    /// Whole numbers of so many figures, and these powers of ten, are exact: their quotient is rounded only once.
    const FIGURES: usize = 15;
    const POWERS: [f64; FIGURES + 1] = [1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15];
    let bytes = text.as_bytes();
    let start = usize::from(matches!(bytes.first(), Some(b'-' | b'+')));
    let mut value = 0_u64;
    let mut digits = |from: usize| {
        let figures = bytes[from..].iter().take_while(|b| b.is_ascii_digit());
        figures.fold(from, |end, b| {
            value = value.wrapping_mul(10).wrapping_add(u64::from(b - b'0'));
            end + 1
        })
    };
    let mut end = digits(start);
    let whole = end - start;
    let mut fraction = 0;
    if bytes.get(end) == Some(&b'.') {
        let last = digits(end + 1);
        fraction = last - (end + 1);
        if whole + fraction > 0 {
            end = last;
        }
    }
    match whole + fraction {
        0 => None,
        1..=FIGURES => {
            let value = value as f64 / POWERS[fraction];
            Some((if bytes[0] == b'-' { -value } else { value }, end))
        }
        _ => Some((text[..end].parse().ok()?, end)),
    }
}

/// Rounded to so many decimals: the nearest decimal to the exact value, halves to the even one.
#[must_use]
pub fn rounded(value: f64, places: usize) -> f64 {
    format!("{value:.places$}").parse().unwrap_or(value)
}

/// The smaller one, and the first of equal ones; on zeros of both signs `f64::min` may give either.
pub(crate) fn lesser(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// The larger one, and the first of equal ones.
pub(crate) fn greater(a: f64, b: f64) -> f64 {
    if b > a { b } else { a }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_have_no_zeros_to_spare_and_no_negative_zero() {
        for (value, text) in [
            (0.0, "0"),
            (-0.0, "0"),
            (0.004, "0"),
            (-0.004, "0"),
            (-0.005, "-0.01"),
            (0.005, "0.01"),
            (0.125, "0.12"),
            (0.375, "0.38"),
            (-0.125, "-0.12"),
            (10.0, "10"),
            (100.5, "100.5"),
            (99.995, "100"),
            (299.999, "300"),
            (2.675, "2.67"),
            (-0.1, "-0.1"),
        ] {
            assert_eq!(coordinate(value), text, "{value:?}");
        }
    }

    #[test]
    fn coordinates_are_those_of_format() {
        let slow = |value: f64| {
            let text = format!("{value:.2}");
            let text = text.trim_end_matches('0').trim_end_matches('.');
            if matches!(text, "" | "-" | "-0") { "0".to_owned() } else { text.to_owned() }
        };
        let mut bits = 0x9e37_79b9_7f4a_7c15_u64;
        let check = |value: f64| assert_eq!(coordinate(value), slow(value), "{value:?}");
        for value in [4503599627370495.5, 4503599627370496.0, 9007199254740993.0, 1e300, 5e-324, 2.2e-308, 0.1249, 655.365] {
            check(value);
            check(-value);
        }
        for _ in 0..200_000 {
            bits ^= bits << 13;
            bits ^= bits >> 7;
            bits ^= bits << 17;
            let many = (bits >> 11) as f64;
            check(many / 2_f64.powi((bits % 64) as i32 + 1)); // of any size
            check(-many / 3e13); // of a sheet
            check((bits % 1_000_000) as f64 / 8.0); // halfway between two
            check((bits % 100_000) as f64 / 100.0 + 0.005); // nearly so
        }
    }

    #[test]
    fn leading_numbers_are_those_of_parse() {
        for (text, length) in
            [("1.X", 2), (".5.5", 2), ("-.5", 3), ("+7-", 2), ("-0Y", 2), ("12345678901234567.25Z", 20), ("1e5", 1)]
        {
            let want: f64 = text[..length].parse().expect("a number");
            assert_eq!(leading_number(text).map(|(v, end)| (v.to_bits(), end)), Some((want.to_bits(), length)), "{text}");
        }
        assert!(["", "-", ".", "-.", "+.Y1", "X", "--1", "é"].into_iter().all(|text| leading_number(text).is_none()));
        let mut bits = 0x9e37_79b9_7f4a_7c15_u64;
        for _ in 0..200_000 {
            bits ^= bits << 13;
            bits ^= bits >> 7;
            bits ^= bits << 17;
            let (whole, part) = (bits >> 32 >> (bits % 32), bits as u32 >> (bits % 31));
            for text in [format!("{whole}.{part}"), format!("-{whole}.{part:05}"), format!("{whole}")] {
                let want = text.parse().ok().map(|v: f64| (v.to_bits(), text.len()));
                assert_eq!(leading_number(&text).map(|(v, end)| (v.to_bits(), end)), want, "{text}");
            }
        }
    }

    #[test]
    fn whole_numbers_round_halves_to_even() {
        for (value, text) in [(0.5, "0"), (1.5, "2"), (2.5, "2"), (3333.3, "3333"), (1234.5, "1234"), (1235.5, "1236")] {
            assert_eq!(whole(value), text, "{value:?}");
        }
    }

    #[test]
    fn general_numbers_are_those_of_c() {
        for (value, text) in [
            (0.0, "0"),
            (-0.0, "-0"),
            (5000.0, "5000"),
            (2.54, "2.54"),
            (123_456.0, "123456"),
            (999_999.5, "1e+06"),
            (1_234_567.0, "1.23457e+06"),
            (0.0001, "0.0001"),
            (0.000_012_34, "1.234e-05"),
            (91.1, "91.1"),
            (1e100, "1e+100"),
            (f64::INFINITY, "inf"),
            (f64::NEG_INFINITY, "-inf"),
            (f64::NAN, "nan"),
        ] {
            assert_eq!(general(value), text, "{value:?}");
        }
    }

    #[test]
    fn rounding_looks_at_the_exact_value() {
        for (value, places, want) in [(2.675, 2, 2.67), (0.125, 2, 0.12), (0.375, 2, 0.38), (1.0005, 3, 1.0), (-2.5, 0, -2.0)] {
            assert_eq!(rounded(value, places), want, "{value:?}");
        }
    }
}
