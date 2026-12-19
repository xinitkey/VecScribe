//! Dates and times as a spreadsheet shows them: days since 30 December 1899, in the letters of a format.

use super::number::words;
use crate::chars::trim;

const MONTHS: [&str; 12] = ["янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];
const MONTHS_LONG: [&str; 12] =
    ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const DAYS: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

/// A moment as `datetime` keeps it.
struct Moment {
    year: i64,
    month: usize,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    /// Monday is 0.
    weekday: usize,
}

/// 30 December 1899 and some seconds after it; none past the year 9999, where `datetime` overflows.
fn moment(seconds: i64) -> Option<Moment> {
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // days since 1 March of the year 0, as in Howard Hinnant's `civil_from_days`
    let z = days - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z.rem_euclid(146_097);
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    if !(1..=9999).contains(&year) {
        return None;
    }
    Some(Moment {
        year,
        month: usize::try_from(month).ok()?,
        day,
        hour: rest / 3600,
        minute: rest / 60 % 60,
        second: rest % 60,
        weekday: usize::try_from((days - 25_569 + 3).rem_euclid(7)).ok()?,
    })
}

fn is_s(c: char) -> bool {
    matches!(c, 's' | 'S' | 'ſ')
}

fn same(c: char, letter: char) -> bool {
    c.eq_ignore_ascii_case(&letter)
}

/// `re.findall(r"\[h+\]|\[m+\]|\[s+\]|\"[^\"]*\"|\\.|_.|\[[^\]]*\]|am/pm|a/p|y+|m+|d+|h+|s+(?:\.0+)?|.", section, re.I)`
fn tokens(section: &str) -> Vec<String> {
    let s: Vec<char> = section.chars().collect();
    let run = |from: usize, letter: &dyn Fn(char) -> bool| s[from..].iter().take_while(|&&c| letter(c)).count();
    let bracket = |i: usize, letter: &dyn Fn(char) -> bool| {
        let n = run(i + 1, letter);
        (n > 0 && s.get(i + 1 + n) == Some(&']')).then_some(n + 2)
    };
    let word = |i: usize, w: &str| {
        let n = w.chars().count();
        (s.len() >= i + n && s[i..i + n].iter().zip(w.chars()).all(|(&c, l)| same(c, l))).then_some(n)
    };
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        let n = match c {
            '[' => bracket(i, &|c| same(c, 'h'))
                .or_else(|| bracket(i, &|c| same(c, 'm')))
                .or_else(|| bracket(i, &is_s))
                .or_else(|| s[i + 1..].iter().position(|&c| c == ']').map(|n| n + 2)),
            '"' => s[i + 1..].iter().position(|&c| c == '"').map(|n| n + 2),
            '\\' | '_' => s.get(i + 1).filter(|&&c| c != '\n').map(|_| 2),
            _ if same(c, 'a') => word(i, "am/pm").or_else(|| word(i, "a/p")),
            _ if is_s(c) => {
                let n = run(i, &is_s);
                let zeros = if s.get(i + n) == Some(&'.') { run(i + n + 1, &|c| c == '0') } else { 0 };
                Some(if zeros > 0 { n + 1 + zeros } else { n })
            }
            _ => ['y', 'm', 'd', 'h'].into_iter().find(|&l| same(c, l)).map(|l| run(i, &|c| same(c, l))),
        };
        match n {
            Some(n) => {
                out.push(s[i..i + n].iter().collect());
                i += n;
            }
            None => {
                if c != '\n' {
                    out.push(c.to_string());
                }
                i += 1;
            }
        }
    }
    out
}

/// `re.fullmatch(r"\[[letters]+\]", t)`.
fn in_brackets(t: &str, letters: &str) -> bool {
    t.strip_prefix('[')
        .and_then(|t| t.strip_suffix(']'))
        .is_some_and(|inner| !inner.is_empty() && inner.chars().all(|c| letters.contains(c)))
}

