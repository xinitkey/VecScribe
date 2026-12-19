//! Rows that are the lines of paragraphs.

use super::error::ScanError;
use super::{Line, median};
use crate::python_text::{is_decimal, is_space, single_spaced, strip};

/// A margin as x = a + b * y: a sheet photographed askew has slanted ones.
#[derive(Clone, Copy, Debug)]
struct Margin {
    a: f64,
    b: f64,
}

impl Margin {
    /// From the median of slopes, so that single lines that do not reach it do not matter.
    fn of(points: &[(f64, f64)]) -> Option<Self> {
        let pairs = points.iter().enumerate().flat_map(|(i, from)| points[i + 1..].iter().map(move |to| (from, to)));
        let slopes = pairs.filter(|(from, to)| from.1 != to.1).map(|(from, to)| (to.0 - from.0) / (to.1 - from.1));
        let b = median(slopes.collect()).unwrap_or(0.0);
        let a = median(points.iter().map(|(x, y)| x - b * y).collect())?;
        Some(Self { a, b })
    }

    fn at(self, y: f64) -> f64 {
        self.a + self.b * y
    }
}

/// How a line stands between the margins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Alignment {
    Left,
    Center,
    Right,
}

impl Alignment {
    fn of(indent: f64, tail: f64, width: f64, height: f64) -> Self {
        if indent > 0.3 * width && tail < 0.12 * width && indent > 3.0 * tail {
            return Self::Right;
        }
        let near = 0.15 * width;
        let near = if height > near { height } else { near };
        if indent > 0.12 * width && tail > 0.12 * width && (indent - tail).abs() < near {
            return Self::Center;
        }
        Self::Left
    }

    fn marked(self, text: String) -> String {
        match self {
            Self::Left => text,
            Self::Center => format!("-> {text} <-"),
            Self::Right => format!("-> {text} ->"),
        }
    }
}

/// The line before: its middle, how it stands, and the room that is left at its end.
struct Before {
    middle: f64,
    alignment: Alignment,
    tail: f64,
}

/// The paragraphs of rows, blank lines between those that are far apart.
pub(super) fn paragraphs(rows: &[Line]) -> Result<Vec<String>, ScanError> {
    let widest = rows.iter().map(Line::width).fold(f64::NEG_INFINITY, f64::max);
    let mut body: Vec<&Line> = rows.iter().filter(|row| row.width() > 0.75 * widest).collect();
    if body.is_empty() {
        body = rows.iter().collect();
    }
    let ends = |rows: &[&Line]| -> Vec<(f64, f64)> { rows.iter().map(|row| (row.right, row.middle())).collect() };
    let starts: Vec<(f64, f64)> = body.iter().map(|row| (row.left, row.middle())).collect();
    let left = Margin::of(&starts).ok_or(ScanError::Empty)?;
    let right = Margin::of(&ends(&body)).ok_or(ScanError::Empty)?;
    // the edge may be ragged
    let full: Vec<&Line> = body.into_iter().filter(|row| row.right > right.at(row.middle()) - 0.02 * widest).collect();
    let right = Margin::of(&ends(&full)).ok_or(ScanError::Places)?;
    let height = median(rows.iter().map(Line::height).collect()).ok_or(ScanError::Empty)?;
    let gaps = rows.windows(2).map(|pair| pair[1].middle() - pair[0].middle()).collect();
    let pitch = median(gaps).unwrap_or(height);
    let mut out: Vec<String> = Vec::new();
    let mut previous: Option<Before> = None;
    for row in rows {
        let middle = row.middle();
        let width = right.at(middle) - left.at(middle);
        let (indent, tail) = (row.left - left.at(middle), right.at(middle) - row.right);
        let alignment = Alignment::of(indent, tail, width, height);
        let far = previous.as_ref().is_some_and(|before| middle - before.middle > 1.6 * pitch);
        let goes_on = previous.as_ref().is_some_and(|before| before.alignment == alignment && within(before.tail, 0.15 * width));
        let edge = if 0.02 * width > 0.9 * height { 0.02 * width } else { 0.9 * height };
        let begins = !goes_on || far || alignment != Alignment::Left || indent > edge || is_item(&row.text);
        let text = without_bullet(strip(&single_spaced(&row.text)));
        match out.last_mut() {
            Some(last) if !begins => *last = continued(last, &text),
            _ => {
                if far {
                    out.push(String::new());
                }
                out.push(alignment.marked(text));
            }
        }
        previous = Some(Before { middle, alignment, tail });
    }
    Ok(out)
}

