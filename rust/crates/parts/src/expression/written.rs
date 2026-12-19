//! A formula as it is written by hand.

use super::error::FormulaError;
use super::function::One;
use super::token::{Kind, Token, tokens};
use crate::python_text::is_word;

/// The sign between a whole number and its parts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DecimalSign {
    /// 0.5
    #[default]
    Point,
    /// 0,5
    Comma,
}

/// Where a piece of a formula stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// On the line.
    Line,
    /// Above it, as an exponent.
    Raised,
}

/// A piece of a formula.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Piece {
    /// Its letters.
    pub text: String,
    /// Where they stand.
    pub place: Place,
}

/// Whether a text is written as it is where the decimal sign is a comma: Cyrillic letters, `tg`, `lg`.
#[must_use]
pub fn is_russian(text: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    let cyrillic = |c: &char| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё' | 'ᲀ'..='ᲆ');
    if text.iter().any(cyrillic) {
        return true;
    }
    let begins = |at: usize, word: &str| {
        word.chars().enumerate().all(|(i, c)| text.get(at + i).is_some_and(|t| t.eq_ignore_ascii_case(&c)))
    };
    let ends = |at: usize| !text.get(at).copied().is_some_and(is_word);
    let starts = (0..text.len()).filter(|&at| at == 0 || ends(at - 1));
    let names = ["arcctg", "arctg", "ctg", "tg"];
    starts.into_iter().any(|at| names.iter().any(|name| begins(at, name)) || begins(at, "lg") && ends(at + 2))
}

/// The formula as pieces of text: `x^2` is an `x` and a raised 2.
///
/// # Errors
///
/// Refuses what is no name, number or sign, see [`FormulaError`].
///
/// # Examples
///
/// ```
/// use vecscribe_parts::expression::{DecimalSign, Place, written};
///
/// let pieces = written("0.5x^2", Some('x'), DecimalSign::Comma)?;
/// assert_eq!((pieces[0].text.as_str(), pieces[0].place), ("0,5x", Place::Line));
/// assert_eq!((pieces[1].text.as_str(), pieces[1].place), ("2", Place::Raised));
/// # Ok::<(), vecscribe_parts::expression::FormulaError>(())
/// ```
pub fn written(text: &str, variable: Option<char>, decimal: DecimalSign) -> Result<Vec<Piece>, FormulaError> {
    let mut writer = Writer { found: tokens(text, variable)?, at: 0, bars: 0, decimal, out: Vec::new() };
    while let Some(token) = writer.found.get(writer.at).cloned() {
        writer.at += 1;
        writer.write(&token);
    }
    Ok(writer.out)
}

struct Writer {
    found: Vec<Token>,
    /// The place after the token that is written.
    at: usize,
    /// How many | there were.
    bars: usize,
    decimal: DecimalSign,
    out: Vec<Piece>,
}

impl Writer {
    fn put(&mut self, text: &str, place: Place) {
        match self.out.last_mut() {
            Some(last) if last.place == place => last.text.push_str(text),
            _ => self.out.push(Piece { text: text.to_owned(), place }),
        }
    }

    fn following(&self) -> Option<&Token> {
        self.found.get(self.at)
    }

    fn opens(&self) -> bool {
        self.following().is_some_and(|token| token.text == "(")
    }

    fn write(&mut self, token: &Token) {
        match (token.kind, token.text.as_str()) {
            (_, "^") => self.write_exponent(),
            (Kind::Power, _) => self.put(&token.lowered(), Place::Raised),
            (Kind::Sign, sign @ ("+" | "-")) => {
                let joins = self.joins();
                self.put(&if joins { format!(" {sign} ") } else { sign.to_owned() }, Place::Line);
            }
            (_, "*") => {
                let after_number = self.previous().is_some_and(|before| before.kind == Kind::Number);
                let before_name = self.following().is_some_and(|next| next.kind == Kind::Name) || self.opens();
                if !(after_number && before_name) {
                    self.put("·", Place::Line);
                }
            }
            (Kind::Name, name) if One::named(name).is_some() || name.starts_with("log") => self.write_function(token),
            (_, text) => {
                self.bars += usize::from(text == "|");
                let sign = shown(token, self.decimal);
                self.put(&sign, Place::Line);
            }
        }
    }

    /// The token before the one that is written.
    fn previous(&self) -> Option<&Token> {
        self.found.get(self.at.checked_sub(2)?)
    }

