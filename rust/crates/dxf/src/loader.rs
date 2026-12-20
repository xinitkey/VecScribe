//! Tags of a DXF file as `ezdxf.recover` reads them: the lines in pairs, the text encoding the header names, the
//! small repairs it makes on the way, and its sections.

use std::borrow::Cow;

use vecscribe_geometry::python::{python_float, python_int, repr};

use crate::codepages::{PAGES, east_asian};

/// The value of a tag, typed by its group code as ezdxf types it.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Int(i64),
    Float(f64),
    /// A point of two or three coordinates; z is 0 where the file has none.
    Point([f64; 3]),
    /// Binary data.
    Binary(Vec<u8>),
}

/// One group code with its value.
#[derive(Debug, Clone, PartialEq)]
pub struct Tag {
    pub code: i32,
    pub value: Value,
}

impl Tag {
    /// The value as text, empty for other values.
    #[must_use]
    pub fn text(&self) -> &str {
        match &self.value {
            Value::Text(s) => s,
            _ => "",
        }
    }

    /// The value as a number.
    #[must_use]
    pub fn float(&self) -> Option<f64> {
        match self.value {
            Value::Float(f) => Some(f),
            Value::Int(i) => Some(i as f64),
            _ => None,
        }
    }

    /// The value as a whole number.
    #[must_use]
    pub fn int(&self) -> Option<i64> {
        match self.value {
            Value::Int(i) => Some(i),
            _ => None,
        }
    }

    /// The value as a point.
    #[must_use]
    pub fn point(&self) -> Option<[f64; 3]> {
        match self.value {
            Value::Point(p) => Some(p),
            _ => None,
        }
    }

    /// The value as Python writes it in a message.
    #[must_use]
    pub fn shown(&self) -> String {
        match &self.value {
            Value::Text(s) => s.clone(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => repr(*f),
            Value::Point([x, y, z]) => format!("({}, {}, {})", repr(*x), repr(*y), repr(*z)),
            Value::Binary(_) => String::new(),
        }
    }

    fn is(&self, code: i32, text: &str) -> bool {
        self.code == code && self.text() == text
    }
}

/// The tags of one entity, table entry or header, from its `(0, NAME)` tag on.
pub type Tags = Vec<Tag>;

/// The sections of a file, each as its entities.
#[derive(Debug, Default)]
pub struct Sections {
    pub header: Tags,
    pub tables: Vec<Tags>,
    pub blocks: Vec<Tags>,
    pub entities: Vec<Tags>,
    pub objects: Vec<Tags>,
    /// `$ACADVER`, `AC1009` when it has none.
    pub version: String,
}

/// The message of an `IndexError` of Python.
pub(crate) const OUT_OF_RANGE: &str = "list index out of range";

/// `DXFStructureError` and its kin: the message ezdxf gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StructureError(pub String);

impl std::fmt::Display for StructureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

const POINT_CODES: [i32; 20] = [10, 11, 12, 13, 14, 15, 16, 17, 18, 110, 111, 112, 210, 211, 212, 213, 1010, 1011, 1012, 1013];

fn is_point_code(code: i32) -> bool {
    POINT_CODES.contains(&code)
}

fn is_binary_code(code: i32) -> bool {
    (310..=319).contains(&code) || code == 1004
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Text,
    Int,
    Float,
}

/// `TYPE_TABLE` of ezdxf.
fn kind(code: i32) -> Kind {
    let float = (10..60).contains(&code)
        || (110..150).contains(&code)
        || (210..240).contains(&code)
        || (460..470).contains(&code)
        || (1010..1060).contains(&code);
    let int = (290..300).contains(&code)
        || (60..80).contains(&code)
        || (170..180).contains(&code)
        || (270..290).contains(&code)
        || (370..390).contains(&code)
        || (400..410).contains(&code)
        || (1060..1071).contains(&code)
        || (90..100).contains(&code)
        || (420..460).contains(&code)
        || code == 1071
        || (160..170).contains(&code);
    if float {
        Kind::Float
    } else if int {
        Kind::Int
    } else {
        Kind::Text
    }
}

/// A tag as it stands in the file.
struct RawTag<'d> {
    code: i32,
    value: Cow<'d, [u8]>,
}

