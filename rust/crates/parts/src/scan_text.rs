//! What becomes of the lines that were recognised in a photo of a text.
//!
//! All recognisers give lines with their places; paragraphs and tables are put together here.

mod error;
mod mean;
mod pipe_table;
mod prose;
mod table;

use std::cmp::Ordering;

pub use error::ScanError;

use crate::python_text::strip;

/// More lines than any photo has; the time paragraphs take grows with their square.
pub const MAX_LINES: usize = 4000;

/// A recognised line or a piece of one, in pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// What was read.
    pub text: String,
    /// The left end.
    pub left: f64,
    /// The upper end.
    pub top: f64,
    /// The right end.
    pub right: f64,
    /// The lower end.
    pub bottom: f64,
}

impl Line {
    /// From its upper to its lower end.
    #[must_use]
    pub fn height(&self) -> f64 {
        self.bottom - self.top
    }

    /// Half way between its upper and its lower end.
    #[must_use]
    pub fn middle(&self) -> f64 {
        (self.top + self.bottom) / 2.0
    }

    fn width(&self) -> f64 {
        self.right - self.left
    }

    /// Whether its ends are numbers.
    fn is_somewhere(&self) -> bool {
        [self.left, self.top, self.right, self.bottom].iter().all(|v| v.is_finite())
    }
}

/// Plain text lines: centred and right-aligned ones marked as in notes, tables as pipe tables.
///
/// # Errors
///
/// [`ScanError`] without any line, or if the places of the lines cannot be those of a text.
///
/// # Examples
///
/// ```
/// use vecscribe_parts::scan_text::{Line, paragraphs};
///
/// let line = |text: &str, top: f64, right: f64| Line { text: text.to_owned(), left: 20.0, top, right, bottom: top + 20.0 };
/// let found = paragraphs(&[line("Опыт пока-", 0.0, 300.0), line("зал, что это верно.", 30.0, 290.0)])?;
/// assert_eq!(found, ["Опыт показал, что это верно."]);
/// # Ok::<(), vecscribe_parts::scan_text::ScanError>(())
/// ```
pub fn paragraphs(lines: &[Line]) -> Result<Vec<String>, ScanError> {
    if lines.len() > MAX_LINES {
        return Err(ScanError::Many);
    }
    if !lines.iter().all(Line::is_somewhere) {
        return Err(ScanError::Places);
    }
    let mut out = Vec::new();
    for part in parts(&rows(lines))? {
        if !out.is_empty() {
            out.push(String::new());
        }
        match part {
            Part::Table(texts) => out.extend(pipe_table::written(&texts)),
            Part::Prose(rows) => out.extend(prose::paragraphs(&rows.iter().map(|row| joined(row)).collect::<Vec<_>>())?),
        }
    }
    Ok(out)
}

/// Pieces that stand next to each other.
type Row<'a> = Vec<&'a Line>;

/// What follows each other on a page.
enum Part<'a> {
    Prose(Vec<Row<'a>>),
    Table(Vec<Vec<String>>),
}

fn rows(lines: &[Line]) -> Vec<Row<'_>> {
    let mut sorted: Vec<&Line> = lines.iter().collect();
    sorted.sort_by(|a, b| ordered(a.middle(), b.middle()));
    let beside = |line: &Line, piece: &&Line| {
        (line.middle() - piece.middle()).abs() < 0.7 * smaller(line.height(), piece.height())
            && (line.left >= piece.right || line.right <= piece.left)
    };
    let mut rows: Vec<Row<'_>> = Vec::new();
    for line in sorted {
        match rows.last_mut() {
            Some(last) if last.iter().all(|piece| beside(line, piece)) => last.push(line),
            _ => rows.push(vec![line]),
        }
    }
    for row in &mut rows {
        row.sort_by(|a, b| ordered(a.left, b.left));
    }
    rows
}