    /// Whether a plus or minus stands between two parts.
    fn joins(&self) -> bool {
        let Some(before) = self.previous() else { return false };
        let opened = before.text == "|" && self.bars % 2 == 1;
        match before.kind {
            Kind::Number | Kind::Power => true,
            Kind::Sign => matches!(before.text.as_str(), ")" | "|") && !opened,
            Kind::Name => One::named(&before.text).is_none(),
        }
    }

    fn write_exponent(&mut self) {
        let mut end = operand(&self.found, self.at);
        // 2^x^2 is 2^(x^2): the powers after the first belong to it
        let goes_on = |found: &[Token], at: usize| found.get(at).is_some_and(|t| t.is_sign("^") || t.kind == Kind::Power);
        let chained = goes_on(&self.found, end);
        while goes_on(&self.found, end) {
            end = if self.found[end].is_sign("^") { operand(&self.found, end + 1) } else { end + 1 };
        }
        // an unclosed bracket runs to the end, as Python's slices do
        let (start, stop) = if self.opens() && !chained { (self.at + 1, end - 1) } else { (self.at, end) };
        let stop = stop.min(self.found.len()).max(start);
        let inside = self.found.get(start..stop).unwrap_or_default();
        let raised = squared(inside);
        let counted = if chained { raised.len() } else { inside.len() };
        let fits = |token: &Token| can_be_raised(token) || chained && (token.is_sign("(") || token.is_sign(")"));
        if !inside.is_empty() && counted < 7 && raised.iter().all(fits) {
            let text: String = raised.iter().map(|token| shown(token, self.decimal)).collect();
            self.put(&text, Place::Raised);
            self.at = end.min(self.found.len());
        } else {
            self.put("^", Place::Line);
        }
    }

    fn write_function(&mut self, token: &Token) {
        let name = token.text.as_str();
        let close = closing(&self.found, self.at);
        if name == "abs" && self.opens() {
            for bar in [self.at, close] {
                if let Some(bracket) = self.found.get_mut(bar) {
                    *bracket = Token::new(Kind::Sign, "|");
                } else {
                    self.found.push(Token::new(Kind::Sign, "|"));
                }
            }
            return;
        }
        let simple = self.opens() && close == self.at + 2;
        let root = name == "sqrt" || name == "root" && arguments(&self.found, self.at) < 2;
        let shown = match token.base() {
            _ if root => "√".to_owned(),
            Some(base) => format!("log{}", base.chars().map(lowered_figure).collect::<String>()),
            None => name.to_owned(),
        };
        self.put(&shown, Place::Line);
        if simple && (root || self.found[self.at + 1].kind == Kind::Name) {
            // the closing bracket may be missing
            self.found.drain(close..(close + 1).min(self.found.len()));
            self.found.remove(self.at);
        }
        let close_by = self.following().is_some_and(|next| matches!(next.text.as_str(), "(" | "^") || next.kind == Kind::Power);
        if !root && !close_by {
            self.put(" ", Place::Line);
        }
    }
}

/// Whether a token of an exponent can be written small.
fn can_be_raised(token: &Token) -> bool {
    match token.kind {
        Kind::Power => true,
        Kind::Number | Kind::Name => One::named(&token.text).is_none(),
        Kind::Sign => matches!(token.text.as_str(), "+" | "-" | "*" | "/"),
    }
}

/// With x^2 as x²: an exponent of an exponent.
fn squared(found: &[Token]) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    for token in found {
        let figure = (token.kind == Kind::Number && token.text.len() == 1).then(|| raised(&token.text)).flatten();
        match figure {
            Some(figure) if out.len() > 1 && out.last().is_some_and(|last| last.is_sign("^")) => {
                out.pop();
                out.push(Token::new(Kind::Power, figure));
            }
            _ => out.push(token.clone()),
        }
    }
    out
}

fn raised(figure: &str) -> Option<&'static str> {
    const RAISED: [&str; 10] = ["⁰", "¹", "²", "³", "⁴", "⁵", "⁶", "⁷", "⁸", "⁹"];
    RAISED.get(figure.parse::<usize>().ok()?).copied()
}

/// A figure below the line.
fn lowered_figure(c: char) -> char {
    c.to_digit(10).and_then(|figure| char::from_u32(u32::from('₀') + figure)).unwrap_or(c)
}

fn shown(token: &Token, decimal: DecimalSign) -> String {
    match (token.kind, token.text.as_str()) {
        (Kind::Number, text) => match decimal {
            DecimalSign::Comma => text.replace('.', ","),
            DecimalSign::Point => text.replace(',', "."),
        },
        (_, "pi") => "π".to_owned(),
        (_, "," | ";") => "; ".to_owned(),
        (_, "*") => "·".to_owned(),
        (_, text) => text.to_owned(),
    }
}

