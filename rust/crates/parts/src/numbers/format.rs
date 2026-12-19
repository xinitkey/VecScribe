//! A number in its format.

use std::error::Error;
use std::fmt;

use super::date::{self, DateSystem, LAST_DAY};
use super::decimal::Decimal;
use super::section::{Figures, Part, bare, is_figure, parts, parts_as_written, sections, words};

/// Zeros of the first number that is left as it is.
const TOO_LARGE: i64 = 300;
/// Zeros of the first number that is not written in full.
const TOO_LONG: i64 = 20;

/// Why a number cannot be shown in its format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormatNumberError {
    /// It would have more than 60 figures.
    Figures,
    /// The day is after the year 9999.
    Day,
}

impl FormatNumberError {
    /// The word the page finds its translation by.
    #[must_use]
    pub fn code(&self) -> &'static str {
        "sheet_unreadable"
    }
}

impl fmt::Display for FormatNumberError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Figures => "a number has too many figures for its format",
            Self::Day => "a day is after the year 9999",
        })
    }
}

impl Error for FormatNumberError {}

/// A number the way the spreadsheet shows it, with a decimal comma; what is no number stays as it is.
///
/// # Errors
///
/// [`FormatNumberError`] for more than 60 figures, or a day after the year 9999.
///
/// # Examples
///
/// ```
/// use vecscribe_parts::numbers::{DateSystem, format_number};
///
/// assert_eq!(format_number("-5.5", "0.00;(0.00)", DateSystem::From1900)?, "(5,50)");
/// assert_eq!(format_number("45000", "dd.mm.yyyy", DateSystem::From1900)?, "15.03.2023");
/// # Ok::<(), vecscribe_parts::numbers::FormatNumberError>(())
/// ```
pub fn format_number(text: &str, format: &str, system: DateSystem) -> Result<String, FormatNumberError> {
    let Some(value) = Decimal::parse(text).filter(|value| !value.reaches(TOO_LARGE)) else { return Ok(text.to_owned()) };
    let sections = sections(format);
    let own_sign = value.is_negative() && sections.len() > 1;
    let section = match sections[..] {
        [_, below, ..] if value.is_negative() => below,
        [_, _, nought, ..] if value.is_zero() => nought,
        [first, ..] => first,
        [] => "General",
    };
    let bare = bare(section);
    if matches!(section.to_lowercase().as_str(), "general" | "standard" | "" | "@") || bare.contains("General") {
        return Ok(general(&value));
    }
    if is_date(&bare) {
        return if value.is_within(LAST_DAY) {
            date::shown(&value, section, system).ok_or(FormatNumberError::Day)
        } else {
            Ok(general(&value))
        };
    }
    let Some(figures) = Figures::of(&bare) else { return Ok(words(&parts(section))) };
    if bare.to_lowercase().contains("e+") || bare.contains('/') {
        return Ok(general(&value));
    }
    let value = if bare.contains('%') { value.percent() } else { value };
    let value = if own_sign { value.negated() } else { value };
    let shown = in_figures(&value, &figures)?;
    let negative = value.is_negative() && shown.chars().any(|c| !matches!(c, '0' | ',' | ' '));
    let (start, end) = outside(section);
    let sign = if negative { "-" } else { "" };
    // it is never broken
    Ok(format!("{sign}{start}{shown}{end}").replace(' ', "\u{a0}"))
}

fn in_figures(value: &Decimal, figures: &Figures) -> Result<String, FormatNumberError> {
    let number = if value.reaches(TOO_LONG) {
        general(&value.clone().calculated()).trim_start_matches('-').to_owned()
    } else {
        value.plain(figures.part.chars().count()).ok_or(FormatNumberError::Figures)?
    };
    let (whole, part) = number.split_once('.').unwrap_or((&number, ""));
    let optional = part.len().saturating_sub(figures.least_part());
    let zeros = part.len() - part.trim_end_matches('0').len();
    let part = &part[..part.len() - zeros.min(optional)];
    let whole = if figures.is_grouped() { grouped(whole) } else { whole.to_owned() };
    let missing = figures.least_whole().saturating_sub(whole.chars().count());
    let comma = if part.is_empty() { "" } else { "," };
    Ok(format!("{}{whole}{comma}{part}", "0".repeat(missing)))
}

