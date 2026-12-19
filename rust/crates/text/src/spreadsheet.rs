//! Spreadsheets (.xlsx, .ods, .csv, .tsv): one table per sheet, as the program showed it: the values formulas had when
//! the file was saved, numbers and dates in their formats, merged cells.

mod csv;
mod date;
mod number;

use std::collections::{HashMap, HashSet};

use roxmltree::Node;

pub use number::format_number;

use crate::chars::{decimal_value, is_decimal, trim};
use crate::error::DocumentError;
use crate::model::{Align, Block, Cell, Kind, Span};
use crate::tables::{MAX_CELLS, from_texts, header_rows, is_number, make_table, trimmed};
use crate::xml::{self, XmlError};
use crate::zip::{Archive, ZipError};

const S: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const P: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const T: &str = "urn:oasis:names:tc:opendocument:xmlns:table:1.0";
const X: &str = "urn:oasis:names:tc:opendocument:xmlns:text:1.0";
const MAX_XML: u64 = 64 * 1024 * 1024;
const ERRORS: [(&str, &str); 6] = [
    ("#N/A", "#Н/Д"),
    ("#REF!", "#ССЫЛКА!"),
    ("#DIV/0!", "#ДЕЛ/0!"),
    ("#VALUE!", "#ЗНАЧ!"),
    ("#NAME?", "#ИМЯ?"),
    ("#NUM!", "#ЧИСЛО!"),
];
/// Built-in formats that matter; the others are shown as they are.
const BUILT_IN: [(i64, &str); 22] = [
    (1, "0"),
    (2, "0.00"),
    (3, "#,##0"),
    (4, "#,##0.00"),
    (9, "0%"),
    (10, "0.00%"),
    (14, "dd.mm.yyyy"),
    (15, "d.mmm.yy"),
    (16, "d.mmm"),
    (17, "mmm.yy"),
    (18, "h:mm"),
    (19, "h:mm:ss"),
    (20, "h:mm"),
    (21, "h:mm:ss"),
    (22, "dd.mm.yyyy h:mm"),
    (37, "#,##0"),
    (38, "#,##0"),
    (39, "#,##0.00"),
    (40, "#,##0.00"),
    (45, "mm:ss"),
    (46, "[h]:mm:ss"),
    (47, "mm:ss"),
];

/// Why a book is not read: an answer of its own, or what Python would have caught and worded.
enum Fault {
    Document(DocumentError),
    Other(String),
}

impl From<DocumentError> for Fault {
    fn from(e: DocumentError) -> Self {
        Self::Document(e)
    }
}

impl From<ZipError> for Fault {
    fn from(e: ZipError) -> Self {
        Self::Other(e.message)
    }
}

impl Fault {
    fn into_error(self, kind: &str) -> DocumentError {
        match self {
            Self::Document(e) => e,
            Self::Other(e) => DocumentError::file(format!("not a readable {kind} file: {e}"), "sheet_unreadable"),
        }
    }
}

fn too_many() -> DocumentError {
    DocumentError::file("the sheet has too many cells", "sheet_large")
}

/// `int(text)`.
fn int(text: &str) -> Result<i64, Fault> {
    crate::int(text).map_err(Fault::Other)
}

/// `int(el.get(name, usual))`.
fn int_or(text: Option<&str>, usual: i64) -> Result<i64, Fault> {
    text.map_or(Ok(usual), int)
}

/// `list[index]`, with Python's indices from the end.
fn at<T: Clone>(list: &[T], index: i64) -> Result<T, Fault> {
    let len = list.len() as i64;
    let i = if index < 0 { index + len } else { index };
    usize::try_from(i).ok().and_then(|i| list.get(i).cloned()).ok_or_else(|| Fault::Other("list index out of range".to_owned()))
}

// ---- a sheet ------------------------------------------------------------------------------------ //

