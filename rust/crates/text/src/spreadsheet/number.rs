//! Numbers as a spreadsheet shows them (`format_number`), with the decimals of Python's `Decimal` and the floats of its
//! `format`, so that every figure is the one the Python version writes.

use std::cmp::Ordering;

use crate::chars::{decimal_value, is_decimal, is_space, trim};

/// Significant digits of Python's default context, which `*`, `-` and `abs` round to.
const CONTEXT: usize = 28;
/// Of the context `quantize` runs in.
const EXACT: usize = 60;

/// A finite `Decimal`: digits without leading zeros (none for zero), times ten to `exp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Decimal {
    negative: bool,
    digits: Vec<u8>,
    exp: i64,
}

/// What `Decimal(text)` makes of a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Parsed {
    Finite(Decimal),
    /// Infinity or NaN.
    Special,
}

impl Decimal {
    /// `Decimal(text)`: spaces around, underscores anywhere and digits of any script are allowed.
    pub(crate) fn parse(text: &str) -> Option<Parsed> {
        let mut ascii = String::new();
        for c in trim(text).chars() {
            if c == '_' {
                continue;
            }
            if c.is_ascii() {
                ascii.push(c.to_ascii_lowercase());
            } else if is_decimal(c) {
                ascii.push(char::from_digit(decimal_value(c)?, 10)?);
            } else {
                return None;
            }
        }
        let (negative, rest) = match ascii.as_bytes().first() {
            Some(b'-') => (true, &ascii[1..]),
            Some(b'+') => (false, &ascii[1..]),
            _ => (false, ascii.as_str()),
        };
        if matches!(rest, "inf" | "infinity") {
            return Some(Parsed::Special);
        }
        for nan in ["snan", "nan"] {
            if let Some(payload) = rest.strip_prefix(nan) {
                return payload.bytes().all(|b| b.is_ascii_digit()).then_some(Parsed::Special);
            }
        }
        let (number, exponent) = match rest.split_once('e') {
            Some((n, e)) => (n, Some(e)),
            None => (rest, None),
        };
        let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
        if whole.is_empty() && fraction.is_empty() || !(whole.bytes().chain(fraction.bytes()).all(|b| b.is_ascii_digit())) {
            return None;
        }
        let mut exp = match exponent {
            Some(e) => {
                let digits = e.strip_prefix(['+', '-']).unwrap_or(e);
                if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let size: i64 = digits.parse().unwrap_or(i64::MAX / 4).min(i64::MAX / 4);
                if e.starts_with('-') { -size } else { size }
            }
            None => 0,
        };
        exp -= i64::try_from(fraction.len()).ok()?;
        let digits: Vec<u8> = whole.bytes().chain(fraction.bytes()).map(|b| b - b'0').skip_while(|&d| d == 0).collect();
        Some(Parsed::Finite(Self { negative, digits, exp }))
    }

    fn from_int(n: u64) -> Self {
        Self { negative: false, digits: n.to_string().bytes().map(|b| b - b'0').collect(), exp: 0 }.normal()
    }

    fn normal(mut self) -> Self {
        let zeros = self.digits.iter().take_while(|&&d| d == 0).count();
        self.digits.drain(..zeros);
        self
    }

    pub(crate) fn is_zero(&self) -> bool {
        self.digits.is_empty()
    }

    /// `value < 0`.
    pub(crate) fn is_negative(&self) -> bool {
        self.negative && !self.is_zero()
    }

    fn adjusted(&self) -> i64 {
        self.exp + self.digits.len() as i64 - 1
    }

    /// The magnitudes compared.
    fn cmp_abs(&self, other: &Self) -> Ordering {
        match (self.is_zero(), other.is_zero()) {
            (true, true) => return Ordering::Equal,
            (true, false) => return Ordering::Less,
            (false, true) => return Ordering::Greater,
            _ => {}
        }
        self.adjusted().cmp(&other.adjusted()).then_with(|| {
            let longest = self.digits.len().max(other.digits.len());
            let digit = |d: &Self, i: usize| d.digits.get(i).copied().unwrap_or(0);
            (0..longest).map(|i| digit(self, i).cmp(&digit(other, i))).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
        })
    }

