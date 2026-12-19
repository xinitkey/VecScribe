//! Lettering as ezdxf places it: the plain text of TEXT, ATTRIB and ATTDEF, measured by `technical.ttf` (the one
//! font VecScribe lets it know), and the transformation of each line (`simplified_text_chunks`).

use crate::doc::{MText, Text};
use crate::math::{DEG2RAD, Matrix44, RAD2DEG, Vec3};
use crate::path::Ocs;
use crate::technical::{ADVANCES, MEASUREMENTS, UNDEFINED};

/// `str.strip()` of Python leaves nothing.
#[must_use]
pub fn is_blank(text: &str) -> bool {
    text.chars().all(vecscribe_text::is_space)
}

/// `caret_decode`: `^J` and the like, the caret notation of control characters.
pub(crate) fn caret_decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '^'
            && let Some(&next) = chars.peek()
            && next != '\n'
        {
            chars.next();
            let code = (i64::from(u32::from(next)) - 64).rem_euclid(126);
            out.push(char::from_u32(u32::try_from(code).unwrap_or(0)).unwrap_or('\0'));
        } else {
            out.push(c);
        }
    }
    out
}

/// `fix_one_line_text`.
fn fix_one_line_text(text: &str) -> String {
    text.replace(['\n', '\r'], "").trim_end_matches('^').to_owned()
}

/// `plain_text` of TEXT, ATTRIB and ATTDEF: `%%c`, `%%d`, `%%p` and `%%%` as letters, `%%k`, `%%o` and `%%u` gone.
#[must_use]
pub fn plain_text(text: &str) -> String {
    let chars: Vec<char> = fix_one_line_text(&caret_decode(text)).chars().collect();
    let mut result = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '%' && chars.get(i + 1) == Some(&'%') {
            let code: String = chars.get(i + 2).map(|c| c.to_lowercase().collect()).unwrap_or_default();
            let letter = match code.as_str() {
                "c" => Some('Ø'),
                "d" => Some('°'),
                "p" => Some('±'),
                "%" => Some('%'),
                _ => None,
            };
            if let Some(letter) = letter {
                i += 3;
                result.push(letter);
                continue;
            }
            // `code in "kou"`: the end of the text is in it, too
            if matches!(code.as_str(), "" | "k" | "o" | "u") {
                i += 3;
                continue;
            }
        }
        i += 1;
        result.push(c);
    }
    result
}

/// `prepare_string_for_rendering`.
#[must_use]
pub fn prepare_string_for_rendering(text: &str, mtext: bool) -> String {
    text.chars()
        .flat_map(|c| {
            let code = u32::from(c);
            let replaced: &str = if code < 32 && c != '\t' {
                if mtext { "▯" } else { "?" }
            } else if c == '\t' {
                if mtext { "        " } else { "?" }
            } else {
                return vec![c];
            };
            replaced.chars().collect()
        })
        .collect()
}

/// The advance of a letter of the font, in its units.
fn advance(c: char) -> f64 {
    ADVANCES.binary_search_by_key(&c, |(letter, _)| *letter).map_or(UNDEFINED, |i| f64::from(ADVANCES[i].1))
}

/// `get_text_line_width`: the width of a line of the font at a height of capitals, `None` for a blank one (which ezdxf
/// gives as the integer 0).
#[must_use]
pub fn line_width(text: &str, cap_height: f64) -> Option<f64> {
    (!is_blank(text)).then(|| font_width(text, cap_height, 1.0))
}

/// `TrueTypeFont.text_width`: of letters stretched by a factor; 0 for a blank text.
#[must_use]
pub fn font_width(text: &str, cap_height: f64, width_factor: f64) -> f64 {
    if is_blank(text) {
        return 0.0;
    }
    // the advances are whole numbers: Python sums them exactly
    let units: f64 = text.chars().map(advance).sum();
    units * (1.0 / MEASUREMENTS[1] * cap_height) * width_factor
}

/// `TrueTypeFont.space_width`.
#[must_use]
pub fn space_width(cap_height: f64, width_factor: f64) -> f64 {
    advance(' ') * (1.0 / MEASUREMENTS[1] * cap_height) * width_factor
}

