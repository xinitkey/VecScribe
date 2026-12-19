//! A formula that has been read, and its value.

use super::function::{Exponent, One, Two, power};

/// What joins two parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Join {
    Plus,
    Minus,
    Times,
    Over,
}

impl Join {
    fn of(self, a: f64, b: f64) -> f64 {
        match self {
            Self::Plus => a + b,
            Self::Minus => a - b,
            Self::Times => a * b,
            Self::Over => a / b,
        }
    }
}

/// A part of a formula.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Node {
    kind: Kind,
    /// Whether the variable is in it.
    varies: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum Kind {
    Fixed(f64),
    Variable,
    Negative(Box<Node>),
    Joined(Box<Node>, Vec<(Join, Node)>),
    One(One, Box<Node>),
    /// The logarithm to a base in the name: log2 x.
    Log(f64, Box<Node>),
    Two(Two, Box<(Node, Node)>),
    Power(Box<(Node, Node)>),
}

impl Node {
    pub(super) fn fixed(value: f64) -> Self {
        Self { kind: Kind::Fixed(value), varies: false }
    }

    pub(super) fn variable() -> Self {
        Self { kind: Kind::Variable, varies: true }
    }

    pub(super) fn one(function: One, of: Self) -> Self {
        Self { varies: of.varies, kind: Kind::One(function, Box::new(of)) }
    }

    pub(super) fn log(base: f64, of: Self) -> Self {
        Self { varies: of.varies, kind: Kind::Log(base, Box::new(of)) }
    }

    pub(super) fn two(function: Two, first: Self, second: Self) -> Self {
        Self { varies: first.varies || second.varies, kind: Kind::Two(function, Box::new((first, second))) }
    }

    pub(super) fn raised(self, exponent: Self) -> Self {
        Self { varies: self.varies || exponent.varies, kind: Kind::Power(Box::new((self, exponent))) }
    }

    pub(super) fn negative(self) -> Self {
        Self { varies: self.varies, kind: Kind::Negative(Box::new(self)) }
    }

    /// Joined with the others from left to right.
    pub(super) fn joined(self, others: Vec<(Join, Self)>) -> Self {
        if others.is_empty() {
            return self;
        }
        let varies = self.varies || others.iter().any(|(_, node)| node.varies);
        Self { varies, kind: Kind::Joined(Box::new(self), others) }
    }

    pub(super) fn varies(&self) -> bool {
        self.varies
    }

    /// The node as an exponent.
    fn exponent(&self) -> Exponent {
        if self.varies { Exponent::Varying } else { Exponent::Fixed }
    }

    /// The value where the variable has this one.
    pub(super) fn at(&self, x: f64) -> f64 {
        match &self.kind {
            Kind::Fixed(value) => *value,
            Kind::Variable => x,
            Kind::Negative(node) => -node.at(x),
            Kind::Joined(first, others) => others.iter().fold(first.at(x), |total, (join, node)| join.of(total, node.at(x))),
            Kind::One(function, node) => function.of(node.at(x)),
            Kind::Log(base, node) => node.at(x).ln() / base.ln(),
            Kind::Two(function, both) => function.of(both.0.at(x), both.1.at(x), both.0.exponent()),
            Kind::Power(both) => power(both.0.at(x), both.1.at(x), both.1.exponent()),
        }
    }
}
