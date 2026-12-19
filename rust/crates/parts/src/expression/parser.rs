//! Tokens put together to a formula.

use super::error::FormulaError;
use super::function::{One, Two, constant_named};
use super::node::{Join, Node};
use super::token::{Kind, Token, tokens};

/// How many brackets, powers and functions may be inside each other.
const MAX_DEPTH: usize = 40;

/// A formula, to be calculated for any value of its variable.
///
/// # Examples
///
/// ```
/// use vecscribe_parts::expression::Expression;
///
/// let formula = Expression::new("x²/4 - 1", Some('x'))?;
/// assert_eq!(formula.values(&[0.0, 2.0, 4.0]), [-1.0, 0.0, 3.0]);
/// # Ok::<(), vecscribe_parts::expression::FormulaError>(())
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct Expression {
    root: Node,
}

impl Expression {
    /// Reads a formula; without a variable it is a number.
    ///
    /// # Errors
    ///
    /// Says what cannot be read, see [`FormulaError`].
    pub fn new(text: &str, variable: Option<char>) -> Result<Self, FormulaError> {
        let mut parser = Parser { tokens: tokens(text, variable)?, variable, at: 0, depth: 0, bars: 0 };
        let root = parser.sum()?;
        match parser.token() {
            Some(token) => Err(FormulaError::Sign(token.text.clone())),
            None => Ok(Self { root }),
        }
    }

    /// Whether the variable is in it.
    #[must_use]
    pub fn varies(&self) -> bool {
        self.root.varies()
    }

    /// The value at a place; nan where it has none.
    #[must_use]
    pub fn at(&self, x: f64) -> f64 {
        self.root.at(x)
    }

    /// The values at some places.
    #[must_use]
    pub fn values(&self, xs: &[f64]) -> Vec<f64> {
        xs.iter().map(|&x| self.at(x)).collect()
    }
}

/// The value of a formula without a variable.
///
/// # Errors
///
/// Says what cannot be read, see [`FormulaError`].
pub fn constant(text: &str) -> Result<f64, FormulaError> {
    Ok(Expression::new(text, None)?.at(0.0))
}

struct Parser {
    tokens: Vec<Token>,
    variable: Option<char>,
    at: usize,
    depth: usize,
    /// How many |...| are open.
    bars: usize,
}

impl Parser {
    fn token(&self) -> Option<&Token> {
        self.tokens.get(self.at)
    }

    fn take(&mut self) -> Option<Token> {
        let token = self.token().cloned();
        self.at += 1;
        token
    }

    fn is_kind(&self, kind: Kind) -> bool {
        self.token().is_some_and(|token| token.kind == kind)
    }

    fn is_sign(&self, sign: &str) -> bool {
        self.token().is_some_and(|token| token.is_sign(sign))
    }

    /// Passes a sign by, if it is there.
    fn passes(&mut self, sign: &str) -> bool {
        let is_there = self.is_sign(sign);
        self.at += usize::from(is_there);
        is_there
    }

    /// The refusal of what stands here.
    fn unexpected(&self, at_the_end: FormulaError) -> FormulaError {
        self.token().map_or(at_the_end, |token| FormulaError::Sign(token.text.clone()))
    }

    fn expect(&mut self, sign: &str) -> Result<(), FormulaError> {
        if self.passes(sign) { Ok(()) } else { Err(self.unexpected(FormulaError::Bracket)) }
    }

