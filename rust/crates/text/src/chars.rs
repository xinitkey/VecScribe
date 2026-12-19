//! Characters, numbers and spaces as Python takes them.

use crate::unicode::{DECIMALS, DIGITS, LETTERS, NUMERIC};

fn run_of(table: &[(u32, u32)], c: char) -> Option<(u32, u32)> {
    let code = u32::from(c);
    let after = table.partition_point(|&(first, _)| first <= code);
    let run = *table.get(after.checked_sub(1)?)?;
    (code <= run.1).then_some(run)
}

/// `\s`, `str.isspace`, what `str.strip` takes away.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\x1c'..='\x1f').contains(&c)
}

/// `str.isalpha`.
pub(crate) fn is_letter(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_alphabetic() } else { run_of(LETTERS, c).is_some() }
}

/// `\d`.
pub(crate) fn is_decimal(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_digit() } else { run_of(DECIMALS, c).is_some() }
}

/// `str.isdigit`.
pub(crate) fn is_digit(c: char) -> bool {
    is_decimal(c) || (!c.is_ascii() && run_of(DIGITS, c).is_some())
}

/// `\w`.
pub(crate) fn is_word(c: char) -> bool {
    c == '_' || is_letter(c) || is_decimal(c) || (!c.is_ascii() && run_of(NUMERIC, c).is_some())
}

/// The value of a decimal figure of any script.
pub(crate) fn decimal_value(c: char) -> Option<u32> {
    if c.is_ascii() { c.to_digit(10) } else { run_of(DECIMALS, c).map(|(first, _)| (u32::from(c) - first) % 10) }
}

pub(crate) fn trim(text: &str) -> &str {
    text.trim_matches(is_space)
}

pub(crate) fn trim_start(text: &str) -> &str {
    text.trim_start_matches(is_space)
}

pub(crate) fn trim_end(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// `str.split()`.
pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_space).filter(|word| !word.is_empty())
}

/// The first characters of a text, at most as many as asked.
pub(crate) fn beginning(text: &str, most: usize) -> &str {
    text.char_indices().nth(most).map_or(text, |(end, _)| &text[..end])
}

/// What stands after as many characters of one kind as there are, at most `most`; and how many there were.
pub(crate) fn skip_upto(text: &str, most: usize, kind: impl Fn(char) -> bool) -> (usize, &str) {
    let mut rest = text.chars();
    let mut count = 0;
    while count < most {
        let mut ahead = rest.clone();
        if !ahead.next().is_some_and(&kind) {
            break;
        }
        rest = ahead;
        count += 1;
    }
    (count, rest.as_str())
}

/// `str.partition` without the sign: what stands before it and after it.
pub(crate) fn key_and_value(text: &str) -> Option<(&str, &str)> {
    text.split_once('=')
}

/// Letters of any script that Python takes for this small ASCII letter when it ignores the case.
fn same_letter(c: char, small: char) -> bool {
    match c {
        '\u{130}' | '\u{131}' => small == 'i',
        '\u{17f}' => small == 's',
        '\u{212a}' => small == 'k',
        _ => c.to_ascii_lowercase() == small,
    }
}

/// What stands after a word of small ASCII letters and signs, whatever its case.
pub(crate) fn after_word<'t>(text: &'t str, word: &str) -> Option<&'t str> {
    let mut rest = text.chars();
    word.chars().all(|small| rest.next().is_some_and(|c| same_letter(c, small))).then_some(rest.as_str())
}

/// `float()` of a text.
pub(crate) fn float(text: &str) -> Option<f64> {
    let mut plain = String::with_capacity(text.len());
    for c in text.chars() {
        plain.push(match decimal_value(c) {
            Some(value) => char::from_digit(value, 10)?,
            None if c.is_ascii() => c,
            None if is_space(c) => ' ',
            None => return None,
        });
    }
    let number = plain.trim_matches([' ', '\t', '\n', '\x0b', '\x0c', '\r']);
    let unsigned = number.strip_prefix(['+', '-']).unwrap_or(number);
    if ["inf", "infinity", "nan"].iter().any(|name| unsigned.eq_ignore_ascii_case(name)) {
        return number.parse().ok();
    }
    let digit_at = |at: Option<usize>| at.and_then(|at| unsigned.as_bytes().get(at)).is_some_and(u8::is_ascii_digit);
    let mut digits = String::with_capacity(number.len());
    for (at, c) in unsigned.char_indices() {
        match c {
            '0'..='9' | '.' | 'e' | 'E' | '+' | '-' => digits.push(c),
            '_' if digit_at(at.checked_sub(1)) && digit_at(Some(at + 1)) => {}
            _ => return None,
        }
    }
    if digits.starts_with(['+', '-']) {
        return None;
    }
    digits.parse().ok().map(|value: f64| if number.starts_with('-') { -value } else { value })
}