    /// `value < n` for a whole `n` of at least 0.
    pub(crate) fn below(&self, n: u64) -> bool {
        self.is_negative() || self.cmp_abs(&Self::from_int(n)) == Ordering::Less
    }

    /// `abs(value) >= 10 ** k`.
    pub(crate) fn at_least_ten_to(&self, k: i64) -> bool {
        !self.is_zero() && self.adjusted() >= k
    }

    /// Rounded half to even to the digits of the default context, as every operation is.
    fn in_context(mut self) -> Self {
        if self.digits.len() > CONTEXT {
            let drop = self.digits.len() - CONTEXT;
            let rest = self.digits.split_off(CONTEXT);
            let half = match rest[0].cmp(&5) {
                Ordering::Greater => true,
                Ordering::Less => false,
                Ordering::Equal => rest[1..].iter().any(|&d| d != 0) || self.digits.last().is_some_and(|d| d % 2 == 1),
            };
            self.exp += drop as i64;
            if half {
                self.round_up();
            }
            if self.digits.len() > CONTEXT {
                self.digits.pop();
                self.exp += 1;
            }
        }
        self
    }

    fn round_up(&mut self) {
        for d in self.digits.iter_mut().rev() {
            if *d == 9 {
                *d = 0;
            } else {
                *d += 1;
                return;
            }
        }
        self.digits.insert(0, 1);
    }

    /// `value * 100`.
    pub(crate) fn hundred_times(mut self) -> Self {
        self.exp += 2;
        self.in_context()
    }

    /// `-value`.
    pub(crate) fn negated(mut self) -> Self {
        self.negative = !self.negative;
        self.in_context()
    }

    /// `abs(value)`.
    pub(crate) fn absolute(mut self) -> Self {
        self.negative = false;
        self.in_context()
    }

    /// `float(value)`.
    pub(crate) fn to_f64(&self) -> f64 {
        if self.is_zero() {
            return if self.negative { -0.0 } else { 0.0 };
        }
        let digits: String = self.digits.iter().map(|d| char::from(b'0' + d)).collect();
        format!("{}{digits}e{}", if self.negative { "-" } else { "" }, self.exp).parse().unwrap_or(f64::NAN)
    }

    /// `format(value.copy_abs().quantize(Decimal(1).scaleb(-most), ROUND_HALF_UP, Context(prec=60)), "f")`; none
    /// where Python raises `InvalidOperation`.
    pub(crate) fn fixed(&self, most: usize) -> Option<String> {
        let target = -(most as i64);
        let mut digits = self.digits.clone();
        if self.exp >= target {
            digits.extend(std::iter::repeat_n(0, usize::try_from(self.exp - target).ok()?));
        } else {
            let drop = usize::try_from(target - self.exp).ok()?;
            let up = match drop.cmp(&digits.len()) {
                Ordering::Less => digits[digits.len() - drop] >= 5,
                Ordering::Equal => digits.first().is_some_and(|&d| d >= 5),
                Ordering::Greater => false,
            };
            digits.truncate(digits.len().saturating_sub(drop));
            let mut kept = Self { negative: false, digits, exp: target };
            if up {
                kept.round_up();
            }
            digits = kept.digits;
        }
        let digits: Vec<u8> = digits.into_iter().skip_while(|&d| d == 0).collect();
        if digits.len() > EXACT {
            return None;
        }
        let mut text: String = digits.iter().map(|d| char::from(b'0' + d)).collect();
        if text.is_empty() {
            text.push('0');
        }
        if most == 0 {
            return Some(text);
        }
        if text.len() <= most {
            text = format!("{}{text}", "0".repeat(most + 1 - text.len()));
        }
        text.insert(text.len() - most, '.');
        Some(text)
    }
}

// ---- floats as Python formats them ---------------------------------------------------------- //