/// What a sheet showed, by row and column.
#[derive(Default)]
struct Sheet {
    name: String,
    texts: HashMap<(i64, i64), String>,
    aligns: HashMap<(i64, i64), Align>,
    /// Rows and columns taken.
    spans: HashMap<(i64, i64), (i64, i64)>,
    hidden_rows: HashSet<i64>,
    hidden_columns: HashSet<i64>,
}

impl Sheet {
    fn named(name: &str) -> Self {
        Self { name: name.to_owned(), ..Self::default() }
    }

    fn put(&mut self, r: i64, c: i64, text: &str, align: Option<Align>) -> Result<(), DocumentError> {
        let text = trim(&text.replace("\r\n", "\n")).to_owned();
        if text.is_empty() {
            return Ok(());
        }
        if self.texts.len() >= MAX_CELLS {
            return Err(too_many());
        }
        self.texts.insert((r, c), text);
        if let Some(align) = align {
            self.aligns.insert((r, c), align);
        }
        Ok(())
    }

    /// The rows or columns from the first to the last that is shown, without the hidden ones.
    fn shown(first: i64, last: i64, hidden: &HashSet<i64>) -> (usize, impl Fn() -> Vec<i64> + '_) {
        let gone = hidden.iter().filter(|&&x| first <= x && x <= last).count();
        let count = usize::try_from(last - first + 1).unwrap_or(usize::MAX).saturating_sub(gone);
        (count, move || (first..=last).filter(|x| !hidden.contains(x)).collect())
    }

    fn table(&self) -> Result<Option<Block>, DocumentError> {
        let shown: Vec<(i64, i64)> = self
            .texts
            .keys()
            .copied()
            .filter(|(r, c)| !self.hidden_rows.contains(r) && !self.hidden_columns.contains(c))
            .collect();
        let (Some(top), Some(bottom), Some(left), Some(right)) = (
            shown.iter().map(|p| p.0).min(),
            shown.iter().map(|p| p.0).max(),
            shown.iter().map(|p| p.1).min(),
            shown.iter().map(|p| p.1).max(),
        ) else {
            return Ok(None);
        };
        let (height, rows) = Self::shown(top, bottom, &self.hidden_rows);
        let (width, columns) = Self::shown(left, right, &self.hidden_columns);
        if height.saturating_mul(width) > MAX_CELLS {
            return Err(too_many());
        }
        let (rows, columns) = (rows(), columns());
        // how many of the sorted ones are in [from, from + size)
        let within = |list: &[i64], from: i64, size: i64| {
            list.partition_point(|&x| x < from.saturating_add(size)).saturating_sub(list.partition_point(|&x| x < from))
        };
        let mut grid: Vec<Vec<Option<Cell>>> = Vec::with_capacity(rows.len());
        let mut covered = HashSet::new();
        for (i, &r) in rows.iter().enumerate() {
            let mut line = Vec::with_capacity(columns.len());
            for (j, &c) in columns.iter().enumerate() {
                if covered.contains(&(i, j)) {
                    line.push(None);
                    continue;
                }
                let text = self.texts.get(&(r, c)).map_or("", String::as_str);
                let (down, across) = self.spans.get(&(r, c)).copied().unwrap_or((1, 1));
                let (down, across) = (within(&rows, r, down), within(&columns, c, across));
                covered.extend((0..down).flat_map(|a| (0..across).map(move |b| (i + a, j + b))));
                let align = self.aligns.get(&(r, c)).copied().unwrap_or(if is_number(text) { Align::Right } else { Align::Left });
                let spans = if text.is_empty() { Vec::new() } else { vec![Span::new(text)] };
                line.push(Some(Cell { spans, align, across: across.max(1), down: down.max(1) }));
            }
            grid.push(line);
        }
        let texts: Vec<Vec<String>> =
            grid.iter().map(|row| row.iter().map(|c| c.as_ref().map(Cell::text).unwrap_or_default()).collect()).collect();
        Ok(Some(make_table(grid, header_rows(&texts), &[], &[])))
    }
}

