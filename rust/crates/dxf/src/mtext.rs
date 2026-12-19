//! MTEXT with its codes of formatting and its columns: how ezdxf reads it (`MTextParser`, `MTextColumns`), lays it
//! out (`AbstractMTextRenderer`, `complex_mtext_renderer`) and scales it.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use vecscribe_geometry::python;

use crate::doc::{Data, Doc, Entity, MText, Style, f, i, p, s};
use crate::loader::{StructureError, Tag, Tags};
use crate::math::{Matrix44, NULLVEC, Vec3, X_AXIS, Z_AXIS};
use crate::path::Ocs;
use crate::text::{caret_decode, fast_plain_mtext, font_width, space_width};
use crate::text_layout::{
    Align, Background, Block, CONTINUE, Cell, CellAlign, Draw, Fraction, Glue, Layout, LayoutError, OVERLINE, Paragraph,
    STRIKE_THROUGH, Stacking, TabKind, TabStop, UNDERLINE, Word,
};

/// An exception of Python: its name and its message.
pub type Fail = (String, String);

fn fail<T>(name: &str, message: impl Into<String>) -> Result<T, Fail> {
    Err((name.to_owned(), message.into()))
}

/// `ZeroDivisionError` of the vectors of ezdxf, for one without a length.
pub fn divided(v: Vec3) -> Result<Vec3, Fail> {
    if v.magnitude() == 0.0 { fail("ZeroDivisionError", "float division") } else { Ok(v) }
}

/// `valid_text_height`.
fn valid_height(height: f64) -> f64 {
    if height > 1e-9 { height } else { 2.5 }
}

// ---- columns ---- //

/// `MTextColumns`: what its drawing needs of them.
#[derive(Debug, Clone, PartialEq)]
pub struct Columns {
    pub count: i64,
    pub defined_height: f64,
    pub width: f64,
    pub gutter_width: f64,
    pub heights: Vec<f64>,
    /// Before R2018 every column is an MTEXT of its own: their handles, and then they.
    pub linked_handles: Vec<String>,
    pub linked: Vec<MText>,
}

impl Default for Columns {
    fn default() -> Self {
        Self {
            count: 1,
            defined_height: 0.0,
            width: 0.0,
            gutter_width: 0.0,
            heights: Vec::new(),
            linked_handles: Vec::new(),
            linked: Vec::new(),
        }
    }
}

impl Columns {
    /// `transform`, without the columns linked.
    pub fn scale(&mut self, hscale: f64, vscale: f64) {
        self.width *= hscale;
        self.gutter_width *= hscale;
        self.defined_height *= vscale;
        for h in &mut self.heights {
            *h *= vscale;
        }
    }

    /// `column_heights`: none for a height that grows with the text.
    fn column_heights(&self) -> Vec<Option<f64>> {
        if let Some((_, heights)) = self.heights.split_last() {
            return heights.iter().map(|h| Some(*h)).chain([None]).collect();
        }
        let height = self.defined_height.abs();
        if height < 1e-6 { vec![None] } else { vec![Some(height); usize::try_from(self.count).unwrap_or(0)] }
    }
}

/// `load_columns_from_embedded_object`: the columns since R2018, and what the MTEXT itself leaves out.
pub fn columns_from_embedded(m: &mut MText, object: &[Tag], has_insert: bool) -> Columns {
    let mut c = Columns::default();
    let mut total_width = 0.0;
    let (has_direction, has_width) = (m.text_direction.is_some(), m.width.is_some());
    for tag in object {
        match tag.code {
            10 if !has_direction => {
                m.text_direction = Some(not_null(p(tag), X_AXIS));
                m.rotation = None;
            }
            11 if !has_insert => m.insert = p(tag),
            40 if !has_width => m.width = Some(f(tag)),
            41 => {
                c.defined_height = f(tag);
                m.defined_height = Some(f(tag));
            }
            42 => total_width = f(tag),
            44 => c.width = f(tag),
            45 => c.gutter_width = f(tag),
            72 => c.count = i(tag),
            46 => c.heights.push(f(tag)),
            _ => {}
        }
    }
    if c.count == 0 {
        if !c.heights.is_empty() {
            c.count = i64::try_from(c.heights.len()).unwrap_or(0);
        } else if total_width > 0.0 {
            let wg = (c.width + c.gutter_width).abs();
            if wg > 1e-6 {
                c.count = ((total_width + c.gutter_width) / wg).round_ties_even() as i64;
            }
        }
    }
    c
}