/// `format(x, f".{p}g")`.
pub(crate) fn general_format(x: f64, p: usize) -> String {
    let p = p.max(1);
    if x == 0.0 {
        return if x.is_sign_negative() { "-0".to_owned() } else { "0".to_owned() };
    }
    let scientific = format!("{:.*e}", p - 1, x);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i64 = exponent.parse().unwrap_or(0);
    let strip = |text: &str| -> String {
        if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text.to_owned() }
    };
    if (-4..p as i64).contains(&exponent) {
        strip(&format!("{:.*}", usize::try_from(p as i64 - 1 - exponent).unwrap_or(0), x))
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", strip(mantissa), exponent.abs())
    }
}

/// `_general`: as the program shows a number in the format «General».
pub(crate) fn general(value: &Decimal) -> String {
    let number = value.to_f64();
    if number.is_finite() && number.abs() >= 1e15 {
        return general_format(number, 6).replace('.', ",");
    }
    let text = if number.abs() >= 1e-6 || number == 0.0 {
        let fixed = format!("{number:.10}");
        fixed.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        general_format(number, 4)
    };
    if text == "-0" || text.is_empty() { "0".to_owned() } else { text.replace('.', ",") }
}

// ---- the parts of a format --------------------------------------------------------------------- //

/// One of `"[^"]*"`, `\\.`, `_.`, `\*.`, `\[[^\]]*\]` at `i`: its length.
fn special(s: &[char], i: usize, star: bool) -> Option<usize> {
    match s[i] {
        '"' => s[i + 1..].iter().position(|&c| c == '"').map(|n| n + 2),
        '\\' | '_' => s.get(i + 1).filter(|&&c| c != '\n').map(|_| 2),
        '*' if star => s.get(i + 1).filter(|&&c| c != '\n').map(|_| 2),
        '[' => s[i + 1..].iter().position(|&c| c == ']').map(|n| n + 2),
        _ => None,
    }
}

/// `re.findall(r'"[^"]*"|\\.|_.|\*.|\[[^\]]*\]|.', section)`.
fn tokens(section: &str) -> Vec<String> {
    let s: Vec<char> = section.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if let Some(n) = special(&s, i, true) {
            out.push(s[i..i + n].iter().collect());
            i += n;
        } else {
            if s[i] != '\n' {
                out.push(s[i].to_string());
            }
            i += 1;
        }
    }
    out
}

/// The format without its quoted words, escapes, fillers and brackets.
fn bare(section: &str) -> String {
    let s: Vec<char> = section.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        match special(&s, i, true) {
            Some(n) => i += n,
            None => {
                out.push(s[i]);
                i += 1;
            }
        }
    }
    out
}

/// `_split_sections`: the parts between `;`, quotes and escapes kept whole.
pub(crate) fn sections(format: &str) -> Vec<String> {
    let s: Vec<char> = format.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let begin = i;
        loop {
            let unit = match s.get(i) {
                Some('"') => s[i + 1..].iter().position(|&c| c == '"').map(|n| n + 2),
                Some('\\') => s.get(i + 1).filter(|&&c| c != '\n').map(|_| 2),
                Some(';') | None => None,
                Some(_) => Some(1),
            };
            match unit {
                Some(n) => i += n,
                None => break,
            }
        }
        if i > begin {
            out.push(s[begin..i].iter().collect());
        } else {
            i += 1;
        }
    }
    if out.is_empty() { vec!["General".to_owned()] } else { out }
}