    fn deeper(&mut self) -> Result<(), FormulaError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH { Err(FormulaError::Deep) } else { Ok(()) }
    }

    fn sum(&mut self) -> Result<Node, FormulaError> {
        let first = self.product()?;
        let mut others = Vec::new();
        loop {
            let join = if self.passes("+") {
                Join::Plus
            } else if self.passes("-") {
                Join::Minus
            } else {
                return Ok(first.joined(others));
            };
            others.push((join, self.product()?));
        }
    }

    fn product(&mut self) -> Result<Node, FormulaError> {
        let first = self.signed()?;
        let mut others = Vec::new();
        loop {
            if self.passes("*") {
                others.push((Join::Times, self.signed()?));
            } else if self.passes("/") {
                others.push((Join::Over, self.signed()?));
            } else if self.is_kind(Kind::Name) || self.is_sign("(") || self.is_sign("√") || self.is_sign("|") && self.bars == 0
            {
                others.push((Join::Times, self.power()?));
            } else if let Some(token) = self.token().filter(|token| token.kind == Kind::Number) {
                return Err(FormulaError::Number(token.text.clone()));
            } else {
                return Ok(first.joined(others));
            }
        }
    }

    /// Passes the signs before a number by; whether they make it negative.
    fn minus(&mut self) -> bool {
        let mut minus = false;
        loop {
            if self.passes("-") {
                minus = !minus;
            } else if !self.passes("+") {
                return minus;
            }
        }
    }

    fn signed(&mut self) -> Result<Node, FormulaError> {
        let minus = self.minus();
        let node = self.power()?;
        Ok(if minus { node.negative() } else { node })
    }

    fn power(&mut self) -> Result<Node, FormulaError> {
        let mut node = self.primary()?;
        while let Some(exponent) = self.raised_number() {
            node = node.raised(exponent);
        }
        if self.passes("^") {
            self.deeper()?;
            node = node.raised(self.signed()?);
            self.depth -= 1;
        }
        Ok(node)
    }

    /// A raised figure, if one stands here.
    fn raised_number(&mut self) -> Option<Node> {
        let token = self.token().filter(|token| token.kind == Kind::Power)?;
        let value = number(&token.lowered());
        self.at += 1;
        Some(Node::fixed(value))
    }

    /// What stands by itself.
    fn primary(&mut self) -> Result<Node, FormulaError> {
        self.deeper()?;
        let token = self.take().ok_or(FormulaError::End)?;
        let node = match (token.kind, token.text.as_str()) {
            (Kind::Number, text) => Node::fixed(number(text)),
            (Kind::Name, text) if self.is_variable(text) => Node::variable(),
            (Kind::Name, text) => match constant_named(text) {
                Some(value) => Node::fixed(value),
                None => self.function(&token)?,
            },
            (Kind::Sign, "(") => {
                let [node] = <[Node; 1]>::try_from(self.bracket()?).map_err(|_| FormulaError::Sign(",".to_owned()))?;
                node
            }
            (Kind::Sign, "|") => {
                self.bars += 1;
                let inside = self.sum()?;
                self.expect("|")?;
                self.bars -= 1;
                Node::one(One::Abs, inside)
            }
            (Kind::Sign, "√") => Node::one(One::Sqrt, self.primary()?),
            _ => return Err(FormulaError::Sign(token.text)),
        };
        self.depth -= 1;
        Ok(node)
    }

    fn is_variable(&self, text: &str) -> bool {
        self.variable.is_some_and(|variable| text.chars().eq([variable]))
    }

    /// What is in a bracket that is open already.
    fn bracket(&mut self) -> Result<Vec<Node>, FormulaError> {
        let bars = std::mem::take(&mut self.bars);
        let mut out = vec![self.sum()?];
        while self.passes(",") || self.passes(";") {
            out.push(self.sum()?);
        }
        self.expect(")")?;
        self.bars = bars;
        Ok(out)
    }

    fn function(&mut self, name: &Token) -> Result<Node, FormulaError> {
        let exponent = self.exponent()?;
        let mut arguments = if self.passes("(") { self.bracket()? } else { vec![self.argument()?] }.into_iter();
        let node = match (arguments.next(), arguments.next(), arguments.next()) {
            (Some(only), None, _) => match (name.base(), One::named(&name.text)) {
                (Some(base), _) => Some(Node::log(number(base), only)),
                (None, Some(function)) => Some(Node::one(function, only)),
                (None, None) => None,
            },
            (Some(first), Some(second), None) => Two::named(&name.text).map(|function| {
                // root(x; 3) is root(3; x)
                let turned = function == Two::Root && first.varies() && !second.varies();
                let (first, second) = if turned { (second, first) } else { (first, second) };
                Node::two(function, first, second)
            }),
            _ => None,
        };
        let node = node.ok_or_else(|| FormulaError::Arguments(name.text.clone()))?;
        Ok(match exponent {
            Some(exponent) => node.raised(exponent),
            None => node,
        })
    }

    /// The exponent of a function: sin^2 x.
    fn exponent(&mut self) -> Result<Option<Node>, FormulaError> {
        if let Some(exponent) = self.raised_number() {
            return Ok(Some(exponent));
        }
        if !self.passes("^") {
            return Ok(None);
        }
        let minus = self.passes("-");
        if !(self.is_kind(Kind::Number) || self.is_sign("(")) {
            return Err(self.unexpected(FormulaError::End));
        }
        let node = self.primary()?;
        Ok(Some(if minus { node.negative() } else { node }))
    }

    /// What a function is taken of when it has no bracket: sin 2x, ln |x|, sin -x.
    fn argument(&mut self) -> Result<Node, FormulaError> {
        let minus = self.minus();
        let mut number = self.is_kind(Kind::Number);
        let first = self.power()?;
        let mut others = Vec::new();
        while self.is_letter() || number && self.is_sign("(") {
            number = false;
            others.push((Join::Times, self.power()?));
        }
        let node = first.joined(others);
        Ok(if minus { node.negative() } else { node })
    }

    /// Whether the variable or a constant stands here.
    fn is_letter(&self) -> bool {
        self.token().is_some_and(|token| {
            token.kind == Kind::Name && (self.is_variable(&token.text) || constant_named(&token.text).is_some())
        })
    }
}