/// `find_begin_and_end_of_encoded_xdata_tags`: the tags from the one of the beginning to the one of the end. `Err`
/// for one of the two alone.
fn encoded<'a>(name: &str, tags: &'a [Tag]) -> Result<Option<&'a [Tag]>, String> {
    let (begin, end) = (format!("{name}_BEGIN"), format!("{name}_END"));
    let mut start = None;
    for (index, tag) in tags.iter().enumerate().filter(|(_, t)| t.code == 1000) {
        if tag.text() == begin {
            start = Some(index);
        } else if tag.text() == end {
            return start
                .map(|s| Some(&tags[s..=index]))
                .ok_or_else(|| format!("Invalid XDATA structure: missing begin tag (1000, {begin})."));
        }
    }
    if start.is_some() { Err(format!("Invalid XDATA structure: missing end tag (1000, {end}).")) } else { Ok(None) }
}

/// The extended data of AutoCAD: the last one, where there are more.
fn acad(xdata: &[Tags]) -> Option<&Tags> {
    xdata.iter().rfind(|x| x.first().is_some_and(|t| t.text() == "ACAD"))
}

/// `load_columns_from_xdata`: the columns before R2018.
#[must_use]
pub fn columns_from_xdata(xdata: &[Tags]) -> Option<Columns> {
    let tags = acad(xdata)?;
    let info = encoded("ACAD_MTEXT_COLUMN_INFO", tags).ok()??;
    let mut c = Columns::default();
    let mut heights = 0;
    let mut code = None;
    for tag in &info[1..] {
        if heights != 0 {
            if tag.code == 1040 {
                c.heights.push(f(tag));
                heights -= 1;
                continue;
            }
            heights = 0;
        }
        let Some(group) = code.take() else {
            code = Some(if tag.code == 1000 { 0 } else { i(tag) });
            continue;
        };
        match group {
            76 => c.count = i(tag),
            48 => c.width = f(tag),
            49 => c.gutter_width = f(tag),
            50 => heights = i(tag),
            _ => {}
        }
    }
    if let Ok(Some(handles)) = encoded("ACAD_MTEXT_COLUMNS", tags) {
        c.linked_handles = handles.iter().filter(|t| t.code == 1005).map(s).collect();
    }
    if c.heights.is_empty()
        && let Ok(Some(height)) = encoded("ACAD_MTEXT_DEFINED_HEIGHT", tags)
    {
        c.defined_height = height.iter().filter(|t| t.code == 1040).map(f).next_back().unwrap_or(0.0);
    }
    Some(c)
}

/// An attribute of MTEXT by its group code; `false` for a code that is not one of them.
pub fn set_attribute(m: &mut MText, tag: &Tag) -> bool {
    match tag.code {
        10 => m.insert = p(tag),
        40 => m.char_height = f(tag),
        41 => m.width = Some(f(tag)),
        46 => m.defined_height = Some(f(tag)),
        71 => m.attachment_point = i(tag),
        72 => m.flow_direction = i(tag),
        7 => m.style = Some(s(tag)),
        210 => m.extrusion = p(tag),
        11 => m.text_direction = Some(p(tag)),
        50 => m.rotation = Some(f(tag)),
        73 => m.line_spacing_style = i(tag),
        44 => m.line_spacing_factor = f(tag),
        45 => m.box_fill_scale = Some(f(tag)),
        90 => m.bg_fill = i(tag),
        63 => m.bg_fill_color = Some(i(tag)),
        42 | 43 | 421 | 431 | 441 => {}
        _ => return false,
    }
    true
}

fn not_null(v: Vec3, default: Vec3) -> Vec3 {
    if NULLVEC.isclose(v, 1e-9, 1e-12) { default } else { v }
}

/// `EmbeddedMText`, the MTEXT in an ATTRIB or ATTDEF, as `virtual_mtext_entity` gives it: what is not valid is the
/// default.
#[must_use]
pub fn from_embedded(tags: &[Tag]) -> MText {
    let mut m = MText::default();
    let (mut content, mut tail) = (String::new(), String::new());
    for tag in tags {
        match tag.code {
            1 => tail = s(tag),
            3 => content.push_str(&s(tag)),
            _ => {
                set_attribute(&mut m, tag);
            }
        }
    }
    content.push_str(&tail);
    m.text = content.replace('\r', "").replace('\n', "\\P");
    if m.char_height <= 0.0 || m.char_height.is_nan() {
        m.char_height = 2.5;
    }
    if !(1..10).contains(&m.attachment_point) {
        m.attachment_point = 1;
    }
    m.line_spacing_factor = python::min(python::max(m.line_spacing_factor, 0.25), 4.0);
    m.extrusion = not_null(m.extrusion, Z_AXIS);
    m.text_direction = m.text_direction.map(|v| not_null(v, X_AXIS));
    m.bg_fill &= 1 + 2 + 16;
    m
}

/// What `virtual_mtext_entity` raises for an embedded MTEXT.
///
/// # Errors
/// `DXFValueError` for the name of a style or a colour that cannot be.
pub fn check_embedded(m: &MText) -> Result<(), Fail> {
    let invalid = |value: &str, name: &str| {
        fail("DXFValueError", format!("Invalid value {value} for attribute \"{name}\" in entity MTEXT(#None)."))
    };
    if let Some(style) = &m.style {
        let name = style.replace("\\U+", "").replace("\\M+", "");
        if name.contains(['<', '>', '/', '\\', '"', ':', ';', '?', '*', '=', '`']) {
            return invalid(style, "style");
        }
    }
    match m.bg_fill_color {
        Some(c) if !(0..=257).contains(&c) => invalid(&c.to_string(), "bg_fill_color"),
        _ => Ok(()),
    }
}