/// `FontMeasurements` at a height of capitals: baseline, cap height, x height, descender height.
fn measurements(cap_height: f64) -> [f64; 4] {
    let factor = 1.0 / MEASUREMENTS[1] * 1.0;
    MEASUREMENTS.map(|m| m * factor * cap_height)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VAlign {
    Top,
    LowerCaseCenter,
    Baseline,
    Bottom,
    UpperCaseCenter,
}

/// `TextEntityAlignment` of a TEXT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Alignment {
    Left,
    Aligned,
    Fit,
    /// Any other: placed at the point of alignment.
    Other(HAlign, VAlign),
}

impl Alignment {
    /// `get_align_enum`.
    fn of(text: &Text) -> Self {
        let (halign, mut valign) = (text.halign, text.valign);
        if halign > 2 {
            valign = 0;
        }
        match (halign, valign) {
            (1, 0) => Self::Other(HAlign::Center, VAlign::Baseline),
            (2, 0) => Self::Other(HAlign::Right, VAlign::Baseline),
            (3, 0) => Self::Aligned,
            (4, 0) => Self::Other(HAlign::Center, VAlign::LowerCaseCenter),
            (5, 0) => Self::Fit,
            (0, 1) => Self::Other(HAlign::Left, VAlign::Bottom),
            (1, 1) => Self::Other(HAlign::Center, VAlign::Bottom),
            (2, 1) => Self::Other(HAlign::Right, VAlign::Bottom),
            (0, 2) => Self::Other(HAlign::Left, VAlign::UpperCaseCenter),
            (1, 2) => Self::Other(HAlign::Center, VAlign::UpperCaseCenter),
            (2, 2) => Self::Other(HAlign::Right, VAlign::UpperCaseCenter),
            (0, 3) => Self::Other(HAlign::Left, VAlign::Top),
            (1, 3) => Self::Other(HAlign::Center, VAlign::Top),
            (2, 3) => Self::Other(HAlign::Right, VAlign::Top),
            _ => Self::Left,
        }
    }

    /// `DXF_TEXT_ALIGNMENT_TO_ALIGNMENT`.
    const fn placing(self) -> (HAlign, VAlign) {
        match self {
            Self::Left => (HAlign::Left, VAlign::Baseline),
            Self::Aligned | Self::Fit => (HAlign::Center, VAlign::Baseline),
            Self::Other(h, v) => (h, v),
        }
    }
}

/// What ezdxf raises where a TEXT aligned by a second point has none.
pub const NO_ALIGN_POINT: &str = "object of type 'NoneType' has no len()";

/// `_apply_alignment`: the anchor (negated, as the transformation takes it) and where each line starts. A blank line
/// is `None`: ezdxf gives its width as the integer 0.
fn apply_alignment(
    alignment: (HAlign, VAlign),
    widths: &[Option<f64>],
    line_spacing: f64,
    box_width: Option<f64>,
    m: [f64; 4],
) -> ((f64, f64), Vec<(f64, f64)>) {
    if widths.is_empty() {
        return ((0.0, 0.0), Vec::new());
    }
    let [baseline, cap_height, x_height, descender] = m;
    let line_ys: Vec<f64> = (0..widths.len()).map(|i| -baseline - (cap_height + i as f64 * line_spacing)).collect();
    // `max(line_widths)`: the first of the widest, the integer 0 as `None`
    let box_width = box_width.map(Some).unwrap_or_else(|| {
        let mut widest = widths[0];
        for w in &widths[1..] {
            if w.unwrap_or(0.0) > widest.unwrap_or(0.0) {
                widest = *w;
            }
        }
        widest
    });
    let bw = box_width.unwrap_or(0.0);
    let (minus_anchor_x, line_xs): (f64, Vec<f64>) = match alignment.0 {
        HAlign::Left => (-0.0, vec![0.0; widths.len()]),
        HAlign::Center => {
            let anchor = bw / 2.0;
            (-anchor, widths.iter().map(|w| anchor - w.unwrap_or(0.0) / 2.0).collect())
        }
        // the integer 0 has no sign
        HAlign::Right => (if box_width.is_some() { -bw } else { 0.0 }, widths.iter().map(|w| bw - w.unwrap_or(0.0)).collect()),
    };
    let last_baseline = line_ys[line_ys.len() - 1];
    let anchor_y = match alignment.1 {
        VAlign::Top => 0.0,
        VAlign::LowerCaseCenter => (line_ys[0] + x_height + last_baseline) / 2.0,
        VAlign::UpperCaseCenter => (line_ys[0] + cap_height + last_baseline) / 2.0,
        VAlign::Baseline => last_baseline,
        VAlign::Bottom => last_baseline - descender,
    };
    ((minus_anchor_x, -anchor_y), line_xs.into_iter().zip(line_ys).collect())
}

