//! As tests/test_notes.py and tests/test_tables.py of the Python version; the rest of tests/test_docx.py is held
//! against what Python answered, in tests/golden.rs.

use super::*;
use crate::zip::tests::zip_of;

fn docx(body: &str) -> Vec<u8> {
    let document = format!("<w:document xmlns:w=\"{W}\"><w:body>{body}</w:body></w:document>");
    zip_of(&[("word/document.xml", &document)])
}

fn table(block: &Block) -> &Table {
    match &block.kind {
        Kind::Table(table) => table,
        other => panic!("no table: {other:?}"),
    }
}

#[test]
fn headings_paragraphs_and_tables_are_read() {
    let data = docx(concat!(
        r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>T</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r></w:p>"#,
        r#"<w:tbl><w:tr><w:tc><w:p><w:r><w:t>1</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#
    ));
    let blocks = parse_docx(&data).expect("a Word file");
    assert!(matches!(
        [&blocks[0].kind, &blocks[1].kind, &blocks[2].kind],
        [Kind::Heading { level: 1 }, Kind::Paragraph { .. }, Kind::Table(_)]
    ));
    assert_eq!((blocks[1].align, blocks[1].spans[0].underline), (Align::Right, true));
    assert_eq!(table(&blocks[2]).rows[0][0].as_ref().map(Cell::text).as_deref(), Some("1"));
}

#[test]
fn entities_and_garbage_are_refused() {
    let entities = zip_of(&[("word/document.xml", r#"<!DOCTYPE a [<!ENTITY x "y">]><a/>"#)]);
    let error = parse_docx(&entities).expect_err("entities");
    assert_eq!(error.to_string(), "word/document.xml contains entity declarations");
    assert_eq!(parse_docx(b"not a zip").expect_err("no zip").to_string(), "not a readable .docx file: File is not a zip file");
}

fn tc(text: &str, props: &str, jc: &str) -> String {
    let align = if jc.is_empty() { String::new() } else { format!(r#"<w:pPr><w:jc w:val="{jc}"/></w:pPr>"#) };
    let paragraphs: String = text.split('/').map(|t| format!("<w:p>{align}<w:r><w:t>{t}</w:t></w:r></w:p>")).collect();
    format!("<w:tc><w:tcPr>{props}</w:tcPr>{paragraphs}</w:tc>")
}

#[test]
fn word_tables_keep_their_merges_header_and_alignment() {
    let body = format!(
        "<w:sdt><w:sdtContent><w:tbl><w:tr><w:trPr><w:tblHeader/></w:trPr>{}{}</w:tr><w:tr><w:trPr><w:tblHeader/></w:trPr>{}{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl></w:sdtContent></w:sdt>",
        tc("Имя", r#"<w:vMerge w:val="restart"/>"#, ""),
        tc("Оценки", r#"<w:gridSpan w:val="2"/>"#, "center"),
        tc("", "<w:vMerge/>", ""),
        tc("1", "", ""),
        tc("2", "", ""),
        tc("Иван/Петров", "", ""),
        tc("5", "", "right"),
    );
    let blocks = parse_docx(&docx(&body)).expect("a Word file");
    let [b] = blocks.as_slice() else { panic!("one table: {blocks:?}") };
    let texts: Vec<Vec<Option<String>>> =
        table(b).rows.iter().map(|row| row.iter().map(|c| c.as_ref().map(Cell::text)).collect()).collect();
    let some = |t: &str| Some(t.to_owned());
    assert_eq!(
        texts,
        vec![
            vec![some("Имя"), some("Оценки"), None],
            vec![None, some("1"), some("2")],
            vec![some("Иван\nПетров"), some("5"), some("")]
        ]
    );
    let cell = |r: usize, c: usize| table(b).rows[r][c].clone().expect("a cell");
    assert_eq!(
        ((cell(0, 0).down, cell(0, 0).across), (cell(0, 1).down, cell(0, 1).across), table(b).header),
        ((2, 1), (1, 2), 2)
    );
    assert_eq!((cell(0, 1).align, cell(2, 1).align), (Align::Center, Align::Right));
}

#[test]
fn parts_stay_in_the_package() {
    assert_eq!(part("media/a.png"), "word/media/a.png");
    assert_eq!(part("/word/media/a.png"), "word/media/a.png");
    assert_eq!(part("../customXml/a.png"), "customXml/a.png");
    assert_eq!(part("../../a.png"), "");
    assert_eq!(part("http://example.com/a.png"), "");
    assert_eq!(part("//host/a.png"), "");
    assert_eq!(part("a\\b.png"), "");
    assert_eq!(normpath("/../x"), "/x");
    assert_eq!(
        vml_sizes("width:72pt;height: 36.5pt ; width:1in"),
        vec![
            ("width".to_owned(), "72pt".to_owned()),
            ("height".to_owned(), "36.5pt".to_owned()),
            ("width".to_owned(), "1in".to_owned())
        ]
    );
    assert_eq!(
        (length(Some("36000"), Some(1.0 / 36000.0)), length(Some("1.2.3"), Some(1.0)), length(Some(".5"), Some(2.0))),
        (Some(1.0), None, Some(1.0))
    );
}

#[test]
fn files_nested_without_end_are_refused() {
    let body = format!("{}<w:p><w:r><w:t>x</w:t></w:r></w:p>{}", "<w:sdt>".repeat(3000), "</w:sdt>".repeat(3000));
    let text = format!("<w:document xmlns:w=\"{W}\"><w:body>{body}</w:body></w:document>");
    assert_eq!(xml::nesting(&text), 3005);
    let error = parse_docx(&docx(&body)).expect_err("too deep");
    assert_eq!(error.to_string(), "not a readable .docx file: too deeply nested");
    let shallow = format!("<w:p>{}<w:r><w:t>x</w:t></w:r>{}</w:p>", "<w:sdt>".repeat(100), "</w:sdt>".repeat(100));
    assert_eq!(parse_docx(&docx(&shallow)).expect("a paragraph")[0].spans, vec![Span::new("x")]);
}

#[test]
fn pictures_larger_than_the_limits_are_not_read() {
    let png = "\u{89}PNG fake picture";
    let rels = "<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"r1\" Target=\"media/a.png\"/><Relationship Id=\"r2\" Target=\"media/b.png\"/></Relationships>";
    let data = zip_of(&[("word/_rels/document.xml.rels", rels), ("word/media/a.png", png), ("word/media/b.png", png)]);
    let archive = Archive::new(&data).expect("a package");
    let ids = |id: &str| vec![id.to_owned()];
    let mut pictures = Pictures::new(&archive).expect("its relations");
    pictures.most = png.len() as u64 - 1;
    assert_eq!(pictures.picture(&ids("r1"), None), None);
    let mut pictures = Pictures::new(&archive).expect("its relations");
    pictures.room = png.len() as u64 + 5;
    let names: Vec<Option<String>> =
        ["r1", "r1", "r2"].iter().map(|id| pictures.picture(&ids(id), None).map(|picture| picture.name)).collect();
    assert_eq!(names, vec![Some("a.png".to_owned()), Some("a.png".to_owned()), None]);
}