/// The second stage of loading (`MText.post_load_hook`): the frames AutoCAD drew around an MTEXT for older versions
/// are gone, and the columns that are MTEXT of their own are part of the first one.
///
/// # Errors
/// What ezdxf raises for a broken structure.
pub fn link(doc: &mut Doc) -> Result<(), StructureError> {
    let mut frames: HashSet<String> = HashSet::new();
    let mut wanted: HashSet<String> = HashSet::new();
    {
        let spaces = [&doc.modelspace, &doc.paperspace].into_iter().chain(doc.blocks.iter().map(|b| &b.entities));
        for e in spaces.flatten() {
            let Data::MText(m) = &e.data else { continue };
            if let Some(tags) = acad(&e.xdata)
                && let Some(borders) = encoded("ACAD_MTEXT_TEXT_BORDERS", tags).map_err(StructureError)?
            {
                frames.extend(borders.iter().filter(|t| t.code == 1005).map(s));
            }
            if let Some(c) = &m.columns {
                wanted.extend(c.linked_handles.iter().cloned());
            }
        }
    }
    if !frames.is_empty() {
        for space in spaces(doc) {
            space.retain(|e| !frames.contains(&e.handle));
        }
    }
    if doc.version.as_str() >= "AC1032" || wanted.is_empty() {
        return Ok(());
    }
    let mut found: HashMap<String, MText> = HashMap::new();
    for e in spaces(doc).into_iter().flat_map(|space| space.iter()) {
        if let Data::MText(m) = &e.data
            && wanted.contains(&e.handle)
        {
            found.insert(e.handle.clone(), MText { columns: None, ..m.clone() });
        }
    }
    for space in spaces(doc) {
        let mut unlinked: Vec<String> = Vec::new();
        for e in space.iter_mut() {
            let Data::MText(MText { columns: Some(c), .. }) = &mut e.data else { continue };
            for handle in std::mem::take(&mut c.linked_handles) {
                if let Some(m) = found.get(&handle) {
                    c.linked.push(m.clone());
                    unlinked.push(handle);
                }
            }
        }
        for handle in unlinked {
            let index = space
                .iter()
                .position(|e| e.handle == handle)
                .ok_or_else(|| StructureError("list.remove(x): x not in list".to_owned()))?;
            space.remove(index);
        }
    }
    Ok(())
}

/// The entities of the layouts and blocks.
fn spaces(doc: &mut Doc) -> Vec<&mut Vec<Entity>> {
    let Doc { modelspace, paperspace, blocks, .. } = doc;
    [modelspace, paperspace].into_iter().chain(blocks.iter_mut().map(|b| &mut b.entities)).collect()
}

// ---- heights scaled ---- //

/// A number as `f"{value:.3g}"`.
fn three_digits(value: f64) -> String {
    if !value.is_finite() {
        return if value.is_nan() { "nan" } else { "inf" }.to_owned();
    }
    let trim = |digits: &str| {
        if digits.contains('.') { digits.trim_end_matches('0').trim_end_matches('.').to_owned() } else { digits.to_owned() }
    };
    let shown = format!("{value:.2e}");
    let (digits, exponent) = shown.split_once('e').unwrap_or((&shown, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-4..3).contains(&exponent) {
        let places = usize::try_from(2 - exponent).unwrap_or(0);
        trim(&format!("{value:.places$}"))
    } else {
        format!("{}e{}{:02}", trim(digits), if exponent < 0 { '-' } else { '+' }, exponent.abs())
    }
}

/// `scale_mtext_inline_commands`: the absolute heights among the codes.
#[must_use]
pub fn scale_heights(content: &str, factor: f64) -> String {
    let factor = factor.abs();
    let mut parts = content.split("\\H");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        out.push_str("\\H");
        let end = part.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(part.len());
        let (number, rest) = part.split_at(end);
        if rest.starts_with('x') {
            out.push_str(number);
        } else if let Ok(height) = number.parse::<f64>() {
            out.push_str(&three_digits(height * factor));
        }
        out.push_str(rest);
    }
    out
}

// ---- the codes ---- //

