//! A formula cut into numbers, names and signs.

use super::error::FormulaError;
use super::function::One;
use crate::python_text::{is_letter, is_space, strip};

/// Characters of the longest formula.
const MAX_LENGTH: usize = 400;

/// All names, the longer ones first: `arctan` begins like no other, but `sin` begins like `sinh`.
const NAMES: [&str; 46] = [
    "arcsin", "arccos", "arctan", "arccot", "arcctg", "floor", "round", "cotan", "cosec", "arctg", "sinh", "cosh", "tanh",
    "coth", "sqrt", "root", "cbrt", "sign", "ceil", "frac", "asin", "acos", "atan", "acot", "sin", "cos", "tan", "cot", "sec",
    "csc", "exp", "log", "abs", "ctg", "cth", "sgn", "min", "max", "ln", "lg", "tg", "sh", "ch", "th", "pi", "e",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Number,
    Name,
    /// A raised figure.
    Power,
    Sign,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Token {
    pub(super) kind: Kind,
    pub(super) text: String,
}

impl Token {
    pub(super) fn new(kind: Kind, text: impl Into<String>) -> Self {
        Self { kind, text: text.into() }
    }

    pub(super) fn is_sign(&self, sign: &str) -> bool {
        self.kind == Kind::Sign && self.text == sign
    }

    /// The base in the name of a logarithm: `log2`, `log_2`.
    pub(super) fn base(&self) -> Option<&str> {
        self.text.strip_prefix("log").map(|rest| rest.trim_start_matches('_')).filter(|base| !base.is_empty())
    }

    /// The figures of a raised one, on the line.
    pub(super) fn lowered(&self) -> String {
        self.text.chars().map(|c| raised_figure(c).unwrap_or('-')).collect()
    }
}

/// The figure that is raised.
fn raised_figure(c: char) -> Option<char> {
    Some(match c {
        '⁰' => '0',
        '¹' => '1',
        '²' => '2',
        '³' => '3',
        '⁴' => '4',
        '⁵' => '5',
        '⁶' => '6',
        '⁷' => '7',
        '⁸' => '8',
        '⁹' => '9',
        _ => return None,
    })
}

/// One way to write every sign; the last three letters are from a Russian keyboard.
fn plain(c: char) -> &'static str {
    match c {
        '−' | '–' | '—' => "-",
        '·' | '×' | '∙' | '⋅' => "*",
        '÷' | ':' => "/",
        '[' | '{' => "(",
        ']' | '}' => ")",
        'π' => "pi",
        'х' => "x",
        'у' => "y",
        'е' => "e",
        _ => "",
    }
}

pub(super) fn tokens(text: &str, variable: Option<char>) -> Result<Vec<Token>, FormulaError> {
    let mut written = String::new();
    for c in text.to_lowercase().chars() {
        match plain(c) {
            "" => written.push(c),
            sign => written.push_str(sign),
        }
    }
    let written = written.replace("пи", "pi");
    let text: Vec<char> = strip(&written).chars().collect();
    if text.len() > MAX_LENGTH {
        return Err(FormulaError::Long);
    }
    let mut out: Vec<Token> = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let start = at + text[at..].iter().take_while(|&&c| is_space(c)).count();
        let Some((kind, length)) = next(&text[start..], variable) else { return Err(unknown(&text, start)) };
        let found: String = text[start..start + length].iter().collect();
        // "sine" is no sine of e
        if found == "e" && start == at && out.last().is_some_and(|before| One::named(&before.text).is_some()) {
            return Err(unknown(&text, at));
        }
        out.push(Token { kind, text: if found == "**" { "^".to_owned() } else { found } });
        at = start + length;
    }
    Ok(out)
}

/// What begins here, and how long it is.
fn next(text: &[char], variable: Option<char>) -> Option<(Kind, usize)> {
    let first = *text.first()?;
    let figures = |from: usize| text.iter().skip(from).take_while(|c| c.is_ascii_digit()).count();
    let whole = figures(0);
    if whole > 0 {
        let part = if matches!(text.get(whole), Some('.' | ',')) { figures(whole + 1) } else { 0 };
        return Some((Kind::Number, if part > 0 { whole + 1 + part } else { whole }));
    }
    if first == '.' && figures(1) > 0 {
        return Some((Kind::Number, 1 + figures(1)));
    }
    if let Some(length) = name(text, variable) {
        return Some((Kind::Name, length));
    }
    let minus = usize::from(first == '⁻');
    let raised = text.iter().skip(minus).take_while(|&&c| raised_figure(c).is_some()).count();
    if raised > 0 {
        return Some((Kind::Power, minus + raised.min(5)));
    }
    if text.starts_with(&['*', '*']) {
        return Some((Kind::Sign, 2));
    }
    "-+*/^()|,;√".contains(first).then_some((Kind::Sign, 1))
}