fn parts<'a>(rows: &[Row<'a>]) -> Result<Vec<Part<'a>>, ScanError> {
    let height = median(rows.iter().flatten().map(|piece| piece.height()).collect()).ok_or(ScanError::Empty)?;
    let parted: Vec<bool> =
        rows.iter().map(|row| row.len() > 1 && row.windows(2).all(|pair| pair[1].left - pair[0].right > 1.2 * height)).collect();
    let is_parted = |i: usize| parted.get(i).copied().unwrap_or(false);
    // a row of one piece may be the second line of a cell
    let continues =
        |i: usize| rows[i].len() == 1 && is_parted(i + 1) && rows[i][0].middle() - rows[i - 1][0].middle() < 1.35 * height;
    let mut out: Vec<Part<'a>> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let mut end = i;
        while end < rows.len() && (is_parted(end) || end > i && continues(end)) {
            end += 1;
        }
        let texts = if end - i >= 3 { table::texts(&rows[i..end], height)? } else { None };
        if let Some(texts) = texts {
            out.push(Part::Table(texts));
            i = end;
            continue;
        }
        if let Some(Part::Prose(before)) = out.last_mut() {
            before.push(rows[i].clone());
        } else {
            out.push(Part::Prose(vec![rows[i].clone()]));
        }
        i += 1;
    }
    Ok(out)
}

/// The pieces of a row as one line.
fn joined(row: &Row<'_>) -> Line {
    let texts: Vec<&str> = row.iter().map(|piece| strip(&piece.text)).collect();
    let most = |of: fn(&Line) -> f64| row.iter().map(|piece| of(piece)).fold(f64::NEG_INFINITY, f64::max);
    Line {
        text: texts.join(" "),
        left: row.first().map_or(0.0, |piece| piece.left),
        top: row.iter().map(|piece| piece.top).fold(f64::INFINITY, f64::min),
        right: most(|piece| piece.right),
        bottom: most(|piece| piece.bottom),
    }
}