/// `_words`: what a format writes besides the digits.
pub(crate) fn words(section: &str) -> String {
    let mut out = String::new();
    for t in tokens(section) {
        let first = t.chars().next().unwrap_or(' ');
        if first == '"' {
            // t[1:-1]: nothing of a quote that is not closed
            if t.len() > 1 {
                out.push_str(&t[1..t.len() - 1]);
            }
        } else if first == '\\' {
            out.push_str(&t[1..]);
        } else if first == '[' {
            if let Some(rest) = t.strip_prefix("[$") {
                // re.sub(r"^\[\$([^-\]]*).*", r"\1", t): `.*` stops at a line feed
                let name: String = rest.chars().take_while(|&c| c != '-' && c != ']').collect();
                let after = &rest[name.len()..];
                out.push_str(&name);
                if let Some(feed) = after.find('\n') {
                    out.push_str(&after[feed..]);
                }
            }
        } else if first == '_' || first == '*' {
            if first == '_' {
                out.push(' ');
            }
        } else if !"0#?,.@".contains(t.as_str()) {
            out.push_str(&t);
        }
    }
    if trim(&out).is_empty() {
        return String::new();
    }
    let kept = out.trim_end_matches(is_space);
    let mut collapsed = String::new();
    let mut space = false;
    for c in kept.chars() {
        if is_space(c) {
            space = true;
        } else {
            if space {
                collapsed.push(' ');
            }
            space = false;
            collapsed.push(c);
        }
    }
    if space {
        collapsed.push(' ');
    }
    collapsed
}

/// `_outside`: the words before the first digit of a format and after its last.
fn outside(section: &str) -> (String, String) {
    let tokens = tokens(section);
    let digits: Vec<usize> = tokens.iter().enumerate().filter(|(_, t)| "0#?".contains(t.as_str())).map(|(i, _)| i).collect();
    let (Some(&first), Some(&last)) = (digits.first(), digits.last()) else { return (String::new(), String::new()) };
    (words(&tokens[..first].concat()), words(&tokens[last + 1..].concat()))
}