/// The decimal digits of Unicode 15.1: where each ten of them begin.
const DIGITS: [u32; 68] = [
    0x30, 0x660, 0x6f0, 0x7c0, 0x966, 0x9e6, 0xa66, 0xae6, 0xb66, 0xbe6, 0xc66, 0xce6, 0xd66, 0xde6, 0xe50, 0xed0, 0xf20, 0x1040,
    0x1090, 0x17e0, 0x1810, 0x1946, 0x19d0, 0x1a80, 0x1a90, 0x1b50, 0x1bb0, 0x1c40, 0x1c50, 0xa620, 0xa8d0, 0xa900, 0xa9d0,
    0xa9f0, 0xaa50, 0xabf0, 0xff10, 0x104a0, 0x10d30, 0x11066, 0x110f0, 0x11136, 0x111d0, 0x112f0, 0x11450, 0x114d0, 0x11650,
    0x116c0, 0x11730, 0x118e0, 0x11950, 0x11c50, 0x11d50, 0x11da0, 0x11f50, 0x16a60, 0x16ac0, 0x16b50, 0x1d7ce, 0x1d7d8, 0x1d7e2,
    0x1d7ec, 0x1d7f6, 0x1e140, 0x1e2f0, 0x1e4f0, 0x1e950, 0x1fbf0,
];

/// `\d` of the regular expressions of Python, as a plain digit.
fn digit(c: char) -> Option<char> {
    let code = u32::from(c);
    let start = DIGITS[DIGITS.partition_point(|&d| d <= code).checked_sub(1)?];
    char::from_digit(code - start, 10)
}

/// `TextScanner`.
struct Scanner {
    text: Vec<char>,
    index: usize,
}

impl Scanner {
    fn peek(&self, offset: usize) -> Option<char> {
        self.text.get(self.index + offset).copied()
    }

    fn get(&mut self) -> Option<char> {
        let c = self.peek(0);
        self.index += usize::from(c.is_some());
        c
    }

    const fn has_data(&self) -> bool {
        self.index < self.text.len()
    }

    /// Digits from an offset on, plain, and how many.
    fn digits(&self, from: usize, out: &mut String) -> usize {
        let digits: String = (from..).map_while(|k| self.peek(k).and_then(digit)).collect();
        out.push_str(&digits);
        digits.len()
    }

    /// `RE_FLOAT`: a number, taken from the text.
    fn number(&mut self) -> Option<f64> {
        let mut number = String::new();
        let mut end = 0;
        if let Some(sign @ ('+' | '-')) = self.peek(0) {
            number.push(sign);
            end = 1;
        }
        let whole = self.digits(end, &mut number);
        end += whole;
        if self.peek(end) == Some('.') {
            number.push('.');
            let parts = self.digits(end + 1, &mut number);
            if whole + parts == 0 {
                return None;
            }
            end += 1 + parts;
        } else if whole == 0 {
            return None;
        }
        if matches!(self.peek(end), Some('e' | 'E')) {
            let mut exponent = "e".to_owned();
            let mut start = end + 1;
            if let Some(sign @ ('+' | '-')) = self.peek(start) {
                exponent.push(sign);
                start += 1;
            }
            let digits = self.digits(start, &mut exponent);
            if digits > 0 {
                number.push_str(&exponent);
                end = start + digits;
            }
        }
        self.index += end;
        Some(number.parse().unwrap_or(f64::NAN))
    }

    /// `parse_float_value_or_factor`.
    fn value_or_factor(&mut self, value: f64) -> f64 {
        let Some(number) = self.number() else { return value };
        if self.peek(0) == Some('x') {
            self.index += 1;
            value * number.abs()
        } else {
            number.abs()
        }
    }

    /// `extract_expression`: to the next semicolon, which is gone too.
    fn expression(&mut self, escape: bool) -> Vec<char> {
        let rest = self.text.get(self.index..).unwrap_or_default();
        let mut end = 0;
        while end < rest.len() && rest[end] != ';' {
            end += if escape && rest[end] == '\\' && rest.get(end + 1) == Some(&';') { 2 } else { 1 };
        }
        let found = rest[..end.min(rest.len())].to_vec();
        self.index += found.len() + 1;
        found
    }

    /// `consume_optional_terminator`.
    fn terminator(&mut self) {
        if self.peek(0) == Some(';') {
            self.index += 1;
        }
    }

    fn commas(&mut self) {
        while self.peek(0) == Some(',') {
            self.index += 1;
        }
    }
}

/// A tab stop of the codes, in heights of capitals; a right or a centred one may lack its number.
#[derive(Debug, Clone, Copy, PartialEq)]
struct CodeStop {
    kind: TabKind,
    pos: Option<f64>,
}

/// `MTextContext`, without colours and the font: neither changes what the pen draws.
#[derive(Debug, Clone, PartialEq)]
struct Context {
    /// Underline, strike through and overline.
    stroke: u8,
    continue_stroke: bool,
    align: CellAlign,
    cap_height: f64,
    width_factor: f64,
    oblique: f64,
    paragraph: Align,
    /// `indent`, `left` and `right`, in heights of capitals.
    indent: (f64, f64, f64),
    tab_stops: Vec<CodeStop>,
}

