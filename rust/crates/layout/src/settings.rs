//! Settings by name, as the window and the files have them.

use std::fmt;

use serde_json::Value;

/// A sheet or a style that cannot be.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct SheetError(String);

impl SheetError {
    pub(crate) fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }

    /// The name of the refusal, the same as in the Python version.
    #[must_use]
    pub fn code(&self) -> &'static str {
        "SheetError"
    }
}

impl fmt::Display for SheetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for SheetError {}

pub(crate) fn require(ok: bool, message: impl FnOnce() -> String) -> Result<(), SheetError> {
    if ok { Ok(()) } else { Err(SheetError::new(message())) }
}

/// A setting that can be given by name.
pub(crate) enum Slot<'s> {
    Number(&'s mut f64),
    Whole(&'s mut i64),
    Flag(&'s mut bool),
    Text(&'s mut String),
}

impl Slot<'_> {
    /// Python turns almost anything into a number, text or flag; so does this, but for text of lists and objects.
    fn set(self, value: &Value) -> Option<()> {
        match self {
            Self::Number(into) => *into = number(value)?,
            Self::Whole(into) => *into = whole(value)?,
            Self::Flag(into) => *into = is_true(value),
            Self::Text(into) => *into = text(value)?,
        }
        Some(())
    }
}

/// Puts one override in; null leaves a setting as it is.
pub(crate) fn put(name: &str, value: &Value, slot: Option<Slot<'_>>) -> Result<(), SheetError> {
    let slot = slot.ok_or_else(|| SheetError::new(format!("unknown setting: {name}")))?;
    if value.is_null() {
        return Ok(());
    }
    slot.set(value).ok_or_else(|| SheetError::new(format!("bad value for {name}: {value}")))
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|v| v.trunc() as i64)),
        Value::Bool(b) => Some(i64::from(*b)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn is_true(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn text(value: &Value) -> Option<String> {
    match value {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