/// `%g`: six figures, no zeros at the end.
pub(crate) fn six_figures(value: f64) -> String {
    if !value.is_finite() {
        return if value.is_nan() {
            "nan".into()
        } else if value < 0.0 {
            "-inf".into()
        } else {
            "inf".into()
        };
    }
    let scientific = format!("{value:.5e}");
    let (figures, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..6).contains(&exponent) {
        let decimals = usize::try_from(5 - exponent).unwrap_or(0);
        return without_zeros(&format!("{value:.decimals$}")).to_owned();
    }
    let sign = if exponent < 0 { '-' } else { '+' };
    format!("{}e{sign}{:02}", without_zeros(figures), exponent.abs())
}

fn without_zeros(number: &str) -> &str {
    if number.contains('.') { number.trim_end_matches('0').trim_end_matches('.') } else { number }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spaces_of_python_are_spaces() {
        for c in "\t\n\x0b\x0c\r\x1c\x1d\x1e\x1f \u{85}\u{a0}\u{1680}\u{2003}\u{2028}\u{3000}".chars() {
            assert!(is_space(c), "{c:?}");
        }
        for c in ['\u{200b}', '\u{feff}', '\x1b', '\0'] {
            assert!(!is_space(c), "{c:?}");
        }
    }

    #[test]
    fn letters_and_figures_of_any_script() {
        assert!(is_letter('ж') && is_letter('ª') && !is_letter('\u{345}') && !is_letter('_'));
        assert!(is_decimal('٣') && !is_decimal('²') && is_digit('²') && !is_digit('½'));
        assert!(is_word('½') && is_word('_') && !is_word('\u{301}') && !is_word('-'));
        assert_eq!([decimal_value('７'), decimal_value('\u{1d7ff}'), decimal_value('x')], [Some(7), Some(9), None]);
    }

    #[test]
    fn numbers_are_read_as_by_float() {
        let read = ["5", " 5.5\t", "٣", "1_0", "5.", ".5", "1e5", "1e5_0", "-2", "+3", "\u{a0}5\u{85}", "５.５"];
        let want = [5.0, 5.5, 3.0, 10.0, 5.0, 0.5, 1e5, 1e50, -2.0, 3.0, 5.0, 5.5];
        assert_eq!(read.map(float), want.map(Some));
        for bad in [
            "", "+", ".", "_1", "1_", "1__0", "1_.5", "1._5", "1e", "1e_5", "--5", "+-5", "0x10", "1²", "\x1c5", "5\x1f ",
            "\x1c５",
        ] {
            assert_eq!(float(bad), None, "{bad:?}");
        }
        assert_eq!(float("-Infinity"), Some(f64::NEG_INFINITY));
        assert!(float("nan").is_some_and(f64::is_nan));
    }

    #[test]
    fn six_figures_as_g_writes_them() {
        let written = [
            (60.0, "60"),
            (12.5, "12.5"),
            (0.1, "0.1"),
            (1000.0, "1000"),
            (123456.7, "123457"),
            (1234567.0, "1.23457e+06"),
            (0.00001234, "1.234e-05"),
            (0.0001, "0.0001"),
            (999999.5, "1e+06"),
            (0.0, "0"),
            (-0.5, "-0.5"),
            (1e100, "1e+100"),
        ];
        for (value, text) in written {
            assert_eq!(six_figures(value), text);
        }
    }

    #[test]
    fn the_case_is_ignored_as_by_python() {
        assert_eq!(after_word("AlİGN = x", "align"), Some(" = x"));
        assert_eq!(after_word("paGeBREA\u{212a}", "pagebreak"), Some(""));
        assert_eq!(after_word("alig", "align"), None);
    }
}