/// `sign`: −1 below zero, else +1.
fn sign(f: f64) -> f64 {
    if f < 0.0 { -1.0 } else { 1.0 }
}

/// `simplified_text_chunks` of a TEXT, an ATTRIB or an ATTDEF: its one line, the transformation of it, and the
/// height of capitals.
///
/// # Errors
/// What ezdxf raises: a `TypeError` where a TEXT aligned by a second point has none.
pub fn text_chunks(text: &Text, attdef: bool) -> Result<(String, Matrix44, f64), String> {
    let alignment = Alignment::of(text);
    let cap_height = if text.height > 1e-9 { text.height } else { 2.5 };
    let line = plain_text(if attdef { &text.tag } else { &text.text });
    let width = line_width(&line, cap_height);
    let ((minus_ax, minus_ay), starts) = apply_alignment(alignment.placing(), &[width], 0.0, None, measurements(cap_height));
    let (line_x, line_y) = starts[0];
    let rotation = match alignment {
        Alignment::Fit | Alignment::Aligned => {
            let p2 = text.align_point.ok_or(NO_ALIGN_POINT)?;
            let p1 = text.insert;
            if p1.isclose(p2, 1e-9, 1e-12) { text.rotation * DEG2RAD } else { (p2 - p1).angle() }
        }
        _ => text.rotation * DEG2RAD,
    };
    let rotation = Matrix44::axis_rotate(text.extrusion, rotation);
    let first_line_width = width.unwrap_or(0.0);
    let extra = extra_transform(text, alignment, first_line_width)?;
    let insert = match alignment {
        Alignment::Left => text.insert,
        Alignment::Fit | Alignment::Aligned => text.insert.lerp(text.align_point.ok_or(NO_ALIGN_POINT)?, 0.5),
        Alignment::Other(..) => text.align_point.ok_or(NO_ALIGN_POINT)?,
    };
    let insert = Ocs::new(text.extrusion).to_wcs(insert);
    let whole = Matrix44::translate(minus_ax, minus_ay, 0.0)
        .then(&extra)
        .then(&rotation)
        .then(&Matrix44::translate(insert.x, insert.y, insert.z));
    let transform = Matrix44::translate(line_x, line_y, 0.0).then(&whole);
    Ok((line, transform, cap_height))
}

/// `_get_extra_transform` of a TEXT.
fn extra_transform(text: &Text, alignment: Alignment, line_width: f64) -> Result<Matrix44, String> {
    let mut scale_x = text.width;
    let mut scale_y = 1.0;
    let line_width = line_width.abs();
    if matches!(alignment, Alignment::Fit | Alignment::Aligned) && line_width > 1e-9 {
        let align_point = text.align_point.ok_or(NO_ALIGN_POINT)?;
        let defined_length = (align_point - text.insert).magnitude();
        let stretch_factor = defined_length / line_width;
        scale_x = stretch_factor;
        if alignment == Alignment::Aligned {
            scale_y = stretch_factor;
        }
    }
    if text.text_generation_flag & 2 != 0 {
        scale_x *= -1.0;
    }
    if text.text_generation_flag & 4 != 0 {
        scale_y *= -1.0;
    }
    scale_x *= sign(text.extrusion.z);
    Ok(if scale_x != 1.0 || scale_y != 1.0 {
        // `Matrix44.scale(sx, sy)` scales z as x
        Matrix44::scale(scale_x, scale_y, scale_x)
    } else {
        Matrix44::IDENTITY
    })
}

