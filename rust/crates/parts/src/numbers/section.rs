//! The parts of a number format.

use crate::python_text::{is_space, single_spaced, strip_end};

/// A part of a section: signs that are quoted or stand for something, or a single character.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part<'a> {
    /// `"words"`, without the quotes.
    Quoted(&'a str),
    /// `\x`: the character itself.
    Escaped(char),
    /// `_x`: a gap as wide as the character.
    Gap,
    /// `*x`: the character fills the cell.
    Filling,
    /// `[...]`: a colour, a condition, a currency; without the brackets.
    Bracket(&'a str),
    Plain(char),
}

impl<'a> Part<'a> {
    /// What begins the text, and the rest of it.
    pub(super) fn first(text: &'a str) -> Option<(Self, &'a str)> {
        let mut chars = text.chars();
        let first = chars.next()?;
        let after = chars.as_str();
        let mut behind = after.chars();
        let second = behind.next().filter(|&c| c != '\n');
        let found = match (first, second) {
            ('"', _) => after.split_once('"').map(|(words, rest)| (Self::Quoted(words), rest)),
            ('[', _) => after.split_once(']').map(|(inside, rest)| (Self::Bracket(inside), rest)),
            ('\\', Some(c)) => Some((Self::Escaped(c), behind.as_str())),
            ('_', Some(_)) => Some((Self::Gap, behind.as_str())),
            ('*', Some(_)) => Some((Self::Filling, behind.as_str())),
            _ => None,
        };
        Some(found.unwrap_or((Self::Plain(first), after)))
    }
}

/// The parts of a section, one after the other.
pub(super) fn parts(section: &str) -> Vec<Part<'_>> {
    parts_as_written(section).into_iter().map(|(part, _)| part).collect()
}

/// The parts of a section with the text of each.
pub(super) fn parts_as_written(section: &str) -> Vec<(Part<'_>, &str)> {
    let mut rest = section;
    std::iter::from_fn(|| {
        let (part, behind) = Part::first(rest)?;
        let written = &rest[..rest.len() - behind.len()];
        rest = behind;
        Some((part, written))
    })
    .collect()
}

/// The sections of a format, for numbers above, below and at nought.
pub(super) fn sections(format: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut start, mut rest) = (format, format);
    loop {
        let taken = start.len() - rest.len();
        let step = match rest.chars().next() {
            Some('"') => rest[1..].find('"').map(|at| at + 2),
            Some('\\') => rest[1..].chars().next().filter(|&c| c != '\n').map(|c| 1 + c.len_utf8()),
            Some(';') | None => None,
            Some(c) => Some(c.len_utf8()),
        };
        if let Some(step) = step {
            rest = &rest[step..];
            continue;
        }
        if taken > 0 {
            out.push(&start[..taken]);
        }
        // what parts the sections: a semicolon, or a quote or a backslash with nothing to belong to
        let mut chars = rest.chars();
        if chars.next().is_none() {
            return if out.is_empty() { vec!["General"] } else { out };
        }
        rest = chars.as_str();
        start = rest;
    }
}

/// The section without words, gaps and conditions.
pub(super) fn bare(section: &str) -> String {
    parts(section).into_iter().filter_map(|part| if let Part::Plain(c) = part { Some(c) } else { None }).collect()
}

/// The words of parts of a section.
pub(super) fn words(parts: &[Part<'_>]) -> String {
    let mut out = String::new();
    for part in parts {
        match part {
            Part::Quoted(words) => out.push_str(words),
            Part::Escaped(c) => out.push(*c),
            // a sign without what belongs to it counts as if it had it
            Part::Gap | Part::Plain('_') => out.push(' '),
            Part::Filling | Part::Plain('0' | '#' | '?' | ',' | '.' | '@' | '\n' | '*' | '"' | '\\' | '[') => {}
            Part::Bracket(inside) => out.push_str(&currency(inside)),
            Part::Plain(c) => out.push(*c),
        }
    }
    if out.chars().all(is_space) { String::new() } else { single_spaced(strip_end(&out)) }
}

/// `$₽-419` is ₽.
fn currency(inside: &str) -> String {
    let Some(inside) = inside.strip_prefix('$') else { return String::new() };
    let name = inside.split('-').next().unwrap_or_default();
    // Python cuts off no more than the line
    match inside[name.len()..].find('\n') {
        Some(at) => format!("{name}{}]", &inside[name.len() + at..]),
        None => name.to_owned(),
    }
}

/// Whether a part stands for a figure.
pub(super) fn is_figure(c: char) -> bool {
    matches!(c, '0' | '#' | '?')
}

/// What the figures of a format look like.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Figures {
    /// Before the point, with the commas and spaces between them.
    pub(super) whole: String,
    /// Behind the point.
    pub(super) part: String,
}