/// `_search_int`: the first whole number in the text, `int(text)` when there is none.
fn search_int(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    for i in 0..b.len() {
        let sign = usize::from(matches!(b[i], b'+' | b'-'));
        let digits = b[i + sign..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            return s[i..i + sign + digits].parse().ok();
        }
    }
    python_int(s)
}

/// `_search_float`: the first number in the text (`[+-]?\d+(:?\.\d*)?(:?[eE][+-]?\d+)?`), `float(text)` when there
/// is none.
fn search_float(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let digits = |from: usize| b[from.min(b.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
    for i in 0..b.len() {
        let sign = usize::from(matches!(b[i], b'+' | b'-'));
        let whole = digits(i + sign);
        if whole == 0 {
            continue;
        }
        let mut end = i + sign + whole;
        // `(:?\.\d*)?`: an optional colon, then a point and figures
        let colon = usize::from(b.get(end) == Some(&b':'));
        if b.get(end + colon) == Some(&b'.') {
            end += colon + 1;
            end += digits(end);
        }
        let colon = usize::from(b.get(end) == Some(&b':'));
        if matches!(b.get(end + colon), Some(b'e' | b'E')) {
            let at = end + colon + 1;
            let sign = usize::from(matches!(b.get(at), Some(b'+' | b'-')));
            let figures = digits(at + sign);
            if figures > 0 {
                end = at + sign + figures;
            }
        }
        return python_float(&s[i..end]);
    }
    python_float(s)
}

/// `bytes_loader`: the lines in pairs, comments (999) left out; stops after `(0, EOF)`.
fn load_raw(data: &[u8]) -> (Vec<RawTag<'_>>, Option<StructureError>) {
    let mut lines = data.split_inclusive(|&b| b == b'\n');
    let mut tags = Vec::new();
    let mut line = 1;
    loop {
        let Some(code) = lines.next() else { return (tags, None) };
        let text = String::from_utf8_lossy(code);
        let code = match python_int(&text).or_else(|| search_int(&text)) {
            Some(c) => i32::try_from(c).unwrap_or(i32::MAX),
            None => {
                let shown: String = String::from_utf8_lossy(&code.iter().copied().filter(u8::is_ascii).collect::<Vec<u8>>())
                    .trim_end_matches(['\r', '\n'])
                    .to_owned();
                return (tags, Some(StructureError(format!("Invalid group code \"{shown}\" at line {line}."))));
            }
        };
        let Some(value) = lines.next() else { return (tags, None) };
        let mut end = value.len();
        while end > 0 && matches!(value[end - 1], b'\r' | b'\n') {
            end -= 1;
        }
        let value = &value[..end];
        let eof = code == 0 && value == b"EOF";
        if code != 999 {
            tags.push(RawTag { code, value: Cow::Borrowed(value) });
        }
        line += 2;
        if eof {
            return (tags, None);
        }
    }
}

/// `detect_encoding`: UTF-8 from R2007 on, else the code page of `$DWGCODEPAGE`, else cp1252. `None` when the file
/// names no version and no code page together, which is when ezdxf reads it all.
fn detect_encoding(tags: &[RawTag<'_>]) -> (String, bool) {
    let mut encoding: Option<String> = None;
    let mut version: Option<String> = None;
    let mut next = 0;
    for t in tags {
        if t.code == 9 {
            if *t.value == *b"$DWGCODEPAGE" {
                next = 1;
            } else if *t.value == *b"$ACADVER" {
                next = 2;
            }
        } else if t.code == 3 && next == 1 {
            let page = decode_page(&t.value, "1252");
            encoding = Some(PAGE_NAMES.iter().find(|p| page.ends_with(**p)).map_or("1252", |p| p).to_owned());
            next = 0;
        } else if t.code == 1 && next == 2 {
            version = Some(decode_page(&t.value, "1252"));
            next = 0;
        }
        if let (Some(e), Some(v)) = (&encoding, &version) {
            let utf8 = v.as_str() >= "AC1021";
            return (if utf8 { "utf8".to_owned() } else { e.clone() }, true);
        }
    }
    ("1252".to_owned(), false)
}

/// The code pages of `codepage_to_encoding`, in its order.
pub(crate) const PAGE_NAMES: [&str; 14] =
    ["874", "932", "936", "949", "950", "1250", "1251", "1252", "1253", "1254", "1255", "1256", "1257", "1258"];

/// What stands for a byte that is of no character. Python keeps such bytes as surrogates, one for each.
const UNKNOWN: char = '\u{fffd}';

/// Bytes in a code page.
pub(crate) fn decode_page(bytes: &[u8], page: &str) -> String {
    match PAGES.iter().find(|(name, _)| *name == page) {
        Some((_, upper)) => bytes.iter().map(|&b| if b < 0x80 { char::from(b) } else { upper[usize::from(b - 0x80)] }).collect(),
        None => east_asian(bytes, page).unwrap_or_default().into_iter().map(|c| c.unwrap_or(UNKNOWN)).collect(),
    }
}

fn decode(bytes: &[u8], encoding: &str) -> String {
    if encoding != "utf8" {
        return decode_page(bytes, encoding);
    }
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.utf8_chunks() {
        out.push_str(chunk.valid());
        out.extend(chunk.invalid().iter().map(|_| UNKNOWN));
    }
    out
}

/// `decode_mif_to_unicode`: `\M+cxxxx`, a character in the code page of East Asia `c` stands for.
fn decode_mif(s: String) -> String {
    if !s.contains("\\M+") {
        return s;
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s.as_str();
    while let Some(at) = rest.find("\\M+") {
        let (before, code) = rest.split_at(at);
        out.push_str(before);
        let page = match code.as_bytes().get(3) {
            Some(b'1') => "932",
            Some(b'2') => "950",
            Some(b'3') => "949",
            Some(b'4') => "1361",
            Some(b'5') => "936",
            _ => "",
        };
        let digits = code.get(4..8).filter(|d| !page.is_empty() && d.bytes().all(|b| b.is_ascii_hexdigit()));
        let Some(number) = digits.and_then(|d| u16::from_str_radix(d, 16).ok()) else {
            out.push_str(&code[..3]);
            rest = &code[3..];
            continue;
        };
        match east_asian(&number.to_be_bytes(), page).and_then(|found| found.into_iter().collect::<Option<String>>()) {
            Some(found) => out.push_str(&found),
            None => out.push_str(&code[..8]),
        }
        rest = &code[8..];
    }
    out.push_str(rest);
    out
}

/// `tag_reorder_layer`: the coordinates of a LINE in x, y, z order of the start, then of the end.
fn reorder_lines(tags: Vec<RawTag<'_>>) -> Vec<RawTag<'_>> {
    let mut out = Vec::with_capacity(tags.len());
    let mut line: Option<Vec<RawTag<'_>>> = None;
    for tag in tags {
        if tag.code == 0 {
            if let Some(collected) = line.take() {
                out.extend(fix_coordinate_order(collected));
            }
            if is_ascii(&tag.value, b"LINE") {
                line = Some(vec![tag]);
                continue;
            }
        } else if let Some(collected) = line.as_mut() {
            collected.push(tag);
            continue;
        }
        out.push(tag);
    }
    if let Some(collected) = line {
        // the stream ends inside a LINE: ezdxf yields nothing of it
        drop(collected);
    }
    out
}

/// Whether the bytes are `name`, those that are not ASCII left out.
fn is_ascii(bytes: &[u8], name: &[u8]) -> bool {
    bytes.iter().filter(|b| b.is_ascii()).eq(name)
}

fn ascii(bytes: &[u8]) -> String {
    bytes.iter().filter(|b| b.is_ascii()).map(|&b| char::from(b)).collect()
}

fn fix_coordinate_order(tags: Vec<RawTag<'_>>) -> Vec<RawTag<'_>> {
    const CODES: [i32; 6] = [10, 20, 30, 11, 21, 31];
    let mut coordinates: Vec<(i32, RawTag<'_>)> = Vec::new();
    let mut remaining = Vec::new();
    let mut insert_pos = None;
    for (i, tag) in tags.into_iter().enumerate() {
        if CODES.contains(&tag.code) {
            if insert_pos.is_none() {
                insert_pos = Some(i);
            }
            coordinates.retain(|(c, _)| *c != tag.code);
            coordinates.push((tag.code, tag));
        } else {
            remaining.push(tag);
        }
    }
    let Some(pos) = insert_pos else { return remaining };
    let mut ordered = Vec::new();
    for code in CODES {
        if let Some(i) = coordinates.iter().position(|(c, _)| *c == code) {
            ordered.push(coordinates.swap_remove(i).1);
        }
    }
    let pos = pos.min(remaining.len());
    remaining.splice(pos..pos, ordered);
    remaining
}

/// `filter_invalid_point_codes`: an x without its y is left out, and a y or z without its x.
fn filter_points(tags: Vec<RawTag<'_>>) -> Vec<RawTag<'_>> {
    let invalid = |code: i32| POINT_CODES.iter().any(|&p| code == p + 10 || (code == p + 20 && code != 38));
    let mut out = Vec::with_capacity(tags.len());
    let mut point: Vec<RawTag<'_>> = Vec::new();
    let (mut expected, mut z_code) = (-1, 0);
    for tag in tags {
        let code = tag.code;
        if !point.is_empty() && code != expected {
            if point.len() > 1 {
                out.append(&mut point);
            }
            point.clear();
        }
        if is_point_code(code) {
            expected = code + 10;
            z_code = code + 20;
            point.push(tag);
        } else if code == expected {
            point.push(tag);
            expected += 10;
            if expected > z_code {
                expected = -1;
            }
        } else if !invalid(code) {
            out.push(tag);
        }
    }
    if point.len() > 1 {
        out.append(&mut point);
    }
    out
}

/// `filter_invalid_handles`: a handle that is not hexadecimal is left out.
fn filter_handles(tags: Vec<RawTag<'_>>) -> Vec<RawTag<'_>> {
    let mut handle_code = 5;
    tags.into_iter()
        .filter(|tag| {
            if tag.code == 0 {
                handle_code = if is_ascii(&tag.value, b"DIMSTYLE") { 105 } else { 5 };
                true
            } else if tag.code == handle_code {
                let text = String::from_utf8_lossy(&tag.value);
                let t = text.trim().replace('_', "");
                let t = t.strip_prefix(['+', '-']).unwrap_or(&t);
                let t = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")).unwrap_or(t);
                !t.is_empty() && t.chars().all(|c| c.is_ascii_hexdigit())
            } else {
                true
            }
        })
        .collect()
}

/// `_join_mtext_chunks`: the pieces (3) of the text of an MTEXT joined into its last tag (1).
fn join_mtext(tags: Vec<RawTag<'_>>) -> Vec<RawTag<'_>> {
    let mut out = Vec::with_capacity(tags.len());
    let (mut in_mtext, mut in_content) = (false, false);
    let mut chunks: Vec<u8> = Vec::new();
    let mut started = false;
    for tag in tags {
        if matches!(tag.code, 0 | 100 | 101 | 1001) {
            if started {
                out.push(RawTag { code: 3, value: Cow::Owned(std::mem::take(&mut chunks)) });
                started = false;
            }
            if tag.code == 0 {
                in_mtext = ascii(&tag.value).trim().eq_ignore_ascii_case("MTEXT");
            }
            in_content = in_mtext && tag.code == 100 && *tag.value == *b"AcDbMText";
        }
        if in_content && tag.code == 3 {
            chunks.extend_from_slice(&tag.value);
            started = true;
            out.push(RawTag { code: 3, value: Cow::default() });
        } else if in_content && tag.code == 1 {
            chunks.extend_from_slice(&tag.value);
            out.push(RawTag { code: 1, value: Cow::Owned(std::mem::take(&mut chunks)) });
            started = false;
        } else {
            out.push(tag);
        }
    }
    if started {
        out.push(RawTag { code: 3, value: Cow::Owned(chunks) });
    }
    out
}

/// `\U+xxxx` in a text as the letter it stands for.
fn decode_dxf_unicode(s: String) -> String {
    if !s.contains("\\U+") && !s.contains("\\u+") {
        return s;
    }
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\\'
            && chars.get(i + 1) == Some(&'U')
            && chars.get(i + 2) == Some(&'+')
            && i + 7 <= chars.len()
            && chars[i + 3..i + 7].iter().all(char::is_ascii_hexdigit)
        {
            let hex: String = chars[i + 3..i + 7].iter().collect();
            let code = u32::from_str_radix(&hex, 16).unwrap_or(0xFFFD);
            out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
            i += 7;
        } else {
            out.push(chars[i]);
            i += 1;
        }
    }
    out
}

/// `byte_tag_compiler`: values typed by their group codes, coordinates joined into points.
fn compile(tags: Vec<RawTag<'_>>, encoding: &str) -> Result<Tags, StructureError> {
    let mut out = Vec::with_capacity(tags.len());
    let mut it = tags.into_iter().peekable();
    let mut line = 0;
    // a tag after a point of two coordinates is looked at twice, and its lines counted once
    let mut seen = false;
    let lossy = String::from_utf8_lossy;
    let recover_float = |v: &[u8]| -> Option<f64> {
        let s: String = lossy(v).chars().filter(|c| !" \t\n\r\x0b\x0c".contains(*c)).collect();
        search_float(&s)
    };
    let float_of = |v: &[u8]| python_float(&lossy(v));
    while let Some(x) = it.next() {
        if !std::mem::take(&mut seen) {
            line += 2;
        }
        let code = x.code;
        if is_point_code(code) {
            let Some(y) = it.next() else { break };
            line += 2;
            if y.code != code + 10 {
                return Err(StructureError(format!("Missing required y-coordinate near line: {line}.")));
            }
            let Some(z) = it.peek() else { break };
            line += 2;
            let has_z = z.code == code + 20;
            let point = if has_z {
                let z = it.next().expect("looked at");
                match (float_of(&x.value), float_of(&y.value), float_of(&z.value)) {
                    (Some(a), Some(b), Some(c)) => Some([a, b, c]),
                    _ => match (recover_float(&x.value), recover_float(&y.value), recover_float(&z.value)) {
                        (Some(a), Some(b), Some(c)) => Some([a, b, c]),
                        _ => None,
                    },
                }
            } else {
                seen = true;
                match (float_of(&x.value), float_of(&y.value)) {
                    (Some(a), Some(b)) => Some([a, b, 0.0]),
                    _ => match (recover_float(&x.value), recover_float(&y.value)) {
                        (Some(a), Some(b)) => Some([a, b, 0.0]),
                        _ => None,
                    },
                }
            };
            let Some(point) = point else {
                return Err(StructureError(format!("Invalid floating point values near line: {line}.")));
            };
            out.push(Tag { code, value: Value::Point(point) });
        } else if is_binary_code(code) {
            let Some(data) = unhexlify(&x.value) else {
                return Err(StructureError(format!("Invalid binary data near line: {line}.")));
            };
            out.push(Tag { code, value: Value::Binary(data) });
        } else {
            let invalid =
                || StructureError(format!("Invalid tag ({code}, \"{}\") near line: {line}.", decode(&x.value, encoding)));
            let value = match kind(code) {
                Kind::Text => Value::Text(if code == 0 {
                    decode(&x.value.trim_ascii().to_ascii_uppercase(), encoding)
                } else {
                    decode_mif(decode_dxf_unicode(decode(&x.value, encoding)))
                }),
                Kind::Int => match python_int(&lossy(&x.value)).or_else(|| search_int(&lossy(&x.value))) {
                    Some(i) => Value::Int(i),
                    None => return Err(invalid()),
                },
                Kind::Float => match float_of(&x.value).or_else(|| recover_float(&x.value)) {
                    Some(f) => Value::Float(f),
                    None => return Err(invalid()),
                },
            };
            out.push(Tag { code, value });
        }
    }
    Ok(out)
}

/// `unhexlify`: the bytes of pairs of hexadecimal figures; none for anything else.
fn unhexlify(text: &[u8]) -> Option<Vec<u8>> {
    let figure = |c: u8| char::from(c).to_digit(16);
    if !text.len().is_multiple_of(2) {
        return None;
    }
    text.as_chunks::<2>().0.iter().map(|[a, b]| u8::try_from(figure(*a)? * 16 + figure(*b)?).ok()).collect()
}

/// `entity_structure_validator`: application data and extended data well formed.
fn validate(tags: &Tags) -> Result<(), StructureError> {
    let kind = tags.first().map_or("", Tag::text);
    if ["SECTION", "ENDSEC", "EOF", "TABLE", "ENDTAB", "ENDBLK", "SEQEND"].contains(&kind) {
        return Ok(());
    }
    let xrecord = kind == "XRECORD";
    let handle = tags.iter().find(|t| t.code == 5).map_or("???", Tag::text);
    let (mut app_data, mut xdata, mut level) = (false, false, 0);
    let mut closing = "}".to_owned();
    for tag in tags {
        if tag.code == 101 {
            break;
        }
        if xdata {
            if tag.code < 1000 {
                return Err(StructureError(format!(
                    "Invalid XDATA structure in entity {kind}(#{handle}), only group code >=1000 allowed in XDATA section"
                )));
            }
            if tag.code == 1002 {
                match tag.text() {
                    "{" => level += 1,
                    "}" => level -= 1,
                    value => {
                        return Err(StructureError(format!(
                            "Invalid XDATA control string (1002, \"{value}\") entity {kind}(#{handle})."
                        )));
                    }
                }
                if level < 0 {
                    return Err(StructureError(format!(
                        "Invalid XDATA structure in entity {kind}(#{handle}), unbalanced list markers, missing  (1002, \"{{\")."
                    )));
                }
            }
        }
        if tag.code == 102 && !xrecord {
            let value = tag.text();
            if let Some(name) = value.strip_prefix('{') {
                if app_data {
                    return Err(StructureError(format!(
                        "Invalid APP DATA structure in entity {kind}(#{handle}), APP DATA can not be nested."
                    )));
                }
                app_data = true;
                closing = format!("{name}}}");
            } else if value == "}" || value == closing {
                if !app_data {
                    return Err(StructureError(format!(
                        "Invalid APP DATA structure in entity {kind}(#{handle}), found (102, \"}}\") tag without opening tag."
                    )));
                }
                app_data = false;
                closing = "}".to_owned();
            } else {
                return Err(StructureError(format!(
                    "Invalid APP DATA structure tag (102, \"{value}\") in entity {kind}(#{handle})."
                )));
            }
        }
        if tag.code == 1001 && !xdata {
            xdata = true;
            if app_data {
                return Err(StructureError(format!(
                    "Invalid APP DATA structure in entity {kind}(#{handle}), missing closing tag (102, \"}}\")."
                )));
            }
        }
    }
    if app_data {
        return Err(StructureError(format!(
            "Invalid APP DATA structure in entity {kind}(#{handle}), missing closing tag (102, \"}}\")."
        )));
    }
    Ok(())
}

/// `group_tags(tags, 0)`: from each `(0, …)` tag to the next; what comes before the first is left out.
fn group(tags: Tags) -> Vec<Tags> {
    let mut out: Vec<Tags> = Vec::new();
    for tag in tags {
        if tag.code == 0 {
            out.push(vec![tag]);
        } else if let Some(last) = out.last_mut() {
            last.push(tag);
        }
    }
    out
}

/// The order of the tables in a file, `TABLE_NAMES_ACAD_ORDER`.
pub(crate) const TABLE_ORDER: [&str; 9] =
    ["VPORT", "LTYPE", "LAYER", "STYLE", "VIEW", "UCS", "APPID", "DIMSTYLE", "BLOCK_RECORD"];

/// `recover.read` up to the sections: the file as ezdxf has it before it makes its objects.
///
/// # Errors
/// What ezdxf raises for a file that is not DXF.
pub fn load(data: &[u8]) -> Result<Sections, StructureError> {
    let (raw, loading_error) = load_raw(data);
    let (encoding, found) = detect_encoding(&raw);
    if let Some(e) = &loading_error
        && !found
    {
        return Err(e.clone());
    }
    let raw = join_mtext(filter_handles(filter_points(reorder_lines(raw))));
    let tags = compile(raw, &encoding)?;
    if let Some(e) = loading_error {
        return Err(e);
    }
    // rebuild_sections: from SECTION to ENDSEC, what is outside on its own
    let mut sections: Vec<Tags> = Vec::new();
    let mut orphans: Tags = Vec::new();
    let mut collector: Tags = Vec::new();
    let mut inside = false;
    for tag in tags {
        if tag.code == 0 {
            match tag.text() {
                "SECTION" => {
                    if inside {
                        sections.push(std::mem::take(&mut collector));
                    }
                    collector.push(tag);
                    inside = true;
                    continue;
                }
                "ENDSEC" => {
                    if inside {
                        sections.push(std::mem::take(&mut collector));
                    }
                    collector.clear();
                    inside = false;
                    continue;
                }
                "EOF" => {
                    if inside {
                        sections.push(std::mem::take(&mut collector));
                        inside = false;
                    }
                    continue;
                }
                _ => {}
            }
        }
        if inside { collector.push(tag) } else { orphans.push(tag) }
    }
    if orphans.first().is_some_and(|t| t.is(0, "SECTION")) {
        sections.push(std::mem::take(&mut orphans));
    }
    // load_section_dict: sections of one name merged
    let mut named: Vec<(String, Tags)> = Vec::new();
    for section in sections {
        let Some(name_tag) = section.get(1) else { return Err(StructureError(OUT_OF_RANGE.to_owned())) };
        if name_tag.code != 2 {
            continue;
        }
        let name = name_tag.text().to_owned();
        if let Some((_, tags)) = named.iter_mut().find(|(n, _)| *n == name) {
            tags.extend(section.into_iter().skip(2));
        } else {
            named.push((name, section));
        }
    }
    let mut header = named
        .iter()
        .find(|(n, _)| n == "HEADER")
        .map(|(_, t)| t.clone())
        .unwrap_or_else(|| vec![text_tag(0, "SECTION"), text_tag(2, "HEADER")]);
    let mut var: Option<Tag> = None;
    for tag in orphans {
        if tag.code == 9 {
            var = Some(tag);
        } else if let Some(v) = var.take() {
            header.push(v);
            header.push(tag);
        }
    }
    let version = version_of(&header);
    let r12 = version.as_str() <= "AC1009";
    let mut section = |name: &str| -> Vec<Tags> {
        // without the head of the section, `(0, SECTION), (2, NAME)`
        let found = named.iter_mut().find(|(n, _)| n == name).map(|(_, tags)| std::mem::take(tags));
        found.map(|tags| group(tags).into_iter().skip(1).collect()).unwrap_or_default()
    };
    let mut tables = section("TABLES");
    if !tables.is_empty() {
        tables = rebuild_tables(tables, r12);
    }
    // recover_rootdict: the root dictionary comes first
    let mut objects = if r12 { Vec::new() } else { section("OBJECTS") };
    if objects.first().is_some_and(|first| !is_rootdict(first))
        && let Some(index) = objects.iter().position(is_rootdict)
    {
        objects.swap(0, index);
    }
    let mut out = Sections { header, tables, blocks: section("BLOCKS"), entities: section("ENTITIES"), objects, version };
    // check_entities, in the order of the file
    for (name, _) in &named {
        let list = match name.as_str() {
            "TABLES" => &mut out.tables,
            "BLOCKS" => &mut out.blocks,
            "ENTITIES" => &mut out.entities,
            "OBJECTS" => &mut out.objects,
            _ => continue,
        };
        for tags in list {
            validate(tags)?;
            if r12 {
                tags.retain(|t| t.code != 100);
            }
        }
    }
    Ok(out)
}

/// `HeaderSection.load`: the variables of the header, each a name (9) and one tag.
///
/// # Errors
/// What ezdxf raises where names and values do not take turns.
pub fn header_variables(header: &Tags) -> Result<Vec<(String, Value)>, StructureError> {
    let mut out: Vec<(String, Value)> = Vec::new();
    // what stands after another `(0, …)` is no part of the header
    let mut tags = header.iter().enumerate().skip(2).take_while(|(_, t)| t.code != 0).map(|(_, t)| t);
    let mut name: Option<&Tag> = None;
    let out_of_range = || StructureError(OUT_OF_RANGE.to_owned());
    loop {
        let Some(tag) = tags.next() else {
            return if name.is_some() { Err(out_of_range()) } else { Ok(out) };
        };
        match name.take() {
            None if tag.code != 9 => {
                return Err(StructureError(format!("Invalid header variable tag {}, {}).", tag.code, tag.shown())));
            }
            None if !tag.text().starts_with('$') => {
                return Err(StructureError(format!("Invalid header variable name \"{}\", missing leading \"$\".", tag.text())));
            }
            None => name = Some(tag),
            // a name where a value should be
            Some(_) if tag.code == 9 => return Err(out_of_range()),
            Some(n) => out.push((n.text().to_owned(), tag.value.clone())),
        }
    }
}

fn is_rootdict(entity: &Tags) -> bool {
    entity.first().is_some_and(|t| t.is(0, "DICTIONARY")) && entity.iter().any(|t| t.is(3, "ACAD_GROUP"))
}

fn text_tag(code: i32, text: &str) -> Tag {
    Tag { code, value: Value::Text(text.to_owned()) }
}

fn version_of(header: &Tags) -> String {
    let mut next = false;
    for tag in header {
        if next {
            let v = match &tag.value {
                Value::Text(s) => s.trim().to_owned(),
                Value::Int(i) => i.to_string(),
                _ => String::new(),
            };
            let b = v.as_bytes();
            if b.len() == 6 && v.starts_with("AC") && b[2..].iter().all(u8::is_ascii_digit) {
                return v;
            }
            break;
        }
        if tag.is(9, "$ACADVER") {
            next = true;
        }
    }
    "AC1009".to_owned()
}

/// `rebuild_tables`: the tables in their usual order, each with its head.
fn rebuild_tables(tables: Vec<Tags>, r12: bool) -> Vec<Tags> {
    let mut heads: Vec<(String, Tags)> = Vec::new();
    let mut content: Vec<(String, Vec<Tags>)> = Vec::new();
    for entry in tables {
        let name = entry[0].text().to_uppercase();
        if name == "TABLE" {
            if let Some(t) = entry.get(1) {
                let table = t.text().to_uppercase();
                heads.retain(|(n, _)| *n != table);
                heads.push((table, entry));
            }
        } else if TABLE_ORDER.contains(&name.as_str()) {
            match content.iter_mut().find(|(n, _)| *n == name) {
                Some((_, list)) => list.push(entry),
                None => content.push((name, vec![entry])),
            }
        }
    }
    let mut out = Vec::new();
    for name in TABLE_ORDER {
        if r12 && name == "BLOCK_RECORD" {
            continue;
        }
        let Some((_, entries)) = content.iter_mut().find(|(n, _)| n == name) else { continue };
        match heads.iter().find(|(n, _)| n == name) {
            Some((_, head)) => out.push(head.clone()),
            None => out.push(vec![text_tag(0, "TABLE"), text_tag(2, name)]),
        }
        out.append(entries);
        out.push(vec![text_tag(0, "ENDTAB")]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn garbage_is_refused_as_ezdxf_refuses_it() {
        assert_eq!(load(b"garbage").unwrap_err().0, "Invalid group code \"garbage\" at line 1.");
        assert_eq!(load(b"0\nSECTION\nxyz\n").unwrap_err().0, "Invalid group code \"xyz\" at line 3.");
    }

    #[test]
    fn numbers_are_searched_as_ezdxf_searches_them() {
        assert_eq!(search_int("42xyz"), Some(42));
        assert_eq!(search_int("a-7"), Some(-7));
        assert_eq!(search_float("47.11xyz"), Some(47.11));
        assert_eq!(search_float("x1e5"), Some(1e5));
        assert_eq!(search_float("1.5e"), Some(1.5));
        assert_eq!(search_float("abc"), None);
    }

    #[test]
    fn points_are_joined_and_typed() {
        // as ezdxf: the coordinates of LINE come in order, of `line` as they are
        let data = b"0\nSECTION\n2\nENTITIES\n0\nline\n8\n0\n11\n5\n21\n6\n10\n1\n20\n2\n30\n0\n0\nLINE\n11\n5\n21\n6\n10\n1\n20\n2\n30\n0\n0\nENDSEC\n0\nEOF\n";
        let s = load(data).unwrap();
        let (lower, upper) = (&s.entities[0], &s.entities[1]);
        assert_eq!(lower[0].text(), "LINE");
        assert_eq!(lower[2].value, Value::Point([5.0, 6.0, 0.0]));
        assert_eq!(lower[3].value, Value::Point([1.0, 2.0, 0.0]));
        assert_eq!(upper[1].value, Value::Point([1.0, 2.0, 0.0]));
        assert_eq!(upper[2].value, Value::Point([5.0, 6.0, 0.0]));
    }
}