/// `re.sub(r"(?i)general|e[+-]0+", "", bare)`.
fn without_general(bare: &str) -> String {
    let s: Vec<char> = bare.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        let word: String = s[i..s.len().min(i + 7)].iter().collect::<String>().to_lowercase();
        if word == "general" {
            i += 7;
        } else if matches!(s[i], 'e' | 'E') && matches!(s.get(i + 1), Some('+' | '-')) && s.get(i + 2) == Some(&'0') {
            i += 2;
            while s.get(i) == Some(&'0') {
                i += 1;
            }
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

/// `re.sub(r"s+\.0+", "", bare)`.
fn without_fractions_of_seconds(bare: &str) -> String {
    let s: Vec<char> = bare.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < s.len() {
        if s[i] == 's' {
            let run = s[i..].iter().take_while(|&&c| c == 's').count();
            let at = i + run;
            if s.get(at) == Some(&'.') && s.get(at + 1) == Some(&'0') {
                i = at + 1;
                while s.get(i) == Some(&'0') {
                    i += 1;
                }
                continue;
            }
            out.extend(&s[i..at]);
            i = at;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

/// Whether a format writes a date or a time: a letter of one, and no digit.
fn is_date(bare: &str) -> bool {
    let letters = |c: char| {
        let lower: String = c.to_lowercase().collect();
        // with re.I: the long s, and the old forms of д and с, are the same letters
        matches!(lower.as_str(), "y" | "m" | "d" | "h" | "s" | "г" | "д" | "ч" | "с" | "ſ" | "\u{1c81}" | "\u{1c83}")
    };
    without_general(bare).chars().any(letters) && !without_fractions_of_seconds(bare).chars().any(|c| "0#?".contains(c))
}

/// `re.search(r"[#0?](?:[#0?, ]*[#0?])?(?:\.([#0?]*))?", bare)`: the place of the digits, and their decimals.
fn digits_of(bare: &str) -> Option<(String, String)> {
    let s: Vec<char> = bare.chars().collect();
    let first = s.iter().position(|c| "#0?".contains(*c))?;
    let run = s[first + 1..].iter().take_while(|c| "#0?, ".contains(**c)).count();
    let last = s[first + 1..first + 1 + run].iter().rposition(|c| "#0?".contains(*c)).map_or(first, |n| first + 1 + n);
    let mut end = last + 1;
    let mut decimals = String::new();
    if s.get(end) == Some(&'.') {
        let count = s[end + 1..].iter().take_while(|c| "#0?".contains(**c)).count();
        decimals = s[end + 1..end + 1 + count].iter().collect();
        end += 1 + count;
    }
    Some((s[first..end].iter().collect(), decimals))
}

/// `re.sub(r"(?<=\d)(?=(\d{3})+$)", " ", whole)`: thousands apart.
fn grouped(whole: &str) -> String {
    let s: Vec<char> = whole.chars().collect();
    let digit = |c: char| is_decimal(c);
    let tail = s.iter().rev().take_while(|&&c| digit(c)).count();
    let mut out = String::new();
    for (i, &c) in s.iter().enumerate() {
        let after = s.len() - i;
        if i > 0 && digit(s[i - 1]) && after <= tail && after.is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    out
}

/// `str.zfill`.
fn zfill(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count >= width {
        return text.to_owned();
    }
    let zeros = "0".repeat(width - count);
    match text.strip_prefix(['+', '-']) {
        Some(rest) => format!("{}{zeros}{rest}", &text[..1]),
        None => format!("{zeros}{text}"),
    }
}

/// A number the way the spreadsheet shows it, with a decimal comma: `format_number`.
///
/// # Errors
///
/// Where Python raises what nobody catches: more figures than a `Decimal` of 60 places, a date after the year 9999.
pub fn format_number(text: &str, format: &str, since_1904: bool) -> Result<String, String> {
    let Some(Parsed::Finite(value)) = Decimal::parse(text) else { return Ok(text.to_owned()) };
    if value.clone().absolute().at_least_ten_to(300) {
        return Ok(text.to_owned());
    }
    let sections = sections(format);
    let section = if value.is_negative() && sections.len() > 1 {
        &sections[1]
    } else if value.is_zero() && sections.len() > 2 {
        &sections[2]
    } else {
        &sections[0]
    };
    let own_sign = value.is_negative() && sections.len() > 1;
    let bare = bare(section);
    if matches!(section.to_lowercase().as_str(), "general" | "standard" | "" | "@") || bare.contains("General") {
        return Ok(general(&value));
    }
    if is_date(&bare) {
        return if !value.is_negative() && value.below(2_958_466) {
            super::date::date(value.to_f64(), section, since_1904)
        } else {
            Ok(general(&value))
        };
    }
    let Some((pattern, decimals)) = digits_of(&bare) else { return Ok(words(section)) };
    if bare.to_lowercase().contains("e+") || bare.contains('/') {
        return Ok(general(&value));
    }
    let mut value = value;
    if bare.contains('%') {
        value = value.hundred_times();
    }
    if own_sign {
        value = value.negated();
    }
    let least = decimals.chars().filter(|&c| c == '0' || c == '?').count();
    let most = decimals.chars().count();
    let number = if value.clone().absolute().at_least_ten_to(20) {
        general(&value.clone().absolute())
    } else {
        value.fixed(most).ok_or_else(|| "[<class 'decimal.InvalidOperation'>]".to_owned())?
    };
    let (whole, part) = number.split_once('.').map_or((number.as_str(), ""), |(w, p)| (w, p));
    let mut part = part.to_owned();
    while part.chars().count() > least && part.ends_with('0') {
        part.pop();
    }
    let spaced = {
        let p: Vec<char> = pattern.chars().collect();
        p.iter().enumerate().any(|(i, &c)| {
            c == '#' && {
                let spaces = p[i + 1..].iter().take_while(|&&c| is_space(c)).count();
                spaces > 0 && p.get(i + 1 + spaces) == Some(&'#')
            }
        })
    };
    let whole = if pattern.contains(',') || spaced { grouped(whole) } else { whole.to_owned() };
    let mut shown = if pattern.contains(',') {
        whole
    } else {
        let before = pattern.split('.').next().unwrap_or("");
        zfill(&whole, before.chars().filter(|c| !"#,? ".contains(*c)).count())
    };
    if !part.is_empty() {
        shown.push(',');
        shown.push_str(&part);
    }
    let negative = value.is_negative() && shown.chars().any(|c| !"0, ".contains(c));
    let (start, end) = outside(section);
    Ok(format!("{}{start}{shown}{end}", if negative { "-" } else { "" }).replace(' ', "\u{a0}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str, format: &str) -> String {
        format_number(text, format, false).unwrap_or_else(|e| e)
    }

    #[test]
    fn decimals_are_those_of_python() {
        let Some(Parsed::Finite(d)) = Decimal::parse(" 1_234.5650 ") else { panic!("a number") };
        assert_eq!(d.fixed(2).as_deref(), Some("1234.57"));
        assert_eq!(d.fixed(0).as_deref(), Some("1235"));
        assert_eq!(d.fixed(5).as_deref(), Some("1234.56500"));
        let Some(Parsed::Finite(small)) = Decimal::parse("0.004") else { panic!("a number") };
        assert_eq!((small.fixed(2).as_deref(), small.fixed(0).as_deref()), (Some("0.00"), Some("0")));
        assert_eq!(Decimal::parse("-inf"), Some(Parsed::Special));
        assert_eq!(Decimal::parse("1e"), None);
        assert_eq!(Decimal::parse("١٢"), Decimal::parse("12"));
    }

    #[test]
    fn floats_are_formatted_as_python_does() {
        assert_eq!(general_format(1.234_567e15, 6), "1.23457e+15");
        assert_eq!(general_format(1e15, 6), "1e+15");
        assert_eq!(general_format(1.5e-7, 4), "1.5e-07");
        assert_eq!(general_format(0.000_123_4, 4), "0.0001234");
        let general_of = |t: &str| match Decimal::parse(t) {
            Some(Parsed::Finite(d)) => general(&d),
            _ => String::new(),
        };
        assert_eq!(
            (general_of("3.14159"), general_of("-0"), general_of("1e16")),
            ("3,14159".to_owned(), "0".to_owned(), "1e+16".to_owned())
        );
        assert_eq!(general_of("0.1"), "0,1");
    }

    #[test]
    fn numbers_are_shown_as_a_spreadsheet_shows_them() {
        assert_eq!(shown("1234.5", "#,##0.00"), "1\u{202f}234,50");
        assert_eq!(shown("0.256", "0.0%"), "25,6%");
        assert_eq!(shown("-5", "0.00;(0.00)"), "(5,00)");
        assert_eq!(shown("1500", "#,##0 \"₽\""), "1\u{202f}500\u{a0}₽");
        assert_eq!(shown("1500", "[$€-407] #,##0"), "€1\u{202f}500");
        // as Python 3.14 shows them
        let more = [
            ("5", "0\"\"x", "5x"),
            ("5", "\"a", "a"),
            ("5", "0_", "5"),
            ("5", "[x0", "x5"),
            ("-3", "0;\"neg\"", "neg"),
            ("2", "0\\", "2"),
            ("12.5", "# ##0.0", "12,5"),
            ("1e20", "0.00", "1e+20"),
            ("123456789012345678901", "0", "1,23457e+20"),
            ("0.5", "?/?", "0,5"),
        ];
        for (value, format, want) in more {
            assert_eq!(shown(value, format), want, "{value} in {format}");
        }
        assert_eq!(shown("42", "General"), "42");
        assert_eq!(shown("7", "000"), "007");
        assert_eq!(shown("45000", "dd.mm.yyyy"), "15.03.2023");
        assert_eq!(shown("abc", "0.00"), "abc");
        assert_eq!(shown("0", "0;-0;\"нет\""), "нет");
    }

    #[test]
    fn sections_keep_quotes_and_escapes() {
        assert_eq!(sections(r#"0;"a;b";\;x"#), vec!["0", "\"a;b\"", r"\;x"]);
        assert_eq!(sections(""), vec!["General"]);
        assert_eq!(grouped("1234567"), "1\u{202f}234\u{202f}567");
        assert_eq!(words("  \"руб.\"  "), " руб.");
    }
}