/// How a token changes the number of open brackets.
fn turn(token: &Token) -> isize {
    match token.text.as_str() {
        "(" => 1,
        ")" => -1,
        _ => 0,
    }
}

/// The place of the bracket that closes the one at `at`, or the end.
/// Where the operand of a ^ that begins at `at` ends: after a bracket, or after a token with its sign.
fn operand(found: &[Token], at: usize) -> usize {
    if found.get(at).is_some_and(|t| t.is_sign("(")) {
        return closing(found, at) + 1;
    }
    let sign = found.get(at).is_some_and(|t| t.is_sign("-") || t.is_sign("+"));
    at + 1 + usize::from(sign)
}

fn closing(found: &[Token], at: usize) -> usize {
    let mut depth = 0;
    for (i, token) in found.iter().enumerate().skip(at) {
        depth += turn(token);
        if depth == 0 {
            return i;
        }
    }
    found.len()
}

/// How many arguments are in the bracket at `at`.
fn arguments(found: &[Token], at: usize) -> usize {
    let mut depth = 0;
    let mut count = 1;
    for token in found.iter().take(closing(found, at)).skip(at) {
        depth += turn(token);
        count += usize::from(depth == 1 && matches!(token.text.as_str(), "," | ";"));
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Raised pieces stand after ^ and in quotes.
    fn by_hand(text: &str) -> String {
        let pieces = written(text, Some('x'), DecimalSign::Comma).unwrap_or_else(|e| panic!("{text}: {e}"));
        pieces.into_iter().map(|p| if p.place == Place::Raised { format!("^'{}'", p.text) } else { p.text }).collect()
    }

    #[test]
    fn as_it_is_written_by_hand() {
        for (text, shown) in [
            ("x^2+1", "x^'2' + 1"),
            ("x**-2", "x^'-2'"),
            ("2*x*3", "2x·3"),
            ("2*3", "2·3"),
            ("x*2", "x·2"),
            ("2*(x)", "2(x)"),
            ("e^(x^2)", "e^'x²'"),
            ("2^(x+1)x^2", "2^'x+1'x^'2'"),
            ("2^sin(x)", "2^sin x"),
            ("sqrt(x)", "√x"),
            ("sqrt(x+1)", "√(x + 1)"),
            ("root(3;x)", "root(3; x)"),
            ("root(x)", "√x"),
            ("sin(x)", "sin x"),
            ("sin(2)", "sin(2)"),
            ("sin 2x", "sin 2x"),
            ("sin^2 x", "sin^'2'x"),
            ("sin²x", "sin^'2'x"),
            ("abs(x-1)-2", "|x - 1| - 2"),
            ("abs(x", "|x|"),
            ("|-x|", "|-x|"),
            ("log_2 x", "log₂ x"),
            ("log10(x)", "log₁₀ x"),
            ("0.5pi", "0,5π"),
            ("1.5-x", "1,5 - x"),
            ("-x", "-x"),
            ("x⁻¹", "x^'-1'"),
            // a power of a power: 2^x^2 is 2^(x^2)
            ("2^x^2", "2^'x²'"),
            ("x^2^3", "x^'2³'"),
            ("2^-x^2", "2^'-x²'"),
            ("2^(x+1)^2", "2^'(x+1)²'"),
            ("x^2²", "x^'2²'"),
            ("2^x²", "2^'x²'"),
            ("2^2^x", "2^2^'x'"),
            ("x^2+x^3", "x^'2' + x^'3'"),
            ("2^(x+1", "2^'x+1'"),
        ] {
            assert_eq!(by_hand(text), shown, "{text}");
        }
    }

    #[test]
    fn broken_ones_are_written_too() {
        for text in [
            "^", "^(", "x^", "x^(", "sqrt(", "root", "root(", "abs(", "log2", "sin()", "())", "x^-", "*", "|||", "abs(abs(",
            "sin(x", "√(", "sqrt(2",
        ] {
            by_hand(text);
        }
        assert_eq!(written("&", None, DecimalSign::Point).map_err(|e| e.code()), Err("sign"));
    }

    #[test]
    fn where_the_comma_is_usual() {
        for text in ["tg x", "ARCTG x", "2 ctg x", "arcctg", "lg x", "y = пи", "Ё", "-tgx"] {
            assert!(is_russian(text), "{text}");
        }
        for text in ["", "tan x", "xtg", "2tg x", "lgx", "xlg", "sin x", "_tg"] {
            assert!(!is_russian(text), "{text}");
        }
    }
}