fn name(text: &[char], variable: Option<char>) -> Option<usize> {
    let begins = |name: &str| name.chars().enumerate().all(|(i, c)| text.get(i) == Some(&c));
    if begins("log") {
        let head = if text.get(3) == Some(&'_') { 4 } else { 3 };
        let base = text[head..].iter().take_while(|c| c.is_ascii_digit()).count();
        if (1..=3).contains(&base) {
            return Some(head + base);
        }
    }
    // a name of one letter comes after the longer ones
    let known = NAMES.iter().find(|known| begins(known)).map(|known| known.len());
    known.filter(|&length| length > 1).or(known.or((text.first().copied() == variable).then_some(1)))
}

/// The refusal of what stands at `at`.
fn unknown(text: &[char], at: usize) -> FormulaError {
    let before = text[..at].iter().rev().take_while(|&&c| is_letter(c)).count();
    let after = text[at..].iter().take_while(|&&c| is_letter(c)).count();
    if after == 0 {
        return FormulaError::Sign(text[at..].iter().take(1).collect());
    }
    FormulaError::Name(text[at - before..at + after].iter().take(20).collect())
}

#[cfg(test)]
mod tests {
    use super::super::function::{Two, constant_named};
    use super::*;

    #[test]
    fn every_name_means_something() {
        for name in NAMES {
            assert!(One::named(name).is_some() || Two::named(name).is_some() || constant_named(name).is_some(), "{name}");
        }
        assert!(NAMES.is_sorted_by_key(|name| std::cmp::Reverse(name.len())));
    }

    #[test]
    fn cut_into_tokens() {
        let cut = |text: &str| tokens(text, Some('x')).map(|found| found.into_iter().map(|t| t.text).collect::<Vec<_>>());
        assert_eq!(cut("2xsinhx ** .5"), Ok(["2", "x", "sinh", "x", "^", ".5"].map(String::from).to_vec()));
        assert_eq!(cut("log_2x"), Ok(["log_2", "x"].map(String::from).to_vec()));
        assert_eq!(cut("log1234"), Ok(["log", "1234"].map(String::from).to_vec()));
        assert_eq!(cut("x²³⁴⁵⁶⁷⁻¹"), Ok(["x", "²³⁴⁵⁶", "⁷", "⁻¹"].map(String::from).to_vec()));
        assert_eq!(cut("1,5,2"), Ok(["1,5", ",", "2"].map(String::from).to_vec()));
        assert_eq!(cut("Х·Пи"), Ok(["x", "*", "pi"].map(String::from).to_vec()));
        assert_eq!(cut("  "), Ok(Vec::new()));
    }

    #[test]
    fn what_cannot_be_cut() {
        let refused = |text: &str| tokens(text, Some('x')).map_err(|e| (e.code(), e.what().to_owned()));
        assert_eq!(refused("2 + sine"), Err(("name", "sine".to_owned())));
        assert!(refused("sin e").is_ok());
        assert_eq!(refused("2 foo3"), Err(("name", "foo".to_owned())));
        assert_eq!(refused("xyz"), Err(("name", "xyz".to_owned())));
        assert_eq!(refused("x \u{1f}& 2"), Err(("sign", "&".to_owned())));
        assert_eq!(refused("x⁻"), Err(("sign", "⁻".to_owned())));
        assert_eq!(refused("5."), Err(("sign", ".".to_owned())));
        assert_eq!(refused("log_1234"), Err(("sign", "_".to_owned())));
        assert_eq!(refused(&"ю".repeat(50)), Err(("name", "ю".repeat(20))));
        assert!(refused(&"x".repeat(400)).is_ok());
        assert_eq!(refused(&"x".repeat(401)), Err(("long", String::new())));
    }
}