/// A table per sheet; with several, a heading with the name of each.
fn blocks(sheets: Vec<Sheet>, pages: Option<&[i64]>) -> Result<Vec<Block>, DocumentError> {
    let count = sheets.len();
    let chosen: Vec<&Sheet> = match pages {
        Some(pages) if !pages.is_empty() => {
            if let Some(bad) = pages.iter().find(|&&p| !(1..=count as i64).contains(&p)) {
                return Err(DocumentError::File {
                    message: format!("the book has {count} sheets; no sheet {bad}"),
                    code: "DocumentError",
                    values: Vec::new(),
                });
            }
            pages.iter().map(|&p| &sheets[usize::try_from(p - 1).unwrap_or_default()]).collect()
        }
        _ => sheets.iter().collect(),
    };
    let mut tables = Vec::new();
    for sheet in chosen {
        if let Some(table) = sheet.table()? {
            tables.push((sheet, table));
        }
    }
    if tables.is_empty() {
        return Err(DocumentError::file("the book is empty", "sheet_empty"));
    }
    let several = tables.len() > 1;
    let mut out = Vec::new();
    for (sheet, table) in tables {
        if several {
            if !out.is_empty() {
                out.push(Block::new(Kind::Blank, Vec::new()));
            }
            out.push(Block::new(Kind::Heading { level: 2 }, vec![Span::new(sheet.name.as_str())]));
        }
        out.push(table);
    }
    Ok(out)
}

// ---- CSV --------------------------------------------------------------------------------------- //

/// A table of values between commas, semicolons, tabs or bars; `tabs` for a .tsv.
///
/// # Errors
///
/// A table that is empty, too large or cannot be read.
pub fn parse_csv(text: &str, tabs: bool) -> Result<Vec<Block>, DocumentError> {
    let unreadable = |e: String| DocumentError::file(format!("cannot read the table: {e}"), "sheet_unreadable");
    let delimiter = if tabs { '\t' } else { csv::delimiter(text).map_err(unreadable)? };
    let rows = trimmed(&csv::records(text, delimiter).map_err(unreadable)?);
    let Some(first) = rows.first().filter(|row| !row.is_empty()) else {
        return Err(DocumentError::file("the table is empty", "sheet_empty"));
    };
    if rows.len().saturating_mul(first.len()) > MAX_CELLS {
        return Err(DocumentError::file("the table has too many cells", "sheet_large"));
    }
    let rows: Vec<Vec<String>> = rows.iter().map(|row| row.iter().map(|t| trim(t).to_owned()).collect()).collect();
    Ok(vec![from_texts(&rows, None)])
}

// ---- XML in a ZIP ---------------------------------------------------------------------------------- //

/// The text of an XML part, refused when it is huge or declares entities.
fn xml_text(archive: &Archive<'_>, name: &str) -> Result<String, Fault> {
    if archive.size(name)? > MAX_XML {
        return Err(DocumentError::file(format!("{name} is too large"), "sheet_large").into());
    }
    let raw = archive.read(name)?;
    xml::read(&raw).map_err(|e| match e {
        XmlError::Entities => DocumentError::file(format!("{name} contains entity declarations"), "sheet_unreadable").into(),
        XmlError::Broken(e) => Fault::Other(e),
    })
}

fn parsed(text: &str) -> Result<roxmltree::Document<'_>, Fault> {
    xml::parse(text).map_err(|e| match e {
        XmlError::Broken(e) => Fault::Other(e),
        XmlError::Entities => Fault::Other("entities".to_owned()),
    })
}

// ---- XLSX ------------------------------------------------------------------------------------------ //

