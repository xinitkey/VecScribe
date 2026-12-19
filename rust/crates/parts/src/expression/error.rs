use std::error::Error;
use std::fmt;

/// Why a formula cannot be read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum FormulaError {
    /// A name nobody knows.
    Name(String),
    /// A sign that cannot stand there.
    Sign(String),
    /// It ends too early.
    End,
    /// A bracket stays open.
    Bracket,
    /// It is too long.
    Long,
    /// Too many brackets inside each other.
    Deep,
    /// The function takes another number of arguments.
    Arguments(String),
    /// A number after a letter or a bracket.
    Number(String),
}

impl FormulaError {
    /// The word the page finds its translation by.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Name(_) => "name",
            Self::Sign(_) => "sign",
            Self::End => "end",
            Self::Bracket => "bracket",
            Self::Long => "long",
            Self::Deep => "deep",
            Self::Arguments(_) => "arguments",
            Self::Number(_) => "number",
        }
    }

    /// The part of the formula it is about, or nothing.
    #[must_use]
    pub fn what(&self) -> &str {
        match self {
            Self::Name(what) | Self::Sign(what) | Self::Arguments(what) | Self::Number(what) => what,
            Self::End | Self::Bracket | Self::Long | Self::Deep => "",
        }
    }
}

impl fmt::Display for FormulaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Name(what) => write!(f, "unknown name “{what}”"),
            Self::Sign(what) => write!(f, "“{what}” is not expected here"),
            Self::End => f.write_str("the formula breaks off"),
            Self::Bracket => f.write_str("a bracket is not closed"),
            Self::Long => f.write_str("the formula is too long"),
            Self::Deep => f.write_str("too many brackets inside each other"),
            Self::Arguments(what) => write!(f, "wrong number of arguments of {what}"),
            Self::Number(what) => write!(f, "“{what}” after a letter or a bracket: write x^2 or 2x"),
        }
    }
}

impl Error for FormulaError {}