/// `fast_plain_mtext`: the text of an MTEXT without its codes, `\\P` as a new line.
#[must_use]
pub fn fast_plain_mtext(text: &str) -> String {
    let mut raw: Vec<char> = caret_decode(text).chars().collect();
    raw.reverse();
    let mut chars: Vec<char> = Vec::new();
    while let Some(mut c) = raw.pop() {
        if c == '\\' {
            let Some(next) = raw.pop() else { break };
            c = next;
            if "\\{}".contains(c) {
                chars.push(c);
            } else if "PNLlOoKkX".contains(c) {
                match c {
                    'P' => chars.push('\n'),
                    'N' => chars.push(' '),
                    _ => {}
                }
            } else {
                // commands of many letters end with ';'; a stack keeps its letters
                let stacking = c == 'S';
                let first = c;
                let mut search = raw.clone();
                let mut ended = true;
                while c != ';' {
                    let Some(next) = search.pop() else {
                        ended = false;
                        break;
                    };
                    c = next;
                    if stacking && c != ';' {
                        chars.push(c);
                    }
                }
                if ended {
                    raw = search;
                } else {
                    chars.push('\\');
                    chars.push(first);
                }
            }
        } else if c == '{' || c == '}' {
        } else if c == '%' {
            if raw.last() == Some(&'%') {
                raw.pop();
                if let Some(code) = raw.pop() {
                    let lower: String = code.to_lowercase().collect();
                    match lower.as_str() {
                        "c" => chars.push('Ø'),
                        "d" => chars.push('°'),
                        "p" => chars.push('±'),
                        "%" => chars.push('%'),
                        _ => chars.extend(['%', '%', code]),
                    }
                }
            } else {
                chars.push(c);
            }
        } else {
            chars.push(c);
        }
    }
    chars.into_iter().collect()
}

/// `str.rstrip()` of Python.
fn rstrip(text: &str) -> &str {
    text.trim_end_matches(vecscribe_text::is_space)
}