/// The sheets of an Excel book that are not hidden; `pages` chooses some, counted from 1.
///
/// # Errors
///
/// A book that is empty, too large or cannot be read.
pub fn parse_xlsx(data: &[u8], pages: Option<&[i64]>) -> Result<Vec<Block>, DocumentError> {
    let sheets = xml::with_room(|| Archive::new(data).map_err(Fault::from).and_then(|archive| xlsx_sheets(&archive)));
    blocks(sheets.map_err(|e| e.into_error(".xlsx"))?, pages)
}

/// How cells are written: their number format and their place in the column.
type Style = (String, Option<Align>);

fn xlsx_sheets(archive: &Archive<'_>) -> Result<Vec<Sheet>, Fault> {
    let book_text = xml_text(archive, "xl/workbook.xml")?;
    let book = parsed(&book_text)?;
    let rels_text = xml_text(archive, "xl/_rels/workbook.xml.rels")?;
    let rels = parsed(&rels_text)?;
    let links: HashMap<Option<&str>, &str> = xml::iter(rels.root_element(), P, "Relationship")
        .map(|r| (r.attribute("Id"), r.attribute("Target").unwrap_or("")))
        .collect();
    let mut shared = Vec::new();
    if archive.has("xl/sharedStrings.xml") {
        let text = xml_text(archive, "xl/sharedStrings.xml")?;
        let strings = parsed(&text)?;
        shared = xml::find_all(strings.root_element(), S, "si").map(rich).collect();
    }
    let styles = styles(archive)?;
    let since_1904 = xml::find_one(book.root_element(), S, "workbookPr")
        .is_some_and(|props| matches!(props.attribute("date1904"), Some("1" | "true")));
    let mut out = Vec::new();
    for sheet in xml::iter(book.root_element(), S, "sheet") {
        if matches!(sheet.attribute("state"), Some("hidden" | "veryHidden")) {
            continue;
        }
        let target = links.get(&sheet.attribute((R, "id"))).copied().unwrap_or("");
        let path = if target.starts_with('/') { target.trim_start_matches('/').to_owned() } else { format!("xl/{target}") };
        if archive.has(&path) && !path.contains("chartsheet") {
            let text = xml_text(archive, &path)?;
            let root = parsed(&text)?;
            out.push(xlsx_sheet(root.root_element(), sheet.attribute("name").unwrap_or(""), &shared, &styles, since_1904)?);
        }
    }
    Ok(out)
}

fn xlsx_sheet(root: Node<'_, '_>, name: &str, shared: &[String], styles: &[Style], since_1904: bool) -> Result<Sheet, Fault> {
    let mut out = Sheet::named(name);
    for col in xml::iter(root, S, "col") {
        if matches!(col.attribute("hidden"), Some("1" | "true")) {
            let none = || {
                Fault::Other("int() argument must be a string, a bytes-like object or a real number, not 'NoneType'".to_owned())
            };
            let first = int(col.attribute("min").ok_or_else(none)?)? - 1;
            let last = int(col.attribute("max").ok_or_else(none)?)?.min(20_000);
            // no cell stands left of the first column, so hiding columns there changes nothing
            out.hidden_columns.extend(first.max(0)..last);
        }
    }
    let mut last_row = -1;
    for row in xml::iter(root, S, "row") {
        let r = int_or(row.attribute("r"), last_row + 2)? - 1;
        last_row = r;
        if matches!(row.attribute("hidden"), Some("1" | "true")) {
            out.hidden_rows.insert(r);
        }
        let mut c = -1;
        for cell in xml::find_all(row, S, "c") {
            c = place(cell.attribute("r").unwrap_or("")).map_or(c + 1, |p| p.1);
            let s = int_or(cell.attribute("s"), 0)?;
            let (format, align) = if s < styles.len() as i64 { at(styles, s)? } else { ("General".to_owned(), None) };
            out.put(r, c, &value(cell, shared, &format, since_1904)?, align)?;
        }
    }
    for merge in xml::iter(root, S, "mergeCell") {
        let reference = merge.attribute("ref").unwrap_or("");
        let (a, b) = reference.split_once(':').unwrap_or((reference, ""));
        if let (Some(start), Some(end)) = (place(a), place(b)) {
            out.spans.insert(start, (end.0 - start.0 + 1, end.1 - start.1 + 1));
        }
    }
    Ok(out)
}