/// `_date`: a number of days in a format of dates and times.
///
/// # Errors
///
/// A moment past the year 9999, which `datetime` cannot keep.
pub(crate) fn date(days: f64, section: &str, since_1904: bool) -> Result<String, String> {
    let elapsed = (days * 86_400.0).round_ties_even() as i64;
    let days = if since_1904 {
        days + 1462.0
    } else if days < 60.0 {
        days + 1.0 // the 29 February 1900 that never was
    } else {
        days
    };
    let moment = moment((days * 86_400.0).round_ties_even() as i64).ok_or_else(|| "date value out of range".to_owned())?;
    let tokens = tokens(section);
    let letters: Vec<String> = tokens.iter().map(|t| t.to_lowercase()).collect();
    let mut out = String::new();
    let mut clock = false;
    for (i, t) in letters.iter().enumerate() {
        let size = t.chars().count();
        if in_brackets(t, "h") {
            out += &(elapsed.div_euclid(3600)).to_string();
            clock = true;
        } else if in_brackets(t, "ms") {
            out += &(if t.contains('m') { elapsed.div_euclid(60) } else { elapsed }).to_string();
            clock = true;
        } else if t.starts_with('h') {
            out += &format!("{:0size$}", moment.hour);
            clock = true;
        } else if t.starts_with('s') {
            out += &format!("{:02}", moment.second);
        } else if t.starts_with('m') && (clock || letters[i + 1..letters.len().min(i + 3)].iter().any(|x| x.starts_with('s'))) {
            out += &format!("{:02}", moment.minute);
            clock = false;
        } else if t.starts_with('m') {
            let month = moment.month - 1;
            out += &match size {
                1 => moment.month.to_string(),
                2 => format!("{:02}", moment.month),
                3 => MONTHS[month].to_owned(),
                _ => MONTHS_LONG[month].to_owned(),
            };
        } else if t.starts_with('y') {
            out += &if size < 3 { format!("{:02}", moment.year % 100) } else { moment.year.to_string() };
        } else if t.starts_with('d') {
            out += &match size {
                1 => moment.day.to_string(),
                2 => format!("{:02}", moment.day),
                _ => DAYS[moment.weekday].to_owned(),
            };
        } else if size > 1 {
            out += &words(&tokens[i]);
        } else if t != "@" && t != ";" {
            out += t;
        }
    }
    Ok(trim(&out).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(days: f64, format: &str) -> String {
        date(days, format, false).unwrap_or_else(|e| e)
    }

    #[test]
    fn dates_and_times_are_those_of_the_spreadsheet() {
        assert_eq!(shown(45_000.0, "dd.mm.yyyy"), "15.03.2023");
        assert_eq!(shown(45_000.5, "dd/mm/yy h:mm"), "15/03/23 12:00");
        assert_eq!(shown(0.75, "h:mm:ss"), "18:00:00");
        assert_eq!(shown(1.5, "[h]:mm"), "36:00");
        assert_eq!(shown(45_000.0, "d mmmm yyyy"), "15 марта 2023");
        assert_eq!(shown(45_000.0, "mmm.yy"), "мар.23");
        assert_eq!(shown(0.042_361_1, "mm:ss"), "01:00");
        assert_eq!(shown(45_000.0, "ddd, d MMM \"г.\""), "ср, 15 мар г.");
        assert_eq!(shown(59.0, "dd.mm.yyyy"), "28.02.1900");
        assert_eq!(shown(61.0, "dd.mm.yyyy"), "01.03.1900");
        assert_eq!(date(0.0, "dd.mm.yyyy", true).as_deref(), Ok("01.01.1904"));
        assert_eq!(shown(2_958_465.999_999_999, "yyyy"), "date value out of range");
    }

    #[test]
    fn letters_are_read_as_python_reads_them() {
        assert_eq!(tokens("[HH]:Mm:ss.00 AM/PM"), vec!["[HH]", ":", "Mm", ":", "ss.00", " ", "AM/PM"]);
        assert_eq!(tokens("[$-419]d\\.a/p_)\"x\n\""), vec!["[$-419]", "d", "\\.", "a/p", "_)", "\"x\n\""]);
    }
}
