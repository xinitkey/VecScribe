//! Days and times, which spreadsheets count in days.

use super::decimal::Decimal;
use super::section::{Part, parts, words};
use crate::python_text::strip;

/// The first number that is no day any more: the year 10000.
pub(super) const LAST_DAY: u32 = 2_958_466;
/// 1462 days lie between the two beginnings.
const FROM_1904: f64 = 1462.0;
const SECONDS: i64 = 86_400;

const MONTHS: [&str; 12] = ["янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];
const MONTHS_LONG: [&str; 12] =
    ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
const DAYS: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];

/// The day a spreadsheet counts from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DateSystem {
    /// 1900, with the 29 February it never had.
    #[default]
    From1900,
    /// 1904, as on old Macs.
    From1904,
}

/// A day and the time of day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Moment {
    year: i64,
    month: usize,
    day: i64,
    weekday: usize,
    hour: i64,
    minute: i64,
    second: i64,
}

impl Moment {
    /// So many seconds after the 30 December 1899; nothing after the year 9999.
    fn after(seconds: i64) -> Option<Self> {
        let (days, time) = (seconds.div_euclid(SECONDS), seconds.rem_euclid(SECONDS));
        // years that begin in March, in cycles of 400 years that begin with a year divisible by 400
        let since = days + 693_899;
        let (cycle, in_cycle) = (since.div_euclid(146_097), since.rem_euclid(146_097));
        let year_of_cycle = (in_cycle - in_cycle / 1460 + in_cycle / 36_524 - in_cycle / 146_096) / 365;
        let in_year = in_cycle - (365 * year_of_cycle + year_of_cycle / 4 - year_of_cycle / 100);
        let from_march = (5 * in_year + 2) / 153;
        let day = in_year - (153 * from_march + 2) / 5 + 1;
        let month = if from_march < 10 { from_march + 3 } else { from_march - 9 };
        let year = year_of_cycle + 400 * cycle + i64::from(month < 3);
        (year <= 9999).then_some(Self {
            year,
            month: usize::try_from(month).ok()?,
            day,
            // the 30 December 1899 was a Saturday
            weekday: usize::try_from((days + 5).rem_euclid(7)).ok()?,
            hour: time / 3600,
            minute: time / 60 % 60,
            second: time % 60,
        })
    }
}

/// A part of a section as a date has them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Word<'a> {
    /// `[h]`: the hours since the beginning.
    AllHours,
    AllMinutes,
    AllSeconds,
    Years(usize),
    /// Months or minutes.
    Months(usize),
    Days(usize),
    Hours(usize),
    Seconds,
    /// Words, in quotes or not.
    Part(&'a str),
    /// A single character.
    Sign(char),
}

/// The value as a date or a time; nothing after the year 9999.
pub(super) fn shown(value: &Decimal, section: &str, system: DateSystem) -> Option<String> {
    let days = value.to_f64();
    let elapsed = seconds(days);
    let days = match system {
        DateSystem::From1904 => days + FROM_1904,
        DateSystem::From1900 if days < 60.0 => days + 1.0,
        DateSystem::From1900 => days,
    };
    let moment = Moment::after(seconds(days))?;
    let found = read(section);
    let mut out = String::new();
    let mut clock = false;
    for (i, word) in found.iter().enumerate() {
        let before_seconds = || found.iter().skip(i + 1).take(2).any(|next| *next == Word::Seconds);
        match *word {
            Word::AllHours => {
                out.push_str(&(elapsed / 3600).to_string());
                clock = true;
            }
            Word::AllMinutes => {
                out.push_str(&(elapsed / 60).to_string());
                clock = true;
            }
            Word::AllSeconds => {
                out.push_str(&elapsed.to_string());
                clock = true;
            }
            Word::Hours(width) => {
                out.push_str(&format!("{:0width$}", moment.hour));
                clock = true;
            }
            Word::Seconds => out.push_str(&format!("{:02}", moment.second)),
            Word::Months(_) if clock || before_seconds() => {
                out.push_str(&format!("{:02}", moment.minute));
                clock = false;
            }
            Word::Months(1) => out.push_str(&moment.month.to_string()),
            Word::Months(2) => out.push_str(&format!("{:02}", moment.month)),
            Word::Months(3) => out.push_str(MONTHS[moment.month - 1]),
            Word::Months(_) => out.push_str(MONTHS_LONG[moment.month - 1]),
            Word::Years(..3) => out.push_str(&format!("{:02}", moment.year % 100)),
            Word::Years(_) => out.push_str(&moment.year.to_string()),
            Word::Days(1) => out.push_str(&moment.day.to_string()),
            Word::Days(2) => out.push_str(&format!("{:02}", moment.day)),
            Word::Days(_) => out.push_str(DAYS[moment.weekday]),
            Word::Part(text) => out.push_str(&words(&parts(text))),
            Word::Sign('@' | ';') => {}
            Word::Sign(c) => out.extend(c.to_lowercase()),
        }
    }
    Some(strip(&out).to_owned())
}

/// Days in seconds, halves to the even one.
fn seconds(days: f64) -> i64 {
    (days * 86_400.0).round_ties_even() as i64
}

fn read(section: &str) -> Vec<Word<'_>> {
    let mut out = Vec::new();
    let mut rest = section;
    while let Some(first) = rest.chars().next() {
        let (word, length) = next(rest, first);
        rest = &rest[length..];
        out.extend(word);
    }
    out
}