/// Row and column of a reference such as `$B$12`, from 0.
fn place(reference: &str) -> Option<(i64, i64)> {
    let rest = reference.strip_prefix('$').unwrap_or(reference);
    let letters = rest.chars().take_while(char::is_ascii_uppercase).count();
    if !(1..=3).contains(&letters) {
        return None;
    }
    let column = rest[..letters].bytes().fold(0, |c, b| c * 26 + i64::from(b - b'A' + 1));
    let rest = &rest[letters..];
    let digits = rest.strip_prefix('$').unwrap_or(rest);
    let count = digits.chars().count();
    if !(1..=7).contains(&count) || !digits.chars().all(is_decimal) {
        return None;
    }
    let row = digits.chars().fold(0, |r, c| r * 10 + i64::from(decimal_value(c).unwrap_or(0)));
    Some((row - 1, column - 1))
}

/// The text of a string, without the pronunciation hints of Asian ones.
fn rich(el: Node<'_, '_>) -> String {
    let mut out = String::new();
    for child in xml::children(el) {
        if xml::is(child, S, "t") {
            out += &xml::text(child).unwrap_or_default();
        } else if xml::is(child, S, "r") {
            for t in xml::find_all(child, S, "t") {
                out += &xml::text(t).unwrap_or_default();
            }
        }
    }
    out
}

fn value(cell: Node<'_, '_>, shared: &[String], format: &str, since_1904: bool) -> Result<String, Fault> {
    let kind = cell.attribute("t").unwrap_or("n");
    let text = xml::find_one(cell, S, "v").and_then(xml::text).unwrap_or_default();
    Ok(match kind {
        "inlineStr" => xml::find_one(cell, S, "is").map(rich).unwrap_or_default(),
        "s" if text.is_empty() => String::new(),
        "s" => at(shared, int(&text)?)?,
        "b" => match text.as_str() {
            "1" => "ИСТИНА".to_owned(),
            "0" => "ЛОЖЬ".to_owned(),
            _ => text,
        },
        "e" => ERRORS.iter().find(|(e, _)| *e == text).map_or(text, |(_, shown)| (*shown).to_owned()),
        _ if kind == "str" || kind == "d" || text.is_empty() => text,
        _ => format_number(&text, format, since_1904).map_err(Fault::Other)?,
    })
}

fn styles(archive: &Archive<'_>) -> Result<Vec<Style>, Fault> {
    if !archive.has("xl/styles.xml") {
        return Ok(Vec::new());
    }
    let text = xml_text(archive, "xl/styles.xml")?;
    let root = parsed(&text)?;
    let none =
        || Fault::Other("int() argument must be a string, a bytes-like object or a real number, not 'NoneType'".to_owned());
    let mut formats = HashMap::new();
    for n in xml::iter(root.root_element(), S, "numFmt") {
        formats.insert(int(n.attribute("numFmtId").ok_or_else(none)?)?, n.attribute("formatCode").unwrap_or("General"));
    }
    let mut out = Vec::new();
    for xf in xml::find_all(root.root_element(), S, "cellXfs").flat_map(|x| xml::find_all(x, S, "xf")) {
        let number = int_or(xf.attribute("numFmtId"), 0)?;
        let format = formats
            .get(&number)
            .copied()
            .filter(|f| !f.is_empty())
            .or_else(|| BUILT_IN.iter().find(|(n, _)| *n == number).map(|(_, f)| *f))
            .unwrap_or("General");
        let align = xml::find_one(xf, S, "alignment").and_then(|a| match a.attribute("horizontal").unwrap_or("") {
            "center" | "centerContinuous" => Some(Align::Center),
            "right" => Some(Align::Right),
            "left" => Some(Align::Left),
            _ => None,
        });
        out.push((format.to_owned(), align));
    }
    Ok(out)
}