/// `TokenType`.
#[derive(Debug, Clone, PartialEq)]
enum Token {
    Word(String),
    /// What is over the line, under it, and how they are stacked: nothing for one part alone.
    Stack(String, String, Option<char>),
    Space,
    NoBreak,
    Tab,
    Paragraph,
    Column,
    WrapAtDimline,
}

/// `MTextParser`.
struct Parser {
    scanner: Scanner,
    ctx: Rc<Context>,
    stack: Vec<Rc<Context>>,
    continue_stroke: bool,
    followup: Option<Token>,
}

impl Parser {
    fn new(content: &str, ctx: Rc<Context>) -> Self {
        let scanner = Scanner { text: caret_decode(content).chars().collect(), index: 0 };
        Self { scanner, ctx, stack: Vec::new(), continue_stroke: false, followup: None }
    }

    /// `word_and_token`.
    fn word_and(&mut self, word: String, token: Token) -> Token {
        self.scanner.index += 1;
        if word.is_empty() {
            return token;
        }
        self.followup = Some(token);
        Token::Word(word)
    }

    /// The next token; none at the end.
    fn next(&mut self) -> Result<Option<Token>, Fail> {
        if let Some(token) = self.followup.take() {
            return Ok(Some(token));
        }
        let mut word = String::new();
        while self.scanner.has_data() {
            let mut escape = false;
            let mut letter = self.scanner.peek(0);
            if letter == Some('\\') {
                if matches!(self.scanner.peek(1), None | Some('\\' | '{' | '}')) {
                    escape = true;
                    self.scanner.index += 1;
                    letter = self.scanner.peek(0);
                } else {
                    if !word.is_empty() {
                        return Ok(Some(Token::Word(word)));
                    }
                    self.scanner.index += 1;
                    let Some(command) = self.scanner.get() else { continue };
                    match command {
                        '~' => return Ok(Some(Token::NoBreak)),
                        'P' => return Ok(Some(Token::Paragraph)),
                        'N' => return Ok(Some(Token::Column)),
                        'X' => return Ok(Some(Token::WrapAtDimline)),
                        'S' => return self.stacking().map(Some),
                        _ => {
                            if !self.properties(command)? {
                                word.push('\\');
                                word.push(command);
                            }
                        }
                    }
                    continue;
                }
            }
            // a backslash at the end is a space
            let mut letter = letter.unwrap_or(' ');
            if letter < ' ' {
                match letter {
                    '\t' => return Ok(Some(self.word_and(word, Token::Tab))),
                    '\n' => return Ok(Some(self.word_and(word, Token::Paragraph))),
                    _ => letter = ' ',
                }
            } else if letter == '%' && self.scanner.peek(1) == Some('%') {
                let special = match self.scanner.peek(2) {
                    Some('c' | 'C') => Some('Ø'),
                    Some('d' | 'D') => Some('°'),
                    Some('p' | 'P') => Some('±'),
                    Some('%') => Some('%'),
                    _ => None,
                };
                if let Some(special) = special {
                    self.scanner.index += 2;
                    letter = special;
                }
            }
            if letter == ' ' {
                return Ok(Some(self.word_and(word, Token::Space)));
            }
            if !escape && matches!(letter, '{' | '}') {
                if !word.is_empty() {
                    return Ok(Some(Token::Word(word)));
                }
                self.scanner.index += 1;
                if letter == '{' {
                    self.stack.push(Rc::clone(&self.ctx));
                } else if let Some(ctx) = self.stack.pop() {
                    self.ctx = ctx;
                }
                continue;
            }
            self.scanner.index += 1;
            word.push(letter);
        }
        Ok((!word.is_empty()).then_some(Token::Word(word)))
    }

    /// `parse_stacking`.
    fn stacking(&mut self) -> Result<Token, Fail> {
        let expression = self.scanner.expression(true);
        let (mut upper, mut lower, mut kind) = (String::new(), String::new(), None);
        let mut chars = expression.into_iter().map(|c| if c < ' ' { ' ' } else { c });
        while let Some(mut c) = chars.next() {
            let escape = c == '\\';
            if escape {
                let Some(next) = chars.next() else {
                    return fail("TypeError", "ord() expected a character, but string of length 0 found");
                };
                c = next;
            }
            if kind.is_some() {
                lower.push(c);
            } else if !escape && matches!(c, '^' | '/' | '#') {
                kind = Some(c);
            } else {
                upper.push(c);
            }
        }
        Ok(Token::Stack(upper, lower, kind))
    }