/// Not above a limit; what is no number is not above it, either.
fn within(value: f64, limit: f64) -> bool {
    value.partial_cmp(&limit) != Some(std::cmp::Ordering::Greater)
}

/// What follows the mark of a list item, if a text begins with one and something follows.
fn behind_bullet(text: &str) -> Option<&str> {
    const BULLETS: [char; 11] = ['•', '▪', '◦', '‣', '●', '○', '■', '–', '—', '*', '-'];
    let behind = text.trim_start_matches(is_space).strip_prefix(BULLETS)?;
    let item = behind.trim_start_matches(is_space);
    (item.len() < behind.len() && !item.is_empty()).then_some(item)
}

fn without_bullet(text: &str) -> String {
    behind_bullet(text).map_or_else(|| text.to_owned(), |item| format!("- {item}"))
}

/// Whether a text begins like an item of a list.
fn is_item(text: &str) -> bool {
    behind_bullet(text).is_some() || is_numbered(text)
}

/// `^\s*\d{1,3}[.)]\s`
fn is_numbered(text: &str) -> bool {
    let text = text.trim_start_matches(is_space);
    let behind = text.trim_start_matches(is_decimal);
    let figures = text[..text.len() - behind.len()].chars().count();
    let mut chars = behind.chars();
    (1..=3).contains(&figures) && matches!(chars.next(), Some('.' | ')')) && chars.next().is_some_and(is_space)
}

/// The text with a line behind it; a word that was parted becomes whole.
fn continued(text: &str, line: &str) -> String {
    let small = |c: char| matches!(c, 'а'..='я' | 'ё' | 'a'..='z');
    match text.strip_suffix(['-', '\u{ad}']) {
        Some(head) if head.ends_with(small) && line.starts_with(small) => format!("{head}{line}"),
        _ => format!("{text} {line}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items() {
        for text in [" • a", "-\u{a0}a", "— a", "1. a", " 999)\tа", "٣. a"] {
            assert!(is_item(text), "{text}");
        }
        for text in ["•a", "- ", "a", "1.a", "1000. a", "1 . a", "1.", "", "-"] {
            assert!(!is_item(text), "{text}");
        }
        assert_eq!(without_bullet("◦  a - b"), "- a - b");
    }

    #[test]
    fn words_are_put_together() {
        assert_eq!(continued("сопро-", "тивление"), "сопротивление");
        assert_eq!(continued("co\u{ad}", "re"), "core");
        assert_eq!(continued("её-", "ж"), "еёж");
        assert_eq!(continued("1-", "2"), "1- 2");
        assert_eq!(continued("из-", "За"), "из- За");
        assert_eq!(continued("слово", "слово"), "слово слово");
        assert_eq!(continued("", "слово"), " слово");
    }

    #[test]
    fn alignment() {
        assert_eq!(Alignment::of(0.0, 0.0, 800.0, 20.0), Alignment::Left);
        assert_eq!(Alignment::of(300.0, 0.0, 800.0, 20.0), Alignment::Right);
        assert_eq!(Alignment::of(300.0, 280.0, 800.0, 20.0), Alignment::Center);
        assert_eq!(Alignment::of(300.0, 100.0, 800.0, 20.0), Alignment::Left);
        assert_eq!(Alignment::of(250.0, 90.0, 800.0, 20.0), Alignment::Left);
        assert_eq!(Alignment::of(100.0, 100.0, 800.0, 20.0), Alignment::Center);
        assert_eq!(Alignment::of(90.0, 90.0, 800.0, 20.0), Alignment::Left);
    }
}