/// `min` of Python.
fn smaller(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// By value; what is no number comes first or last.
fn ordered(a: f64, b: f64) -> Ordering {
    a.partial_cmp(&b).unwrap_or_else(|| a.total_cmp(&b))
}

/// `statistics.median`.
fn median(mut values: Vec<f64>) -> Option<f64> {
    let half = values.len() / 2;
    if values.is_empty() {
        return None;
    }
    let odd = values.len() % 2 == 1;
    let (below, &mut middle, _) = values.select_nth_unstable_by(half, |a, b| ordered(*a, *b));
    if odd {
        return Some(middle);
    }
    let before = below.iter().copied().max_by(|a, b| ordered(*a, *b))?;
    Some((before + middle) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rows of a page: the top, the left and the right end and the text; 20 pixels high.
    fn page(rows: &[(f64, f64, f64, &str)], skew: f64) -> Vec<Line> {
        let line = |&(top, left, right, text): &(f64, f64, f64, &str)| Line {
            text: text.to_owned(),
            left: left + skew * top,
            top,
            right: right + skew * top,
            bottom: top + 20.0,
        };
        rows.iter().map(line).collect()
    }

    const BODY: [(f64, f64, f64, &str); 5] = [
        (0.0, 140.0, 900.0, "Цель работы в том, чтобы измерить сопро-"),
        (30.0, 100.0, 900.0, "тивление проводника и сравнить его с"),
        (60.0, 100.0, 500.0, "табличным значением."),
        (90.0, 140.0, 900.0, "По наклону графика нашли сопротивление и"),
        (120.0, 100.0, 700.0, "сделали вывод."),
    ];

    fn of(rows: &[(f64, f64, f64, &str)], skew: f64) -> Vec<String> {
        paragraphs(&page(rows, skew)).expect("a page")
    }

    #[test]
    fn lines_become_paragraphs_on_slanted_sheets_too() {
        for skew in [0.0, 0.08, -0.15] {
            assert_eq!(
                of(&BODY, skew),
                [
                    "Цель работы в том, чтобы измерить сопротивление проводника и сравнить его с табличным значением.",
                    "По наклону графика нашли сопротивление и сделали вывод.",
                ],
                "{skew}"
            );
        }
    }

    #[test]
    fn alignment_is_kept() {
        let mut rows = vec![
            (0.0, 600.0, 900.0, "Заведующему кафедрой"),
            (30.0, 640.0, 900.0, "П. П. Петрову"),
            (120.0, 430.0, 570.0, "ОТЧЁТ"),
        ];
        rows.extend(BODY.map(|(top, left, right, text)| (top + 180.0, left, right, text)));
        let found = of(&rows, 0.08);
        assert_eq!(found[..5], ["-> Заведующему кафедрой ->", "-> П. П. Петрову ->", "", "-> ОТЧЁТ <-", ""]);
    }

    #[test]
    fn pieces_of_a_line_are_joined_in_order() {
        let mut rows = BODY.to_vec();
        rows.extend([(243.0, 500.0, 700.0, " подпись "), (240.0, 100.0, 200.0, "Дата")]);
        assert_eq!(of(&rows, 0.0).last().map(String::as_str), Some("Дата подпись"));
    }

    #[test]
    fn lists() {
        let rows = [
            (0.0, 100.0, 900.0, "Оборудование, которое понадобится для опыта:"),
            (30.0, 100.0, 500.0, "•  вольтметр"),
            (60.0, 100.0, 480.0, "\u{1f}— амперметр"),
            (90.0, 100.0, 420.0, "1. собрать цепь"),
        ];
        assert_eq!(of(&rows, 0.0)[1..], ["- вольтметр", "- амперметр", "1. собрать цепь"]);
    }

    #[test]
    fn columns_that_stand_apart_are_a_table() {
        let rows = [
            (0.0, 0.0, 60.0, "Опыт|"),
            (0.0, 300.0, 360.0, "Путь"),
            (40.0, 0.0, 20.0, "1"),
            (41.0, 300.0, 340.0, "0,5 %"),
            (80.0, 0.0, 20.0, "2"),
            (80.0, 300.0, 340.0, "−1 000"),
            (104.0, 300.0, 340.0, "000"),
            (130.0, 0.0, 20.0, "3"),
            (130.0, 300.0, 340.0, "нет"),
        ];
        assert_eq!(of(&rows, 0.0), ["| Опыт\\| | Путь |", "| --: | --- |", "| 1 | 0,5 % |", "| 2 | −1 000 000 |", "| 3 | нет |"]);
        // the middle of a row is the mean of its pieces: the last but one is a row of its own
        let apart = [
            (0.0, 0.0, 60.0, "Опыт"),
            (0.0, 300.0, 360.0, "Путь"),
            (40.0, 0.0, 20.0, "1"),
            (40.0, 300.0, 320.0, "2"),
            (70.0, 0.0, 20.0, "3"),
            (58.0, 300.0, 340.0, "4"),
            (93.0, 300.0, 340.0, "5"),
            (140.0, 0.0, 20.0, "6"),
            (140.0, 300.0, 320.0, "7"),
        ];
        assert_eq!(of(&apart, 0.0), ["| Опыт | Путь |", "| --: | --: |", "| 1 | 2 |", "| 3 | 4 |", "|   | 5 |", "| 6 | 7 |"]);
        // two rows are none
        assert_eq!(of(&rows[..4], 0.0), ["Опыт| Путь 1 0,5 %"]);
    }

    #[test]
    fn what_is_no_page() {
        assert_eq!(paragraphs(&[]).map_err(|e| e.code()), Err("text_none"));
        for bad in [f64::NAN, f64::INFINITY] {
            assert_eq!(paragraphs(&page(&[(bad, 0.0, 9.0, "a")], 0.0)).map_err(|e| e.code()), Err("text_failed"));
        }
        // without a width
        assert_eq!(paragraphs(&page(&[(0.0, 9.0, 9.0, "a")], 0.0)), Err(ScanError::Places));
        let many = page(&vec![(0.0, 0.0, 9.0, "a"); MAX_LINES + 1], 0.0);
        assert_eq!(paragraphs(&many), Err(ScanError::Many));
    }

    #[test]
    fn huge_places_do_no_harm() {
        let huge = [(1e308, -1e308, 1e308, "a"), (-1e308, 1e308, -1e308, "b"), (5e-324, 0.0, 1e308, "c"), (0.0, 0.0, 1.0, "d")];
        let _ = paragraphs(&page(&huge, 1.0));
        let _ = paragraphs(&page(&huge, -1e10));
    }

    #[test]
    fn many_lines_take_no_long_time() {
        let rows: Vec<_> = (0..MAX_LINES).map(|i| (i as f64 * 30.0, 100.0 + (i * 7 % 13) as f64, 900.0, "слово")).collect();
        assert!(!of(&rows, 0.01).is_empty());
    }

    #[test]
    fn medians() {
        assert_eq!(median(vec![]), None);
        assert_eq!(median(vec![3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(vec![4.0, 1.0, 2.0, 3.0]), Some(2.5));
        assert_eq!(median(vec![f64::NAN, 1.0, -0.0, 0.0, f64::NEG_INFINITY]), Some(0.0));
    }
}