    /// `parse_properties`; `false` for a command that is none.
    fn properties(&mut self, command: char) -> Result<bool, Fail> {
        let mut ctx = (*self.ctx).clone();
        let scanner = &mut self.scanner;
        let mut stroke = |bit: u8, on: bool| {
            if on {
                ctx.stroke |= bit;
                self.continue_stroke = true;
            } else {
                ctx.stroke &= !bit;
                if ctx.stroke == 0 {
                    self.continue_stroke = false;
                }
            }
        };
        match command {
            'L' => stroke(UNDERLINE, true),
            'l' => stroke(UNDERLINE, false),
            'O' => stroke(OVERLINE, true),
            'o' => stroke(OVERLINE, false),
            'K' => stroke(STRIKE_THROUGH, true),
            'k' => stroke(STRIKE_THROUGH, false),
            'A' => {
                ctx.align = match scanner.get() {
                    None => return fail("ValueError", "invalid literal for int() with base 10: ''"),
                    Some('1') => CellAlign::Center,
                    Some('2') => CellAlign::Top,
                    _ => CellAlign::Bottom,
                };
                scanner.terminator();
            }
            'C' | 'c' => {
                scanner.index += scanner.digits(0, &mut String::new());
                scanner.terminator();
            }
            'H' => {
                ctx.cap_height = scanner.value_or_factor(ctx.cap_height);
                scanner.terminator();
            }
            'W' => {
                ctx.width_factor = scanner.value_or_factor(ctx.width_factor);
                scanner.terminator();
            }
            'T' => {
                // the tracking of letters is not drawn
                scanner.value_or_factor(1.0);
                scanner.terminator();
            }
            'Q' => {
                ctx.oblique = scanner.number().unwrap_or(ctx.oblique);
                scanner.terminator();
            }
            'p' => {
                let expression = scanner.expression(false);
                paragraph_properties(&mut ctx, Scanner { text: expression, index: 0 });
            }
            'f' | 'F' => {
                scanner.expression(false);
            }
            _ => return Ok(false),
        }
        ctx.continue_stroke = self.continue_stroke;
        self.ctx = Rc::new(ctx);
        Ok(true)
    }
}

/// `parse_paragraph_properties`.
fn paragraph_properties(ctx: &mut Context, mut scanner: Scanner) {
    fn number(scanner: &mut Scanner) -> Option<f64> {
        let number = scanner.number();
        if number.is_some() {
            scanner.commas();
        }
        number
    }
    while let Some(command) = scanner.get() {
        match command {
            'i' => ctx.indent.0 = number(&mut scanner).unwrap_or(0.0),
            'l' => ctx.indent.1 = number(&mut scanner).unwrap_or(0.0),
            'r' => ctx.indent.2 = number(&mut scanner).unwrap_or(0.0),
            'q' => {
                ctx.paragraph = match scanner.get() {
                    Some('r') => Align::Right,
                    Some('c') => Align::Center,
                    Some('j' | 'd') => Align::Justified,
                    _ => Align::Left,
                };
                scanner.commas();
            }
            't' => {
                ctx.tab_stops.clear();
                while let Some(c) = scanner.peek(0) {
                    let kind = match c {
                        'r' => TabKind::Right,
                        'c' => TabKind::Center,
                        _ => {
                            if let Some(pos) = number(&mut scanner) {
                                ctx.tab_stops.push(CodeStop { kind: TabKind::Left, pos: Some(pos) });
                            } else {
                                scanner.index += 1;
                            }
                            continue;
                        }
                    };
                    scanner.index += 1;
                    let pos = number(&mut scanner);
                    ctx.tab_stops.push(CodeStop { kind, pos });
                }
            }
            _ => {}
        }
    }
}

// ---- the layout ---- //

/// Why nothing is drawn.
#[derive(Debug)]
pub enum Stop {
    /// `LayoutError`: the entity is left out.
    Layout,
    /// What stops the drawing.
    Fail(Fail),
}

impl From<LayoutError> for Stop {
    fn from(_: LayoutError) -> Self {
        Self::Layout
    }
}

impl From<Fail> for Stop {
    fn from(fail: Fail) -> Self {
        Self::Fail(fail)
    }
}

/// `has_inline_formatting_codes`.
#[must_use]
pub fn has_codes(text: &str) -> bool {
    text.replace("\\P", "").replace("\\~", "").contains('\\')
}

/// `MText.get_text_direction`.
fn text_direction(m: &MText) -> Vec3 {
    match (m.text_direction, m.rotation) {
        (Some(v), _) => v,
        (None, Some(rotation)) => Ocs::new(m.extrusion).to_wcs(Vec3::from_deg_angle(rotation, 1.0)),
        (None, None) => X_AXIS,
    }
}

/// `MText.ucs().matrix`.
fn ucs(m: &MText) -> Result<Matrix44, Fail> {
    let direction = text_direction(m);
    let ux = divided(direction)?.normalize(1.0);
    let uz = divided(m.extrusion)?.normalize(1.0);
    let uy = divided(m.extrusion.cross(direction))?.normalize(1.0);
    Ok(Matrix44::ucs(ux, uy, uz, m.insert))
}