/// With thin spaces between the thousands.
fn grouped(whole: &str) -> String {
    let figures = whole.len() - whole.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    let (head, figures) = whole.split_at(whole.len() - figures);
    let mut out = head.to_owned();
    for (i, figure) in figures.chars().enumerate() {
        if i > 0 && (figures.len() - i) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(figure);
    }
    out
}

/// What stands before and after the figures: currency, %, words.
///
/// Python puts the parts together without the line feeds and reads them anew, so `_` and what stood behind a line feed
/// become one part.
fn outside(section: &str) -> (String, String) {
    let found = parts_as_written(section);
    let is_figure = |(part, _): &(Part<'_>, &str)| matches!(part, Part::Plain(c) if is_figure(*c));
    let first = found.iter().position(is_figure).unwrap_or(0);
    let last = found.iter().rposition(is_figure).map_or(0, |last| last + 1);
    let again = |found: &[(Part<'_>, &str)]| {
        let text: String = found.iter().filter(|(part, _)| *part != Part::Plain('\n')).map(|(_, written)| *written).collect();
        words(&parts(&text))
    };
    (again(&found[..first]), again(&found[last..]))
}

/// Whether there are letters of days and times, and no figures but those of seconds.
fn is_date(bare: &str) -> bool {
    let letter = |c: char| matches!(c, 'y' | 'm' | 'd' | 'h' | 's' | 'г' | 'д' | 'ч' | 'с' | 'ſ' | 'ᲁ' | 'ᲃ');
    let has_letter = without_general(bare).chars().any(|c| letter(c) || c.to_lowercase().all(letter));
    has_letter && !without_seconds(bare).contains(is_figure)
}

/// Without `General` and exponents (`E+00`).
fn without_general(bare: &str) -> String {
    let mut out = String::new();
    let mut rest = bare;
    while let Some(c) = rest.chars().next() {
        let general = rest.get(..7).is_some_and(|head| head.eq_ignore_ascii_case("general"));
        let exponent = rest.strip_prefix(['e', 'E']).and_then(|rest| rest.strip_prefix(['+', '-'])).map_or(0, zeros);
        if general {
            rest = &rest[7..];
        } else if exponent > 0 {
            rest = &rest[2 + exponent..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// Without seconds that have decimals (`ss.000`).
fn without_seconds(bare: &str) -> String {
    let mut out = String::new();
    let mut rest = bare;
    while let Some(c) = rest.chars().next() {
        let behind = rest.trim_start_matches('s');
        let decimals = behind.strip_prefix('.').map_or(0, zeros);
        if c == 's' && decimals > 0 {
            rest = &behind[1 + decimals..];
        } else {
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// How many zeros a text begins with.
fn zeros(text: &str) -> usize {
    text.len() - text.trim_start_matches('0').len()
}

/// The number as it is shown without a format.
fn general(value: &Decimal) -> String {
    let number = value.to_f64();
    if number.is_finite() && number.abs() >= 1e15 {
        return significant(number, 6).replace('.', ",");
    }
    let text = if number.abs() >= 1e-6 || number == 0.0 {
        format!("{number:.10}").trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        significant(number, 4)
    };
    if matches!(text.as_str(), "-0" | "") { "0".to_owned() } else { text.replace('.', ",") }
}

/// `%.6g` of Python: so many figures, an exponent where the number is very large or small.
fn significant(number: f64, figures: usize) -> String {
    let scientific = format!("{number:.*e}", figures - 1);
    let (digits, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let decimals = i32::try_from(figures).unwrap_or(i32::MAX) - 1 - exponent;
    let short = |text: &str| {
        if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text.to_owned() }
    };
    match usize::try_from(decimals) {
        Ok(decimals) if exponent >= -4 => short(&format!("{number:.decimals$}")),
        _ => {
            let sign = if exponent < 0 { '-' } else { '+' };
            format!("{}e{sign}{:02}", short(digits), exponent.abs())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str, format: &str) -> String {
        format_number(text, format, DateSystem::From1900).unwrap_or_else(|e| panic!("{text} {format}: {e}"))
    }

    #[test]
    fn what_is_no_number_stays() {
        for text in ["abc", "", "NaN", "Infinity", "1e400", " 1e300 ", "1e999999999999", "12 m"] {
            assert_eq!(shown(text, "0.00"), text);
        }
    }

    #[test]
    fn without_a_format() {
        for (text, as_shown) in [
            ("1234.5", "1234,5"),
            ("1e-7", "1e-07"),
            ("1.23456e-7", "1,235e-07"),
            ("-0", "0"),
            ("1e20", "1e+20"),
            ("123456789012345678", "1,23457e+17"),
            ("0.1", "0,1"),
            ("-1e-11", "-1e-11"),
            ("999999999999999", "999999999999999"),
            ("1e-400", "0"),
        ] {
            assert_eq!(shown(text, "General"), as_shown, "{text}");
            assert_eq!(shown(text, "0.0E+00"), as_shown, "{text}");
        }
    }

    #[test]
    fn sections_for_signs() {
        assert_eq!(shown("-5.5", "0.0;(0.0)"), "(5,5)");
        assert_eq!(shown("5.5", "0.0;(0.0)"), "5,5");
        assert_eq!(shown("0", "0;-0;нет"), "нет");
        assert_eq!(shown("-5", "0;;нет"), "нет");
        assert_eq!(shown("-5.5", "#,##0.00"), "-5,50");
        assert_eq!(shown("-0.001", "0.00"), "0,00");
        assert_eq!(shown("-0.001", "0.00\"м\""), "0,00м");
    }

    #[test]
    fn figures() {
        for (text, format, as_shown) in [
            ("1234567.891", "#,##0", "1\u{202f}234\u{202f}568"),
            ("1234567", "# ##0", "1\u{202f}234\u{202f}567"),
            ("123", "#,##0", "123"),
            ("7", "000", "007"),
            ("7", "0,000", "7"),
            ("1.5", "0.0##", "1,5"),
            ("1.23456", "0.0##", "1,235"),
            ("1", "0.##", "1"),
            ("1", "0.?", "1,0"),
            ("0.256", "0.0%", "25,6%"),
            ("12", "[$₽-419]#,##0", "₽12"),
            ("5", "0\" шт.\"", "5\u{a0}шт."),
            ("5", "\"№ \"0", "№5"),
            ("1e20", "0", "1e+20"),
            ("12345678901234567890123", "#,##0.0", "1,23457e+22"),
            ("-12345678901234567890123", "0", "-1,23457e+22"),
            ("1234567890123456789.1234567891", "0.0000000000", "1234567890123456789,1234567891"),
            ("5", "\"a \"x\\y ", "a xy"),
            ("5", "_\nİ.?[mm]", "5"),
            ("5", "г*\n[h]#", "гh]5"),
            ("5", "\"x\";\"y\"", "x"),
        ] {
            assert_eq!(shown(text, format), as_shown, "{text} {format}");
        }
    }

    #[test]
    fn small_numbers_have_no_exponent() {
        assert_eq!(shown("0", "0.0000000"), "0,0000000");
        assert_eq!(shown("0.0000001", "0.0000000"), "0,0000001");
        assert_eq!(shown("1e-10", "0.###########"), "0,0000000001");
    }

    #[test]
    fn dates_and_what_only_looks_like_one() {
        assert_eq!(shown("45000", "dd.mm.yyyy"), "15.03.2023");
        assert_eq!(shown("45000.5", "ss.00"), "00");
        assert_eq!(shown("-1", "dd.mm.yyyy"), "-1");
        assert_eq!(shown("2958466", "dd.mm.yyyy"), "2958466");
        assert_eq!(shown("5", "0 d"), "5\u{a0}d");
        assert_eq!(shown("5", "0 \"дней\""), "5\u{a0}дней");
    }

    #[test]
    fn what_cannot_be_shown() {
        let refused = |text: &str, format: &str| format_number(text, format, DateSystem::From1900).map_err(|e| (e, e.code()));
        assert_eq!(refused("1", &format!("0.{}", "0".repeat(60))), Err((FormatNumberError::Figures, "sheet_unreadable")));
        assert_eq!(refused("2958465.9999999", "yyyy"), Err((FormatNumberError::Day, "sheet_unreadable")));
    }

    #[test]
    fn rounded_as_python_rounds() {
        assert_eq!(format!("{:.1} {:.1} {:.0} {:.0}", 0.25, 0.75, 0.5, 2.5), "0.2 0.8 0 2");
        for (number, figures, text) in [
            (100_000.0, 6, "100000"),
            (1e6, 6, "1e+06"),
            (0.0001, 4, "0.0001"),
            (0.000_012_345, 4, "1.234e-05"),
            (9.999_99e-5, 4, "0.0001"),
            (1.5e300, 6, "1.5e+300"),
            (0.0, 4, "0"),
        ] {
            assert_eq!(significant(number, figures), text);
        }
    }
}
