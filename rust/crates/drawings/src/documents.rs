//! `document/__init__.py`: a file of any kind as blocks, or as a text that gives the same note.

use vecscribe_text::docx::parse_docx;
use vecscribe_text::error::{DocumentError, ErrorValue};
use vecscribe_text::files::decode_text;
use vecscribe_text::model::{Block, Figure, Kind, Picture};
use vecscribe_text::picture::is_fenced;
use vecscribe_text::spreadsheet::{parse_csv, parse_ods, parse_xlsx};
use vecscribe_text::writer::to_markdown;
use vecscribe_text::{Format, parse_text};

use crate::pdf_text::parse_pdf;

/// `os.path.splitext(filename)[1].lower()`.
fn ending(filename: &str) -> String {
    crate::extension(filename).to_lowercase()
}

/// Stores a picture of a file and tells the name a text mentions it by.
pub type Keep<'k> = &'k mut dyn FnMut(&Picture) -> Result<String, DocumentError>;

/// How a file of text with this ending is written: `TEXT_EXTENSIONS`.
#[must_use]
pub fn text_format(extension: &str) -> Option<Format> {
    match extension {
        ".txt" | ".text" => Some(Format::Plain),
        ".md" | ".markdown" => Some(Format::Markdown),
        _ => None,
    }
}

/// Reads a file by its ending; `pages` (from 1) applies to PDF and to the sheets of a book.
///
/// # Errors
///
/// For old Office files, kinds nobody reads, and files that cannot be read.
pub fn load_document(data: &[u8], filename: &str, pages: Option<&[i64]>) -> Result<Vec<Block>, DocumentError> {
    let ext = ending(filename);
    if let Some(format) = text_format(&ext) {
        return parse_text(&decode_text(data), format);
    }
    match ext.as_str() {
        ".docx" => parse_docx(data),
        ".xlsx" | ".xlsm" => parse_xlsx(data, pages),
        ".ods" => parse_ods(data, pages),
        ".csv" | ".tsv" => parse_csv(&decode_text(data), ext == ".tsv"),
        ".xls" | ".doc" => Err(DocumentError::File {
            message: format!("old {ext} files are not read: save it as {ext}x"),
            code: "file_old",
            values: vec![("ext", ErrorValue::Text(ext.clone()))],
        }),
        ".pdf" => parse_pdf(data, pages),
        _ => {
            let kind = if ext.is_empty() { filename } else { &ext };
            Err(DocumentError::file(format!("unsupported file type: {kind}"), "DocumentError"))
        }
    }
}

/// What [`load_document`] reads, as a text that gives the same note, and how it is written.
///
/// `keep` stores a picture and tells the name the text mentions it by; without it the text has none.
///
/// # Errors
///
/// As [`load_document`], and what `keep` refuses.
pub fn file_as_text(
    data: &[u8],
    filename: &str,
    pages: Option<&[i64]>,
    keep: Option<Keep<'_>>,
) -> Result<(String, Format), DocumentError> {
    let ext = ending(filename);
    if let Some(format) = text_format(&ext) {
        return Ok((decode_text(data).replace("\r\n", "\n"), format));
    }
    let blocks = load_document(data, filename, pages)?;
    let blocks: Vec<Block> = match keep {
        None => blocks
            .into_iter()
            .filter(|b| match &b.kind {
                Kind::Picture(Figure::Picture(picture)) => is_fenced(&picture.name),
                Kind::Picture(_) => false,
                _ => true,
            })
            .collect(),
        Some(keep) => {
            let mut kept = Vec::with_capacity(blocks.len());
            for mut block in blocks {
                if let Kind::Picture(Figure::Picture(picture)) = &mut block.kind
                    && !is_fenced(&picture.name)
                {
                    picture.name = keep(picture)?;
                    picture.data = Vec::new();
                }
                kept.push(block);
            }
            kept
        }
    };
    Ok((to_markdown(&blocks), Format::Markdown))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endings_are_found_as_splitext_finds_them() {
        let cases = [("a.DOCX", ".docx"), ("dir.x/a", ""), (".bashrc", ""), ("..a.b", ".b"), ("a.", "."), ("...", ""), ("", "")];
        for (name, ext) in cases {
            assert_eq!(ending(name), ext, "{name}");
        }
    }

    #[test]
    fn files_are_read_by_their_ending() {
        let blocks = load_document("Привет\r\n\r\nмир".as_bytes(), "a.TXT", None).expect("a text");
        assert_eq!(blocks.iter().map(Block::text).collect::<Vec<_>>(), ["Привет", "", "мир"]);
        let old = load_document(b"", "a.xls", None).expect_err("old");
        assert_eq!((old.code(), old.to_string()), ("file_old", "old .xls files are not read: save it as .xlsx".to_owned()));
        assert_eq!(old.values(), vec![("ext", ErrorValue::Text(".xls".to_owned()))]);
        assert_eq!(load_document(b"", "a.exe", None).expect_err("unknown").to_string(), "unsupported file type: .exe");
        assert_eq!(load_document(b"", "README", None).expect_err("unknown").to_string(), "unsupported file type: README");
        assert_eq!(file_as_text(b"a\r\nb", "a.md", None, None).ok(), Some(("a\nb".to_owned(), Format::Markdown)));
        let (text, format) = file_as_text(b"name;price\ntea;12\n", "a.csv", None, None).expect("a table");
        assert_eq!(
            (text.as_str(), format),
            ("<!-- table: noheader -->\n| name | price |\n| --- | --- |\n| tea | 12 |\n", Format::Markdown)
        );
    }
}