/// The width of `estimate_mtext_extents`.
fn estimated_width(m: &MText, style: Option<&Style>) -> Result<f64, Fail> {
    let (cap_height, width_factor) = style.map_or((m.char_height, 1.0), |s| {
        let height = [m.char_height, s.height].into_iter().find(|h| *h != 0.0).unwrap_or(1.0);
        (height, s.width)
    });
    let column = m.width.unwrap_or(0.0);
    let mut widest = 0.0;
    for line in fast_plain_mtext(&m.text).split('\n') {
        let mut width = font_width(line, cap_height, width_factor);
        if width == 0.0 && !line.is_empty() {
            width = line.chars().count() as f64 * space_width(cap_height, width_factor);
        }
        if column > 0.0 {
            if (width / column).is_infinite() {
                return fail("OverflowError", "cannot convert float infinity to integer");
            }
            width = python::min(width, column);
        }
        widest = python::max(widest, width);
    }
    Ok(widest * 1.01)
}

/// `AbstractMTextRenderer.layout_engine` at its work.
struct Engine {
    layout: Layout,
    cells: Vec<Cell>,
    ctx: Rc<Context>,
    cap_height: f64,
    line_spacing: f64,
    width: f64,
    default_stops: Vec<TabStop>,
}

impl Engine {
    /// `make_tab_stops`.
    fn tab_stops(&self) -> Result<Vec<TabStop>, Fail> {
        let mut stops = Vec::new();
        for stop in &self.ctx.tab_stops {
            let Some(value) = stop.pos else { return fail("ValueError", "could not convert string to float: ''") };
            let pos = value * self.cap_height;
            if pos < self.width {
                stops.push(TabStop { pos, kind: stop.kind });
            }
        }
        let last = stops.last().map_or(0.0, |s| s.pos);
        stops.extend(self.default_stops.iter().filter(|s| s.pos > last));
        Ok(stops)
    }

    /// `append_paragraph`.
    fn append_paragraph(&mut self) -> Result<(), Stop> {
        let block = if self.cells.is_empty() {
            Block::Empty { height: self.ctx.cap_height, line_spacing: self.line_spacing }
        } else {
            let (indent, left, right) = self.ctx.indent;
            let (left, right) = (left * self.cap_height, right * self.cap_height);
            let first = left + indent * self.cap_height;
            let cells = std::mem::take(&mut self.cells);
            Block::Paragraph(Paragraph::new(
                cells,
                self.ctx.paragraph,
                (first, left, right),
                self.line_spacing,
                self.tab_stops()?,
            ))
        };
        Ok(self.layout.append(block)?)
    }

    fn glue(&self) -> Glue {
        Glue::new(space_width(self.ctx.cap_height, self.ctx.width_factor))
    }

    /// `word`.
    fn word(&self, text: String) -> Word {
        let c = &self.ctx;
        Word {
            width: font_width(&text, c.cap_height, c.width_factor),
            height: c.cap_height,
            align: c.align,
            stroke: c.stroke | if c.continue_stroke { CONTINUE } else { 0 },
            width_factor: c.width_factor,
            oblique: c.oblique,
            text,
        }
    }

    /// A word or a fraction: nothing breaks it from the one before.
    fn content(&mut self, cell: Cell) {
        if self.cells.last().is_some_and(Cell::is_content) {
            self.cells.push(Cell::NoBreak(Glue::none()));
        }
        self.cells.push(cell);
    }
}