impl Figures {
    pub(super) fn of(bare: &str) -> Option<Self> {
        let start = bare.find(is_figure)?;
        let run = &bare[start..];
        let length = run.find(|c| !is_figure(c) && !matches!(c, ',' | ' ')).unwrap_or(run.len());
        let whole = run[..length].trim_end_matches([',', ' ']);
        let part = run[whole.len()..].strip_prefix('.').unwrap_or_default();
        let part = &part[..part.find(|c| !is_figure(c)).unwrap_or(part.len())];
        Some(Self { whole: whole.to_owned(), part: part.to_owned() })
    }

    /// Whether thousands are set apart.
    pub(super) fn is_grouped(&self) -> bool {
        let spaced = self.whole.match_indices("# ").any(|(at, _)| self.whole[at + 1..].trim_start_matches(' ').starts_with('#'));
        self.whole.contains(',') || spaced
    }

    /// The least number of figures before the point.
    pub(super) fn least_whole(&self) -> usize {
        if self.whole.contains(',') { 0 } else { self.whole.matches('0').count() }
    }

    /// The least number of figures behind the point.
    pub(super) fn least_part(&self) -> usize {
        self.part.matches(['0', '?']).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_are_parted_by_what_is_not_quoted() {
        assert_eq!(sections("0;-0;\"a;b\""), ["0", "-0", "\"a;b\""]);
        assert_eq!(sections(r"a\;b;c"), [r"a\;b", "c"]);
        assert_eq!(sections("a\"b;c"), ["a", "b", "c"]);
        assert_eq!(sections(";;"), ["General"]);
        assert_eq!(sections(""), ["General"]);
        assert_eq!(sections("я\\"), ["я"]);
        assert_eq!(sections("\\\n0"), ["\n0"]);
    }

    #[test]
    fn parts_of_a_section() {
        assert_eq!(
            parts("\"a\"\\b_c*d[e]f"),
            [Part::Quoted("a"), Part::Escaped('b'), Part::Gap, Part::Filling, Part::Bracket("e"), Part::Plain('f')]
        );
        assert_eq!(parts("\"_"), [Part::Plain('"'), Part::Plain('_')]);
        assert_eq!(parts("[_\""), [Part::Plain('['), Part::Gap]);
        assert_eq!(bare("[Red]0.0\" m\"_)"), "0.0");
    }

    #[test]
    fn words_of_a_section() {
        let of = |section: &str| words(&parts(section));
        assert_eq!(of("[$₽-419] \"a  b\"0 "), "₽ a b");
        assert_eq!(of("_(  "), "");
        assert_eq!(of("[$a-b\nc]"), "a\nc]".replace('\n', " "));
        assert_eq!(of("[$€]"), "€");
        assert_eq!(of("[Red]-@"), "-");
        assert_eq!(of("a\"b[c\\*_"), "abc*");
    }

    #[test]
    fn figures_of_a_section() {
        let of = |bare: &str| Figures::of(bare).map(|f| (f.whole, f.part));
        let figures = |whole: &str, part: &str| Some((whole.to_owned(), part.to_owned()));
        assert_eq!(of("-#,##0.0?x0"), figures("#,##0", "0?"));
        assert_eq!(of("# ### , x.0"), figures("# ###", ""));
        assert_eq!(of("0,.0"), figures("0", ""));
        assert_eq!(of("0."), figures("0", ""));
        assert_eq!(of("x"), None);
        let grouped = |bare: &str| Figures::of(bare).is_some_and(|f| f.is_grouped());
        assert!(grouped("#,##0") && grouped("# ##0") && grouped("#   #"));
        assert!(!grouped("0 000") && !grouped("# 0#") && !grouped("##0"));
    }
}