/// The value of figures; there is no token that has none.
fn number(text: &str) -> f64 {
    text.replace(',', ".").parse().unwrap_or(f64::NAN)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, x: f64) -> f64 {
        Expression::new(text, Some('x')).unwrap_or_else(|e| panic!("{text}: {e}")).at(x)
    }

    fn refused(text: &str) -> (&'static str, String) {
        let error = Expression::new(text, Some('x')).expect_err(text);
        (error.code(), error.what().to_owned())
    }

    #[test]
    fn what_stands_beside_each_other_is_multiplied() {
        for (text, value) in [
            ("2x", 6.0),
            ("x(x+1)", 12.0),
            ("1/2x", 1.5),
            ("2|x-5|x", 12.0),
            ("||x-5|-x|", 1.0),
            ("(x)(x)", 9.0),
            ("x√(x+1)", 6.0),
        ] {
            assert_eq!(at(text, 3.0), value, "{text}");
        }
    }

    #[test]
    fn powers_and_signs() {
        for (text, value) in [
            ("-x^2", -9.0),
            ("2^-x", 0.125),
            ("2^x^2", 512.0),
            ("x²³", 3f64.powi(23)),
            ("x⁻¹", 1.0 / 3.0),
            ("--x", 3.0),
            ("+-+x", -3.0),
            ("x²⁻¹", 1.0 / 9.0),
        ] {
            assert_eq!(at(text, 3.0), value, "{text}");
        }
    }

    #[test]
    fn a_fixed_square_is_multiplied() {
        // the power of macOS is one step larger
        let x = -707.076519201308;
        assert_eq!(at("x^2", x), x * x);
        assert_eq!(at("x²", x), 499_957.204_005_837_6);
        assert_eq!(at("x^(x/x+1)", x), x.powf(2.0));
    }

    #[test]
    fn functions_without_brackets() {
        let x: f64 = 0.7;
        assert_eq!(at("sin 2x", x), (2.0 * x).sin());
        assert_eq!(at("sin 2(x)", x), (2.0 * x).sin());
        assert_eq!(at("sin x cos x", x), x.sin() * x.cos());
        assert_eq!(at("sin -x", x), (-x).sin());
        assert_eq!(at("sin^2 x", x), x.sin() * x.sin());
        assert_eq!(at("sin^-1 x", x), x.sin().powf(-1.0));
        assert_eq!(at("tg² x", x), x.tan() * x.tan());
        assert_eq!(at("sin xπe", x), (x * std::f64::consts::PI * std::f64::consts::E).sin());
        assert_eq!(at("log_2 x", x), x.ln() / 2f64.ln());
        assert_eq!(at("log2(x)", x), x.ln() / 2f64.ln());
        assert_eq!(at("ln|x|", -x), x.ln());
    }

    #[test]
    fn where_there_is_no_value() {
        assert!(at("ln x", -1.0).is_nan());
        assert!(at("√x", -1.0).is_nan());
        assert!(at("x^0,5", -1.0).is_nan());
        assert!(at("root(2; x)", -1.0).is_nan());
        assert_eq!(at("1/x", 0.0), f64::INFINITY);
        assert!(at("0/x", 0.0).is_nan());
        assert_eq!(at("x^0", f64::NAN), 1.0);
        assert!(at("sign x", f64::NAN).is_nan());
        assert_eq!(at("log1 x", 2.0), f64::INFINITY);
        assert_eq!(at("9^9^9^9", 0.0), f64::INFINITY);
        assert_eq!(at(&"9".repeat(400), 0.0), f64::INFINITY);
    }

    #[test]
    fn roots() {
        assert_eq!(at("root(3; x)", -8.0), -2.0);
        assert_eq!(at("root(x; 3)", -8.0), -2.0);
        assert_eq!(at("root(-3; x)", -8.0), -0.5);
        assert_eq!(at("cbrt x", -8.0), -2.0);
        assert_eq!(at("root(x)", 9.0), 3.0);
        assert!(at("root(1.5; x)", -8.0).is_nan());
    }

    #[test]
    fn the_smaller_and_the_larger() {
        assert_eq!(at("min(x, 1,5)", 2.0), 1.5);
        assert_eq!(at("max(x; 1)", 2.0), 2.0);
        assert!(at("min(x; 1)", f64::NAN).is_nan());
        assert!(at("max(1; x)", f64::NAN).is_nan());
        assert!(at("min(x; 0)", -0.0).is_sign_negative());
        assert!(at("max(x; 0)", -0.0).is_sign_positive());
    }

    #[test]
    fn refusals() {
        for (text, code, what) in [
            ("", "end", ""),
            ("x+", "end", ""),
            ("sin^", "end", ""),
            ("sin", "end", ""),
            ("(x", "bracket", ""),
            ("|x", "bracket", ""),
            ("(x;1)", "sign", ","),
            ("x)", "sign", ")"),
            ("sin^x 2", "sign", "x"),
            ("*x", "sign", "*"),
            ("(x|", "end", ""),
            ("|x)", "sign", ")"),
            ("2 3", "number", "3"),
            ("x2", "number", "2"),
            ("foo(x)", "name", "foo"),
            ("root(1;2;3)", "arguments", "root"),
            ("min(x)", "arguments", "min"),
            ("sin(x;1)", "arguments", "sin"),
            ("log2(x;1)", "arguments", "log2"),
        ] {
            assert_eq!(refused(text), (code, what.to_owned()), "{text}");
        }
    }

    #[test]
    fn depth_has_an_end() {
        let inside = |open: &str, count: usize, close: &str| format!("{}x{}", open.repeat(count), close.repeat(count));
        assert_eq!(at(&inside("(", 39, ")"), 3.0), 3.0);
        assert_eq!(refused(&inside("(", 40, ")")), ("deep", String::new()));
        for text in
            ["√".repeat(399) + "x", "sin ".repeat(90) + "x", "2^".repeat(190) + "x", "|".repeat(399) + "x", "(".repeat(400)]
        {
            assert_eq!(refused(&text).0, "deep", "{text}");
        }
        assert_eq!(at(&format!("x{}", "⁻¹".repeat(199)), 2.0), 0.5);
        assert_eq!(at(&("-".repeat(399) + "x"), 2.0), -2.0);
    }

    #[test]
    fn a_number_needs_no_variable() {
        assert_eq!(constant("2пи"), Ok(2.0 * std::f64::consts::PI));
        assert_eq!(constant("x").map_err(|e| e.what().to_owned()), Err("x".to_owned()));
        assert!(!Expression::new("2^2", Some('x')).expect("a number").varies());
        assert!(Expression::new("2^x", Some('x')).expect("a function").varies());
    }
}