/// `complex_mtext_renderer`: what is drawn of an MTEXT of a colour and a text style (none for one that belongs to
/// no document).
///
/// # Errors
/// `LayoutError`, which leaves the entity out, and the exceptions of ezdxf.
pub fn draw(m: &MText, color: i64, style: Option<&Style>) -> Result<Vec<Draw>, Stop> {
    let attachment = m.attachment_point;
    if !(1..10).contains(&attachment) {
        return Err(Stop::Fail(("ValueError".to_owned(), format!("{attachment} is not a valid LayoutAlignment"))));
    }
    let background = if m.bg_fill == 0 {
        Background::default()
    } else {
        let offset = m.char_height * (m.box_fill_scale.unwrap_or(1.5) - 1.0);
        Background { offset, fill: true, frame: m.bg_fill & 16 != 0 }
    };
    let mut width = m.width.unwrap_or(0.0);
    if width < 1e-6 {
        width = estimated_width(m, style)?;
    }
    let cap_height = valid_height(m.char_height);
    // `make_default_tab_stops`
    let step = 4.0 * cap_height;
    let default_stops = std::iter::successors(Some(step), |pos| Some(pos + step))
        .take_while(|pos| *pos < width)
        // Python goes on until its memory ends
        .take(1_000_000)
        .map(|pos| TabStop { pos, kind: TabKind::Left })
        .collect();
    let mut layout = Layout::new(width, background);
    let mut content = m.text.clone();
    if let Some(columns) = &m.columns {
        for height in columns.column_heights() {
            layout.append_column(columns.width, height, columns.gutter_width);
        }
        columns.linked.iter().for_each(|c| content.push_str(&c.text));
    } else {
        layout.append_column(0.0, None, 0.0);
    }
    if !(0..=256).contains(&color) {
        return Err(Stop::Fail(("ValueError".to_owned(), "aci not in range[0,256]".to_owned())));
    }
    let ctx = Rc::new(Context {
        stroke: 0,
        continue_stroke: false,
        align: CellAlign::Bottom,
        cap_height,
        width_factor: style.map_or(1.0, |s| s.width),
        oblique: style.map_or(0.0, |s| s.oblique),
        paragraph: match attachment % 3 {
            1 => Align::Left,
            2 => Align::Center,
            _ => Align::Right,
        },
        indent: (0.0, 0.0, 0.0),
        tab_stops: Vec::new(),
    });
    let mut parser = Parser::new(&content, Rc::clone(&ctx));
    let line_spacing = m.line_spacing_factor;
    let mut engine = Engine { layout, cells: Vec::new(), ctx, cap_height, line_spacing, width, default_stops };
    while let Some(token) = parser.next()? {
        engine.ctx = Rc::clone(&parser.ctx);
        match token {
            Token::Paragraph => engine.append_paragraph()?,
            Token::Column => {
                engine.append_paragraph()?;
                engine.layout.next_column()?;
            }
            Token::Space => engine.cells.push(Cell::Space(engine.glue())),
            Token::NoBreak => engine.cells.push(Cell::NoBreak(engine.glue())),
            Token::Tab => engine.cells.push(Cell::Tab(engine.glue())),
            Token::WrapAtDimline => {}
            Token::Word(word) => engine.content(Cell::Word(Box::new(engine.word(word)))),
            Token::Stack(upper, lower, kind) => {
                let upper = engine.word(upper);
                let stacking = match kind {
                    None => {
                        engine.content(Cell::Word(Box::new(upper)));
                        continue;
                    }
                    Some('^') => Stacking::Over,
                    Some('#') => Stacking::Slanted,
                    Some(_) => Stacking::Line,
                };
                let lower = engine.word(lower);
                engine.content(Cell::Fraction(Box::new(Fraction::new(upper, lower, stacking))));
            }
        }
    }
    if !engine.cells.is_empty() {
        engine.append_paragraph()?;
    }
    Ok(engine.layout.render(attachment, &ucs(m)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heights_are_scaled_as_python_writes_them() {
        for (content, factor, scaled) in [
            ("\\H2;x", 1.5, "\\H3;x"),
            ("\\H2x;x", 1.5, "\\H2x;x"),
            ("\\H0.0001;x", 0.01, "\\H1e-06;x"),
            ("\\H1234;x", 3.0, "\\H3.7e+03;x"),
            ("\\H1.2.3;x", 3.0, "\\H;x"),
            ("\\H", 3.0, "\\H"),
            ("\\H5", 0.5, "\\H2.5"),
            ("\\H99.95;", 1.0, "\\H100;"),
            ("\\H2.5;", 0.5, "\\H1.25;"),
            ("\\H1;", 1.125, "\\H1.12;"),
            ("\\H1;", 0.0, "\\H0;"),
            ("\\H1;", 1e300, "\\H1e+300;"),
            ("a\\H.5;b\\H4;", -2.0, "a\\H1;b\\H8;"),
        ] {
            assert_eq!(scale_heights(content, factor), scaled, "{content}");
        }
    }

    fn tokens(content: &str) -> Vec<Token> {
        let mtext = MText { text: content.to_owned(), ..MText::default() };
        let ctx = Rc::new(Context {
            stroke: 0,
            continue_stroke: false,
            align: CellAlign::Bottom,
            cap_height: mtext.char_height,
            width_factor: 1.0,
            oblique: 0.0,
            paragraph: Align::Left,
            indent: (0.0, 0.0, 0.0),
            tab_stops: Vec::new(),
        });
        let mut parser = Parser::new(content, ctx);
        std::iter::from_fn(|| parser.next().expect("codes")).collect()
    }

    #[test]
    fn codes_become_tokens() {
        let word = |w: &str| Token::Word(w.to_owned());
        assert_eq!(tokens("a\\zb\\yc d"), [word("a"), word("\\zb"), word("\\yc"), Token::Space, word("d")]);
        assert_eq!(tokens("%%c%%"), [word("Ø%%")]);
        assert_eq!(tokens("\\"), [Token::Space]);
        assert_eq!(tokens("\\S1^ 2;"), [Token::Stack("1".to_owned(), "2".to_owned(), Some('^'))]);
        assert_eq!(tokens("\\S\\;"), [Token::Stack(";".to_owned(), String::new(), None)]);
        assert_eq!(tokens("{\\H2;a\\~b}\\P"), [word("a"), Token::NoBreak, word("b"), Token::Paragraph]);
    }

    #[test]
    fn digits_of_any_script_are_digits() {
        assert_eq!(digit('7'), Some('7'));
        assert_eq!(digit('٣'), Some('3'));
        assert_eq!(digit('x'), None);
        assert_eq!(digit('²'), None);
    }
}