/// `text_wrap`: the lines of an MTEXT, broken at its new lines and where they would be wider than the box.
fn text_wrap(text: &str, box_width: Option<f64>, width: impl Fn(&str) -> Option<f64>) -> Vec<String> {
    if text.is_empty() || is_blank(text) {
        return Vec::new();
    }
    // `re.split(r"(\n)")`, then `re.split(r"(\s+)")`: runs of space and of the rest, the new line on its own
    let mut tokens: Vec<String> = Vec::new();
    for c in text.chars() {
        let space = vecscribe_text::is_space(c);
        match tokens.last_mut() {
            Some(last)
                if c != '\n'
                    && !last.starts_with('\n')
                    && last.chars().next().is_some_and(|f| vecscribe_text::is_space(f) == space) =>
            {
                last.push(c);
            }
            _ => tokens.push(c.to_string()),
        }
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut just_wrapped = false;
    for t in tokens {
        let on_first_line = lines.is_empty();
        if t == "\n" && just_wrapped {
            continue;
        }
        just_wrapped = false;
        if t == "\n" {
            lines.push(rstrip(&current).to_owned());
            current.clear();
        } else if is_blank(&t) {
            if !current.is_empty() || on_first_line {
                current.push_str(&t);
            }
        } else if box_width.is_some_and(|b| width(&format!("{current}{t}")).unwrap_or(0.0) > b) {
            if current.is_empty() {
                current.push_str(&t);
            } else {
                lines.push(rstrip(&current).to_owned());
                current = t;
                just_wrapped = true;
            }
        } else {
            current.push_str(&t);
        }
    }
    if !current.is_empty() && !is_blank(&current) {
        lines.push(rstrip(&current).to_owned());
    }
    lines
}

/// `DXF_MTEXT_ALIGNMENT_TO_ALIGNMENT`.
fn mtext_placing(attachment_point: i64) -> Option<(HAlign, VAlign)> {
    let h = match (attachment_point - 1).rem_euclid(3) {
        0 => HAlign::Left,
        1 => HAlign::Center,
        _ => HAlign::Right,
    };
    let v = match attachment_point {
        1..=3 => VAlign::Top,
        4..=6 => VAlign::LowerCaseCenter,
        7..=9 => VAlign::Bottom,
        _ => return None,
    };
    Some((h, v))
}

/// `MText.get_rotation`, in degrees.
fn mtext_rotation(mtext: &MText) -> f64 {
    match mtext.text_direction {
        Some(v) => v.y.atan2(v.x) * RAD2DEG,
        None => mtext.rotation.unwrap_or(0.0),
    }
}

/// `simplified_text_chunks` of a simple MTEXT: its lines, the transformation of each, and the height of capitals.
///
/// # Errors
/// What ezdxf raises: a `KeyError` for a point of attachment it does not know.
pub fn mtext_chunks(mtext: &MText) -> Result<(Vec<(String, Matrix44)>, f64), String> {
    let alignment = mtext_placing(mtext.attachment_point).ok_or_else(|| mtext.attachment_point.to_string())?;
    let box_width = mtext.width.filter(|w| *w != 0.0);
    let cap_height = if mtext.char_height > 1e-9 { mtext.char_height } else { 2.5 };
    let lines = text_wrap(&fast_plain_mtext(&mtext.text), box_width, |s| line_width(s, cap_height));
    let line_spacing = cap_height * (5.0 / 3.0) * mtext.line_spacing_factor;
    let widths: Vec<Option<f64>> = lines.iter().map(|l| line_width(l, cap_height)).collect();
    let ((minus_ax, minus_ay), starts) = apply_alignment(alignment, &widths, line_spacing, box_width, measurements(cap_height));
    let rotation = Matrix44::axis_rotate(crate::math::Z_AXIS, mtext_rotation(mtext) * DEG2RAD);
    let scale_y = sign(mtext.extrusion.z);
    let extra = if scale_y == 1.0 { Matrix44::IDENTITY } else { Matrix44::scale(1.0, scale_y, 1.0) };
    let insert = mtext.insert;
    let whole = Matrix44::translate(minus_ax, minus_ay, 0.0)
        .then(&extra)
        .then(&rotation)
        .then(&Matrix44::translate(insert.x, insert.y, insert.z));
    let chunks =
        lines.into_iter().zip(starts).map(|(line, (x, y))| (line, Matrix44::translate(x, y, 0.0).then(&whole))).collect();
    Ok((chunks, cap_height))
}

/// `is_spatial_text`: written out of the plane of the drawing.
#[must_use]
pub fn is_spatial(extrusion: Vec3) -> bool {
    extrusion.x != 0.0 || extrusion.y != 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_codes_become_letters() {
        assert_eq!(plain_text("%%c10 %%D %%p1 100%%% %%uA%%u"), "Ø10 ° ±1 100% A");
        assert_eq!(plain_text("50%%"), "50");
        assert_eq!(plain_text("a^Jb^"), "ab");
        assert_eq!(plain_text("x^ y"), "x^y");
    }

    #[test]
    fn mtext_codes_are_dropped() {
        assert_eq!(fast_plain_mtext("{\\H1.5x;big} and \\Lunder\\l, \\S1/2;"), "big and under, 1/2");
        assert_eq!(fast_plain_mtext("a\\Pb%%d"), "a\nb°");
        assert_eq!(fast_plain_mtext("\\S1/2"), "1/2\\S1/2");
    }

    #[test]
    fn lines_wrap_like_autocad() {
        let width = |s: &str| (!is_blank(s)).then(|| s.chars().count() as f64);
        assert_eq!(text_wrap("aa bb cc", Some(5.0), width), ["aa bb", "cc"]);
        assert_eq!(text_wrap("  aa\n\nbb ", None, width), ["  aa", "", "bb"]);
    }

    #[test]
    fn control_characters_are_replaced() {
        assert_eq!(prepare_string_for_rendering("a\tb\u{1}", false), "a?b?");
        assert_eq!(prepare_string_for_rendering("a\tb\u{1}", true), "a        b▯");
    }
}
