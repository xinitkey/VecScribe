//! The functions and constants that have names, with the values numpy gives.

use std::f64::consts::{E, FRAC_PI_2, PI};

/// A function of one number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum One {
    Sin,
    Cos,
    Tan,
    Cot,
    Sec,
    Csc,
    Arcsin,
    Arccos,
    Arctan,
    Arccot,
    Sinh,
    Cosh,
    Tanh,
    Coth,
    Exp,
    Ln,
    Lg,
    Sqrt,
    Cbrt,
    Abs,
    Sign,
    Floor,
    Ceil,
    Round,
    Frac,
}

impl One {
    pub(super) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "sin" => Self::Sin,
            "cos" => Self::Cos,
            "tan" | "tg" => Self::Tan,
            "cot" | "ctg" | "cotan" => Self::Cot,
            "sec" => Self::Sec,
            "csc" | "cosec" => Self::Csc,
            "arcsin" | "asin" => Self::Arcsin,
            "arccos" | "acos" => Self::Arccos,
            "arctan" | "atan" | "arctg" => Self::Arctan,
            "arccot" | "acot" | "arcctg" => Self::Arccot,
            "sinh" | "sh" => Self::Sinh,
            "cosh" | "ch" => Self::Cosh,
            "tanh" | "th" => Self::Tanh,
            "coth" | "cth" => Self::Coth,
            "exp" => Self::Exp,
            "ln" => Self::Ln,
            "lg" | "log" => Self::Lg,
            "sqrt" | "root" => Self::Sqrt,
            "cbrt" => Self::Cbrt,
            "abs" => Self::Abs,
            "sign" | "sgn" => Self::Sign,
            "floor" => Self::Floor,
            "ceil" => Self::Ceil,
            "round" => Self::Round,
            "frac" => Self::Frac,
            _ => return None,
        })
    }

    pub(super) fn of(self, v: f64) -> f64 {
        match self {
            Self::Sin => v.sin(),
            Self::Cos => v.cos(),
            Self::Tan => v.tan(),
            Self::Cot => cos_apart(v) / v.sin(),
            Self::Sec => 1.0 / v.cos(),
            Self::Csc => 1.0 / v.sin(),
            Self::Arcsin => v.asin(),
            Self::Arccos => v.acos(),
            Self::Arctan => v.atan(),
            Self::Arccot => FRAC_PI_2 - v.atan(),
            Self::Sinh => v.sinh(),
            Self::Cosh => v.cosh(),
            Self::Tanh => v.tanh(),
            Self::Coth => 1.0 / v.tanh(),
            Self::Exp => v.exp(),
            Self::Ln => v.ln(),
            Self::Lg => v.log10(),
            Self::Sqrt => v.sqrt(),
            Self::Cbrt => v.cbrt(),
            Self::Abs => v.abs(),
            Self::Sign => sign(v),
            Self::Floor => v.floor(),
            Self::Ceil => v.ceil(),
            Self::Round => (v + 0.5).floor(),
            Self::Frac => v - v.floor(),
        }
    }
}

/// The cosine, not calculated together with the sine of the same number: the joint function of macOS may differ in the
/// last figure from the two that numpy calls.
fn cos_apart(v: f64) -> f64 {
    std::hint::black_box(v).cos()
}

/// A function of two numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Two {
    /// The degree and the number.
    Root,
    /// The base and the number.
    Log,
    Min,
    Max,
}

impl Two {
    pub(super) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "root" => Self::Root,
            "log" => Self::Log,
            "min" => Self::Min,
            "max" => Self::Max,
            _ => return None,
        })
    }

    /// `exponent`: whether the first number, the degree of a root, is the same wherever the formula is calculated.
    pub(super) fn of(self, first: f64, second: f64, exponent: Exponent) -> f64 {
        match self {
            Self::Root => root(first, second, exponent),
            Self::Log => second.ln() / first.ln(),
            Self::Min => minimum(first, second),
            Self::Max => -minimum(-first, -second),
        }
    }
}

pub(super) fn constant_named(name: &str) -> Option<f64> {
    match name {
        "pi" => Some(PI),
        "e" => Some(E),
        _ => None,
    }
}

/// Whether an exponent is the same wherever a formula is calculated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Exponent {
    Fixed,
    Varying,
}

/// `np.power`. numpy multiplies if a fixed exponent is 2, which may differ from its power in the last figure.
pub(super) fn power(base: f64, exponent: f64, kind: Exponent) -> f64 {
    if kind == Exponent::Fixed && exponent == 2.0 { base * base } else { base.powf(exponent) }
}

/// Odd roots of negative numbers, too.
fn root(degree: f64, value: f64, kind: Exponent) -> f64 {
    let size = power(value.abs(), 1.0 / degree, kind);
    if remainder_of_two(degree) == 1.0 {
        sign(value) * size
    } else if value >= 0.0 {
        size
    } else {
        f64::NAN
    }
}

/// `degree % 2` as Python has it, never below nought.
fn remainder_of_two(degree: f64) -> f64 {
    let rest = degree % 2.0;
    if rest < 0.0 { rest + 2.0 } else { rest }
}

/// `np.sign`: nought has none, nan stays.
fn sign(v: f64) -> f64 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else if v == 0.0 {
        0.0
    } else {
        v
    }
}

/// `np.minimum`: nan if one is, and -0 below 0.
fn minimum(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else if a == b {
        if a.is_sign_negative() { a } else { b }
    } else if a < b {
        a
    } else {
        b
    }
}
