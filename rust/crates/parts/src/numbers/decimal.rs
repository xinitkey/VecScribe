//! Decimal numbers with all their figures, as far as Python's `decimal` is needed.

use crate::python_text::{decimal_value, strip};

/// The figures Python calculates with.
const PRECISION: usize = 28;
/// The last place a number has in a calculation.
const LAST_PLACE: i64 = -1_000_026;
/// The largest place of any number.
const FIRST_PLACE_OF_ALL: i128 = 999_999_999_999_999_999;
/// The last place of any number.
const LAST_PLACE_OF_ALL: i128 = -1_999_999_999_999_999_997;
/// Figures before and after the comma.
const EXACT_PRECISION: usize = 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rounding {
    HalfEven,
    HalfUp,
}

/// A finite number.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Decimal {
    negative: bool,
    /// Without zeros in front; nought has none.
    figures: Vec<u8>,
    /// The place of the last figure: 0 for ones, -1 for tenths.
    place: i64,
}

impl Decimal {
    /// What `Decimal(text)` understands, if it is finite.
    pub(super) fn parse(text: &str) -> Option<Self> {
        let mut plain = String::with_capacity(text.len());
        for c in strip(text).chars().filter(|&c| c != '_') {
            match decimal_value(c) {
                Some(figure) => plain.push(char::from(b'0' + figure)),
                None if c.is_ascii() => plain.push(c),
                None => return None,
            }
        }
        let (negative, rest) = match plain.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, plain.strip_prefix('+').unwrap_or(&plain)),
        };
        let (number, exponent) = match rest.split_once(['e', 'E']) {
            Some((number, exponent)) => (number, whole_number(exponent)?),
            None => (rest, 0),
        };
        let (whole, part) = number.split_once('.').unwrap_or((number, ""));
        if whole.is_empty() && part.is_empty() || !whole.bytes().chain(part.bytes()).all(|b| b.is_ascii_digit()) {
            return None;
        }
        let figures: Vec<u8> = whole.bytes().chain(part.bytes()).map(|b| b - b'0').skip_while(|&figure| figure == 0).collect();
        let place = exponent - i128::try_from(part.len()).ok()?;
        let first = place + i128::try_from(figures.len().max(1)).ok()? - 1;
        if first > FIRST_PLACE_OF_ALL || place < LAST_PLACE_OF_ALL {
            return None;
        }
        Some(Self { negative, figures, place: i64::try_from(place).ok()? })
    }

    pub(super) fn is_zero(&self) -> bool {
        self.figures.is_empty()
    }

    /// Below nought.
    pub(super) fn is_negative(&self) -> bool {
        self.negative && !self.is_zero()
    }

    /// Whether the number, as a calculation has it, is at least a one with so many zeros.
    pub(super) fn reaches(&self, zeros: i64) -> bool {
        self.clone().calculated().is_at_least(zeros)
    }

    /// Whether it is at least a one with so many zeros, exactly.
    fn is_at_least(&self, zeros: i64) -> bool {
        !self.is_zero() && self.first_place() >= zeros
    }

    /// Whether it is from nought up to, but without, a whole number.
    pub(super) fn is_within(&self, end: u32) -> bool {
        let end: Vec<u8> = end.to_string().bytes().map(|b| b - b'0').collect();
        let places = i64::try_from(end.len()).unwrap_or(i64::MAX);
        if self.is_zero() {
            return true;
        }
        if self.negative || self.is_at_least(places) {
            return false;
        }
        if !self.is_at_least(places - 1) {
            return true;
        }
        let wide: Vec<u8> = self.figures.iter().copied().chain(std::iter::repeat_n(0, end.len())).collect();
        wide[..end.len()] < end[..]
    }

    /// As the result of a calculation: no more than 28 figures.
    pub(super) fn calculated(mut self) -> Self {
        if self.figures.len() > PRECISION {
            let place = self.place + places(self.figures.len() - PRECISION);
            self = self.rounded(place, Rounding::HalfEven);
            if self.figures.len() > PRECISION {
                self = self.rounded(place + 1, Rounding::HalfEven);
            }
        }
        if self.place < LAST_PLACE { self.rounded(LAST_PLACE, Rounding::HalfEven) } else { self }
    }

    pub(super) fn percent(mut self) -> Self {
        self.place += 2;
        self.calculated()
    }

    pub(super) fn negated(self) -> Self {
        let mut out = self.calculated();
        out.negative = !out.negative && !out.is_zero();
        out
    }

    /// The figures without a sign, so many of them after the point; none if they would be more than 60.
    pub(super) fn plain(&self, decimals: usize) -> Option<String> {
        // Python has no last place but this one
        let place = -places(decimals).min(-LAST_PLACE);
        let shift = self.place - place;
        if !self.is_zero() && places(self.figures.len()) + shift > places(EXACT_PRECISION) {
            return None;
        }
        let mut number = self.clone();
        if shift < 0 {
            number = number.rounded(place, Rounding::HalfUp);
        } else if !number.is_zero() {
            number.figures.resize(number.figures.len() + usize::try_from(shift).ok()?, 0);
        }
        // a carry may make one figure too many
        if number.figures.len() > EXACT_PRECISION {
            return None;
        }
        let decimals = usize::try_from(-place).ok()?;
        let missing = (decimals + 1).saturating_sub(number.figures.len());
        let mut out: String =
            std::iter::repeat_n('0', missing).chain(number.figures.iter().map(|f| char::from(b'0' + f))).collect();
        if decimals > 0 {
            out.insert(out.len() - decimals, '.');
        }
        Some(out)
    }

    /// The nearest float.
    pub(super) fn to_f64(&self) -> f64 {
        let sign = if self.negative { "-" } else { "" };
        let figures: String = self.figures.iter().map(|f| char::from(b'0' + f)).collect();
        format!("{sign}0{figures}e{}", self.place).parse().unwrap_or(f64::NAN)
    }

    /// The place of the first figure.
    fn first_place(&self) -> i64 {
        self.place + places(self.figures.len()) - 1
    }

    /// Without the figures behind a place.
    fn rounded(mut self, place: i64, rounding: Rounding) -> Self {
        let Ok(dropped @ 1..) = usize::try_from(place.saturating_sub(self.place)) else { return self };
        let kept = self.figures.len().checked_sub(dropped);
        let rest = self.figures.split_off(kept.unwrap_or(0));
        let first = if kept.is_some() { rest.first().copied().unwrap_or(0) } else { 0 };
        let is_half = first == 5 && rest.iter().skip(1).all(|&f| f == 0);
        let is_even = self.figures.last().is_none_or(|f| f % 2 == 0);
        let up = first >= 5 && !(rounding == Rounding::HalfEven && is_half && is_even);
        self.place = place;
        if up {
            let nines = self.figures.iter().rev().take_while(|&&f| f == 9).count();
            let last = self.figures.len() - nines;
            self.figures[last..].fill(0);
            match last.checked_sub(1) {
                Some(before) => self.figures[before] += 1,
                None => self.figures.insert(0, 1),
            }
        }
        self
    }
}