// ---- ODS ---------------------------------------------------------------------------------------- //

/// The tables of an OpenDocument book; `pages` chooses some, counted from 1.
///
/// # Errors
///
/// A book that is empty, too large or cannot be read.
pub fn parse_ods(data: &[u8], pages: Option<&[i64]>) -> Result<Vec<Block>, DocumentError> {
    let read = || -> Result<Vec<Sheet>, Fault> {
        let archive = Archive::new(data)?;
        let text = xml_text(&archive, "content.xml")?;
        let root = parsed(&text)?;
        xml::iter(root.root_element(), T, "table").map(ods_sheet).collect()
    };
    blocks(xml::with_room(read).map_err(|e| e.into_error(".ods"))?, pages)
}

fn ods_sheet(table: Node<'_, '_>) -> Result<Sheet, Fault> {
    let mut out = Sheet::named(table.attribute((T, "name")).unwrap_or(""));
    let mut r: i64 = 0;
    for row in xml::iter(table, T, "table-row") {
        let repeat = int_or(row.attribute((T, "number-rows-repeated")), 1)?;
        let cells: Vec<Node<'_, '_>> =
            xml::children(row).filter(|c| xml::is(*c, T, "table-cell") || xml::is(*c, T, "covered-table-cell")).collect();
        let texts = cells.iter().map(|&c| ods_text(c)).collect::<Result<Vec<String>, Fault>>()?;
        let times = (repeat.min(MAX_CELLS as i64)).max(0);
        if texts.iter().any(|t| !t.is_empty()) {
            for k in 0..times {
                let mut c: i64 = 0;
                for (cell, text) in cells.iter().zip(&texts) {
                    let across_times = int_or(cell.attribute((T, "number-columns-repeated")), 1)?;
                    if !text.is_empty() {
                        for n in 0..across_times.max(0) {
                            out.put(r + k, c + n, text, None)?;
                        }
                    }
                    let down = int_or(cell.attribute((T, "number-rows-spanned")), 1)?;
                    let across = int_or(cell.attribute((T, "number-columns-spanned")), 1)?;
                    if down > 1 || across > 1 {
                        out.spans.insert((r + k, c), (down, across));
                    }
                    c += across_times;
                }
            }
        }
        if matches!(row.attribute((T, "visibility")), Some("collapse" | "filter")) {
            out.hidden_rows.extend(r..r + times);
        }
        r += repeat;
    }
    Ok(out)
}

fn ods_text(cell: Node<'_, '_>) -> Result<String, Fault> {
    fn text(el: Node<'_, '_>) -> Result<String, Fault> {
        let mut out = xml::text(el).unwrap_or_default();
        for child in xml::children(el) {
            // Python reads the count of every child, whatever it is, and makes as many spaces
            let spaces = int_or(child.attribute((X, "c")), 1)?;
            if spaces > MAX_XML as i64 {
                return Err(Fault::Other("MemoryError".to_owned()));
            }
            let own = if xml::is(child, X, "s") {
                " ".repeat(usize::try_from(spaces).unwrap_or(0))
            } else if xml::is(child, X, "line-break") {
                "\n".to_owned()
            } else if xml::is(child, X, "tab") {
                " ".to_owned()
            } else {
                String::new()
            };
            out += &if own.is_empty() { text(child)? } else { own };
            out += &xml::tail(child).unwrap_or_default();
        }
        Ok(out)
    }
    let paragraphs = xml::find_all(cell, X, "p").map(text).collect::<Result<Vec<String>, Fault>>()?;
    Ok(trim(&paragraphs.join("\n")).to_owned())
}

#[cfg(test)]
mod tests;