/// The word that begins here, and its length.
fn next(text: &str, first: char) -> (Option<Word<'_>>, usize) {
    if let Some((Part::Quoted(_) | Part::Escaped(_) | Part::Gap | Part::Bracket(_), rest)) = Part::first(text) {
        let length = text.len() - rest.len();
        let part = &text[..length];
        return (Some(elapsed(part).unwrap_or(Word::Part(part))), length);
    }
    for half in ["am/pm", "a/p"] {
        if text.get(..half.len()).is_some_and(|head| head.eq_ignore_ascii_case(half)) {
            return (Some(Word::Part(&text[..half.len()])), half.len());
        }
    }
    let run = |letter: char| text.chars().take_while(|c| c.eq_ignore_ascii_case(&letter)).count();
    match first.to_ascii_lowercase() {
        'y' => (Some(Word::Years(run('y'))), run('y')),
        'm' => (Some(Word::Months(run('m'))), run('m')),
        'd' => (Some(Word::Days(run('d'))), run('d')),
        'h' => (Some(Word::Hours(run('h'))), run('h')),
        // to Python ſ is an s, but does not begin like one
        's' | 'ſ' => {
            let length = run_of_seconds(text);
            let word = match first {
                'ſ' if length == 'ſ'.len_utf8() => Word::Sign('ſ'),
                'ſ' => Word::Part(&text[..length]),
                _ => Word::Seconds,
            };
            (Some(word), length)
        }
        '\n' => (None, 1),
        // letters that become two when they are small are taken as they are
        _ if first.to_lowercase().count() > 1 => (Some(Word::Part(&text[..first.len_utf8()])), first.len_utf8()),
        _ => (Some(Word::Sign(first)), first.len_utf8()),
    }
}

/// The length of seconds with their decimals.
fn run_of_seconds(text: &str) -> usize {
    let length = text.find(|c: char| !matches!(c, 's' | 'S' | 'ſ')).unwrap_or(text.len());
    let zeros = text[length..].strip_prefix('.').map_or(0, |rest| rest.len() - rest.trim_start_matches('0').len());
    if zeros > 0 { length + 1 + zeros } else { length }
}

/// `[h]`, `[mm]`, `[s]`: time that has gone by.
fn elapsed(part: &str) -> Option<Word<'_>> {
    let inside = part.strip_prefix('[')?.strip_suffix(']')?;
    let of = |letter: char| !inside.is_empty() && inside.chars().all(|c| c.eq_ignore_ascii_case(&letter));
    if of('h') {
        Some(Word::AllHours)
    } else if of('m') {
        Some(Word::AllMinutes)
    } else if of('s') {
        Some(Word::AllSeconds)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(value: &str, section: &str) -> String {
        let value = Decimal::parse(value).expect("a number");
        shown(&value, section, DateSystem::From1900).expect("a day before the year 10000")
    }

    #[test]
    fn days() {
        assert_eq!(at("45000", "dd.mm.yyyy ddd"), "15.03.2023 ср");
        assert_eq!(at("45000", "d mmmm yyyy\" г.\""), "15 марта 2023 г.");
        assert_eq!(at("45000", "mmm.yy"), "мар.23");
        assert_eq!(at("1", "d.m.yyyy"), "1.1.1900");
        assert_eq!(at("59", "d.m.yyyy"), "28.2.1900");
        assert_eq!(at("60", "d.m.yyyy"), "28.2.1900");
        assert_eq!(at("61", "d.m.yyyy"), "1.3.1900");
        assert_eq!(at("43890", "d.m.yyyy ddd"), "29.2.2020 сб");
        assert_eq!(at("2958465", "d.m.yyyy"), "31.12.9999");
        let value = Decimal::parse("0").expect("a number");
        assert_eq!(shown(&value, "d.m.yyyy", DateSystem::From1904).as_deref(), Some("1.1.1904"));
    }

    #[test]
    fn times() {
        assert_eq!(at("0.75", "h:mm:ss"), "18:00:00");
        assert_eq!(at("0.0423611", "mm:ss"), "01:00");
        assert_eq!(at("1.5", "[h]:mm"), "36:00");
        assert_eq!(at("1.5", "[mm]"), "2160");
        assert_eq!(at("1.5", "[ss].0"), "129600.0");
        assert_eq!(at("0.5", "hh:mm AM/PM"), "12:00 AM/PM");
        assert_eq!(at("0.99999999", "d hh:mm:ss.00"), "1 00:00:00");
    }

    #[test]
    fn minutes_stand_beside_hours_or_seconds() {
        assert_eq!(at("45000.5208333333", "hh mm mm"), "12 30 03");
        assert_eq!(at("45000.5208333333", "m \"x\" s"), "3 x 00");
        assert_eq!(at("45000.5208333333", "m:s"), "30:00");
        assert_eq!(at("45000.5208333333", "h:mmmm"), "12:30");
    }

    #[test]
    fn after_the_last_day() {
        let value = Decimal::parse("2958465.9999999").expect("a number");
        assert_eq!(shown(&value, "yyyy", DateSystem::From1900), None);
        let value = Decimal::parse("2958465").expect("a number");
        assert_eq!(shown(&value, "yyyy", DateSystem::From1904), None);
    }

    #[test]
    fn letters_that_mean_nothing() {
        assert_eq!(at("45000", "ГГ@;ſ\n"), "ггſ");
        assert_eq!(at("45000", "ſs.00 sſ.0"), "ſs 00");
    }
}