fn places(count: usize) -> i64 {
    i64::try_from(count).unwrap_or(i64::MAX)
}

/// A whole number with its sign; one that is too large for any use becomes the largest.
fn whole_number(text: &str) -> Option<i128> {
    const LARGEST: i128 = 1 << 100;
    let (sign, figures) = match text.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, text.strip_prefix('+').unwrap_or(text)),
    };
    if figures.is_empty() || !figures.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(sign * figures.bytes().fold(0, |value: i128, b| (value * 10 + i128::from(b - b'0')).min(LARGEST)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decimal(text: &str) -> Decimal {
        Decimal::parse(text).unwrap_or_else(|| panic!("{text}"))
    }

    fn plain(text: &str, decimals: usize) -> Option<String> {
        decimal(text).plain(decimals)
    }

    #[test]
    fn what_python_reads() {
        for (text, value) in [
            ("12", 12.0),
            (" +1_0.5\u{1f}", 10.5),
            ("1.", 1.0),
            (".5", 0.5),
            ("-1.e2", -100.0),
            ("٣", 3.0),
            ("_1__2_e_1", 120.0),
            ("00.0500", 0.05),
        ] {
            assert_eq!(decimal(text).to_f64(), value, "{text}");
        }
        for text in [
            "",
            ".",
            "e5",
            "1e",
            "1e+",
            "1.2.3",
            "1e5.",
            "--1",
            "+ 1",
            "1 2",
            "0x1",
            "NaN",
            "inf",
            "-Infinity",
            "snan1",
            "²",
            "1\0",
            "1e2e3",
        ] {
            assert_eq!(Decimal::parse(text), None, "{text}");
        }
    }

    #[test]
    fn exponents_have_an_end() {
        assert!(Decimal::parse("1e999999999999999999").is_some());
        assert!(Decimal::parse("10e999999999999999999").is_none());
        assert!(Decimal::parse("1e-1999999999999999997").is_some());
        assert!(Decimal::parse("0e-1999999999999999998").is_none());
        assert!(Decimal::parse(&format!("1e{}", "9".repeat(1000))).is_none());
        assert_eq!(decimal("1e-1999999999999999997").to_f64(), 0.0);
    }

    #[test]
    fn halves_go_up_when_shown() {
        assert_eq!(plain("0.125", 2).as_deref(), Some("0.13"));
        assert_eq!(plain("-2.5", 0).as_deref(), Some("3"));
        assert_eq!(plain("2.49999999999999999999999999999", 0).as_deref(), Some("2"));
        assert_eq!(plain("99.95", 1).as_deref(), Some("100.0"));
        assert_eq!(plain("0.05", 0).as_deref(), Some("0"));
        assert_eq!(plain("0.5", 0).as_deref(), Some("1"));
        assert_eq!(plain("0", 3).as_deref(), Some("0.000"));
        assert_eq!(plain("12e3", 1).as_deref(), Some("12000.0"));
        assert_eq!(plain("1e-9", 9).as_deref(), Some("0.000000001"));
    }

    #[test]
    fn no_more_than_sixty_figures() {
        assert_eq!(plain("1", 59).map(|s| s.len()), Some(61));
        assert_eq!(plain("1", 60), None);
        assert_eq!(plain("0", 100).map(|s| s.len()), Some(102));
        assert_eq!(plain("1e-80", 100).as_deref().map(|s| s.ends_with(&format!("1{}", "0".repeat(20)))), Some(true));
        // 60 figures and the carry
        assert_eq!(plain(&format!("9.{}", "9".repeat(60)), 59), None);
        assert_eq!(plain(&format!("9.{}", "9".repeat(60)), 58).map(|s| s.len()), Some(61));
    }

    #[test]
    fn calculated_with_28_figures() {
        let nines = "9".repeat(28);
        assert!(!decimal(&format!("{nines}4")).reaches(29));
        assert!(decimal(&format!("{nines}5")).reaches(29));
        assert!(decimal("1e28").reaches(28) && !decimal("0.9e28").reaches(28));
        assert!(!decimal("0e400").reaches(0));
        let even = decimal("1.0000000000000000000000000005").percent();
        assert_eq!(even.plain(26).as_deref(), Some("100.00000000000000000000000000"));
        let odd = decimal("1.0000000000000000000000000015").percent();
        assert_eq!(odd.plain(26).as_deref(), Some("100.00000000000000000000000020"));
    }

    #[test]
    fn signs() {
        assert!(decimal("-1").is_negative() && !decimal("-0").is_negative());
        assert!(!decimal("-1").negated().is_negative() && decimal("1").negated().is_negative());
        assert!(!decimal("0").negated().is_negative());
        assert!(!decimal("-1e-2000000").percent().is_negative());
    }

    #[test]
    fn within_a_whole_number() {
        for text in ["0", "-0", "0.5", "2958465.9999999999999999999999", "1e-400", "2958465"] {
            assert!(decimal(text).is_within(2_958_466), "{text}");
        }
        for text in ["-0.5", "2958466", "2958466.00000000000000000001", "3e6", "1e400", "29584660"] {
            assert!(!decimal(text).is_within(2_958_466), "{text}");
        }
    }
}
