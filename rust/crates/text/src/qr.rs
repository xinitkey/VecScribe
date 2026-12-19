//! What is written in a block that is a QR code: its settings and its content.

use crate::chars::{beginning, float, is_decimal, skip_upto, trim, trim_start};
use crate::error::DocumentError;
use crate::model::Align;
use crate::picture::setting;

/// Figures in the largest code.
const MAX_TEXT: usize = 7089;
/// Bytes in the largest code.
const MOST_BYTES: usize = 2953;
/// Letters of a wrong setting that are shown.
const SHOWN: usize = 40;

/// How much of a code may be damaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    /// 7 %.
    L,
    /// 15 %.
    M,
    /// 25 %.
    Q,
    /// 30 %.
    H,
}

impl Level {
    /// The letter of the level.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::L => "L",
            Self::M => "M",
            Self::Q => "Q",
            Self::H => "H",
        }
    }
}

/// What a QR code says.
#[derive(Debug, Clone, PartialEq)]
pub struct QrText {
    /// The content.
    pub text: String,
    /// In mm, if it was given.
    pub width: Option<f64>,
    /// How much may be damaged, if it was given.
    pub level: Option<Level>,
}

/// Reads a block: the settings are its first or its last lines, what stands between them is the content.
///
/// # Errors
///
/// [`DocumentError::QrLong`] for more than any code holds, [`DocumentError::QrSetting`] for a setting
/// with a wrong value.
pub fn read_qr(data: &[u8]) -> Result<QrText, DocumentError> {
    read_qr_with_align(data).map(|(text, _)| text)
}

/// As [`read_qr`], and the side of the sheet the code stands at.
///
/// # Errors
///
/// As [`read_qr`].
pub fn read_qr_with_align(data: &[u8]) -> Result<(QrText, Align), DocumentError> {
    if data.len() > 4 * MAX_TEXT {
        return Err(DocumentError::QrLong { size: data.len(), most: MOST_BYTES });
    }
    let data = String::from_utf8_lossy(data);
    let lines: Vec<&str> = data.split('\n').map(trim).collect();
    let is_content = |line: &&str| !line.is_empty() && option(line).is_none();
    let begin = lines.iter().position(is_content).unwrap_or(lines.len());
    let end = lines.iter().rposition(is_content).map_or(begin, |last| last + 1);
    let mut found = QrText { text: lines[begin..end].join("\n"), width: None, level: None };
    let mut align = Align::Center;
    for (key, value) in lines[..begin].iter().chain(lines[end..].iter().rev()).filter_map(|line| option(line)) {
        match &*key {
            "align" => align = Align::named(&value.to_lowercase()).unwrap_or(align),
            "level" => found.level = Some(level(value).ok_or_else(|| refused(&key, value))?),
            _ => found.width = Some(width(value).ok_or_else(|| refused(&key, value))?),
        }
    }
    Ok((found, align))
}

/// The setting of a line, if it is one.
fn option(line: &str) -> Option<(String, &str)> {
    setting(line).filter(|(key, value)| match &**key {
        "width" | "level" => true,
        "align" => Align::named(&value.to_lowercase()).is_some(),
        _ => false,
    })
}

fn refused(key: &str, value: &str) -> DocumentError {
    DocumentError::QrSetting { what: format!("{key} = {}", beginning(value, SHOWN)) }
}

fn level(value: &str) -> Option<Level> {
    match value {
        "L" | "l" => Some(Level::L),
        "M" | "m" => Some(Level::M),
        "Q" | "q" => Some(Level::Q),
        "H" | "h" => Some(Level::H),
        _ => None,
    }
}

/// `30`, `30.5 mm`
fn width(value: &str) -> Option<f64> {
    let (whole, rest) = skip_upto(value, 4, is_decimal);
    let (decimals, after) = match rest.strip_prefix(['.', ',']) {
        Some(rest) => skip_upto(rest, 6, is_decimal),
        None => (1, rest),
    };
    if whole == 0 || decimals == 0 || !matches!(trim_start(after), "" | "mm" | "мм") {
        return None;
    }
    float(&value[..value.len() - after.len()].replace(',', "."))
}
