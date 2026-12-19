//! Tables as they are written in a text.

use crate::python_text::{is_decimal, is_space, strip};

/// The lines of a table of plain texts; numbers stand on the right.
pub(super) fn written(rows: &[Vec<String>]) -> Vec<String> {
    let width = rows.first().map_or(0, Vec::len);
    let rules: Vec<String> = (0..width).map(|column| rule(rows, column).to_owned()).collect();
    let mut out = Vec::new();
    if !has_header(rows) {
        out.push("<!-- table: noheader -->".to_owned());
    }
    for (n, row) in rows.iter().enumerate() {
        let cells: Vec<String> = row.iter().map(|text| cell(text)).collect();
        out.push(line(&cells));
        if n == 0 {
            out.push(line(&rules));
        }
    }
    out
}

fn line(cells: &[String]) -> String {
    format!("| {} |", cells.join(" | "))
}

fn cell(text: &str) -> String {
    let text = text.replace('\n', "<br>").replace('|', "\\|");
    match strip(&text) {
        "" => " ".to_owned(),
        text => text.to_owned(),
    }
}

/// What stands below the first row: where the texts of a column are.
fn rule(rows: &[Vec<String>], column: usize) -> &'static str {
    let numbers = rows.iter().filter(|row| row.get(column).is_some_and(|text| is_number(text))).count();
    if 2 * numbers > rows.len() { "--:" } else { "---" }
}

/// Whether the first row looks like names of columns.
fn has_header(rows: &[Vec<String>]) -> bool {
    let [first, _, _, ..] = rows else { return false };
    let names: Vec<&String> = first.iter().filter(|text| !strip(text).is_empty()).collect();
    names.len() > 1 && !names.iter().any(|text| is_number(text)) && names.len() as f64 >= 0.6 * first.len() as f64
}

/// `[-+−]?[\d\s]*\d([.,]\d+)?\s*[%₽$€]?`
fn is_number(text: &str) -> bool {
    let text = strip(text);
    let text = text.strip_prefix(['-', '+', '−']).unwrap_or(text);
    let text = text.strip_suffix(['%', '₽', '$', '€']).unwrap_or(text).trim_end_matches(is_space);
    let (whole, part) = match text.split_once(['.', ',']) {
        Some((whole, part)) => (whole, Some(part)),
        None => (text, None),
    };
    let figures = |text: &str| !text.is_empty() && text.chars().all(is_decimal);
    whole.ends_with(is_decimal) && whole.chars().all(|c| is_decimal(c) || is_space(c)) && part.is_none_or(figures)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        for text in ["1", " -1 000,5 % ", "−٣", "+ 5", "0.5₽", "1\u{202f}000", "7 $"] {
            assert!(is_number(text), "{text}");
        }
        for text in ["", "-", "%", "1.", ".5", "1.2.3", "1,5x", "--1", "5 %%", "²", "1 .5"] {
            assert!(!is_number(text), "{text}");
        }
    }

    #[test]
    fn headers() {
        let table =
            |rows: &[&[&str]]| rows.iter().map(|row| row.iter().map(|&t| t.to_owned()).collect()).collect::<Vec<Vec<String>>>();
        let other: &[&str] = &["1", "2", "3"];
        assert!(has_header(&table(&[&["a", "b", ""], other, other])));
        assert!(!has_header(&table(&[&["a", "", ""], other, other])));
        assert!(!has_header(&table(&[&["a", "b", "3"], other, other])));
        assert!(!has_header(&table(&[&["a", "b", "c"], other])));
        assert!(!has_header(&table(&[&["a", "b", "", ""], other, other])));
    }

    #[test]
    fn as_it_is_written() {
        let rows = [["a|b", ""], ["1", "x\ny"], ["2", "5"]].map(|row| row.map(str::to_owned).to_vec());
        assert_eq!(written(&rows), ["<!-- table: noheader -->", "| a\\|b |   |", "| --: | --- |", "| 1 | x<br>y |", "| 2 | 5 |"]);
    }
}
