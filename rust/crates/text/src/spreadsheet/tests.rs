//! As tests/test_tables.py of the Python version.

use super::*;
use crate::files::decode_text;
use crate::model::Table;
use crate::repr;
use crate::zip::tests::zip_of;

fn xlsx(rows: &str, extra: &str, styles: &str, shared: &[&str], book: &str, files: &[(&str, &str)]) -> Vec<u8> {
    let s = S;
    let workbook =
        format!("<workbook xmlns=\"{s}\" xmlns:r=\"{R}\"><sheets><sheet name=\"Лист\" r:id=\"i1\"/>{book}</sheets></workbook>");
    let rels = format!(
        "<Relationships xmlns=\"{P}\"><Relationship Id=\"i1\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"i2\" Target=\"/xl/worksheets/sheet2.xml\"/></Relationships>"
    );
    let sheet = format!("<worksheet xmlns=\"{s}\"><sheetData>{rows}</sheetData>{extra}</worksheet>");
    let strings = format!("<sst xmlns=\"{s}\">{}</sst>", shared.iter().map(|t| format!("<si>{t}</si>")).collect::<String>());
    let style_sheet = format!("<styleSheet xmlns=\"{s}\">{styles}</styleSheet>");
    let mut members = vec![
        ("xl/workbook.xml".to_owned(), workbook),
        ("xl/_rels/workbook.xml.rels".to_owned(), rels),
        ("xl/worksheets/sheet1.xml".to_owned(), sheet),
        ("xl/sharedStrings.xml".to_owned(), strings),
    ];
    if !styles.is_empty() {
        members.push(("xl/styles.xml".to_owned(), style_sheet));
    }
    for (name, data) in files {
        members.push(((*name).to_owned(), data.replace("<worksheet", &format!("<worksheet xmlns=\"{s}\""))));
    }
    let members: Vec<(&str, &str)> = members.iter().map(|(n, d)| (n.as_str(), d.as_str())).collect();
    zip_of(&members)
}

fn table(block: &Block) -> &Table {
    match &block.kind {
        Kind::Table(table) => table,
        other => panic!("no table: {other:?}"),
    }
}

fn texts(block: &Block) -> Vec<Vec<Option<String>>> {
    table(block).rows.iter().map(|row| row.iter().map(|c| c.as_ref().map(Cell::text)).collect()).collect()
}

fn spans(block: &Block) -> Vec<((usize, usize), (usize, usize))> {
    let mut out = Vec::new();
    for (r, row) in table(block).rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if let Some(cell) = cell.as_ref().filter(|cell| cell.down > 1 || cell.across > 1) {
                out.push(((r, c), (cell.down, cell.across)));
            }
        }
    }
    out
}

fn some(rows: &[&[&str]]) -> Vec<Vec<Option<String>>> {
    rows.iter().map(|row| row.iter().map(|t| (!t.is_empty()).then(|| (*t).to_owned())).collect()).collect()
}

#[test]
fn an_excel_book_is_read_as_it_was_shown() {
    let rows = concat!(
        r#"<row r="2"><c r="B2" t="s"><v>0</v></c><c r="C2" t="inlineStr"><is><t>Кол-во</t></is></c><c r="D2" t="s"><v>1</v></c></row>"#,
        r#"<row r="3"><c r="B3" t="str"><v>Болт</v></c><c r="C3"><v>12</v></c><c r="D3" s="1"><v>1234.5</v></c></row>"#,
        r#"<row r="4" hidden="1"><c r="B4" t="str"><v>скрыто</v></c></row>"#,
        r#"<row r="5"><c r="B5" t="b"><v>1</v></c><c r="C5" t="e"><v>#DIV/0!</v></c><c r="D5" s="2"><v>45000</v></c></row>"#,
        r#"<row r="6"><c r="B6" t="str"><v>Итого</v></c></row>"#
    );
    let styles = concat!(
        r##"<numFmts><numFmt numFmtId="170" formatCode="#,##0.00\ &quot;₽&quot;"/></numFmts><cellXfs><xf numFmtId="0"/><xf numFmtId="170"/>"##,
        r#"<xf numFmtId="14"><alignment horizontal="center"/></xf></cellXfs>"#
    );
    let shared = ["<t>Имя</t>", "<r><t>Це</t></r><r><t>на</t></r><rPh><t>x</t></rPh>"];
    let data = xlsx(rows, r#"<mergeCells><mergeCell ref="B6:D6"/></mergeCells>"#, styles, &shared, "", &[]);
    let blocks = parse_xlsx(&data, None).expect("a book");
    let [b] = blocks.as_slice() else { panic!("one table: {blocks:?}") };
    let mut want =
        some(&[&["Имя", "Кол-во", "Цена"], &["Болт", "12", "1\u{202f}234,50\u{a0}₽"], &["ИСТИНА", "#ДЕЛ/0!", "15.03.2023"]]);
    want.push(vec![Some("Итого".to_owned()), None, None]);
    assert_eq!(texts(b), want);
    assert_eq!((spans(b), table(b).header), (vec![((3, 0), (1, 3))], 1));
    let align = |r: usize, c: usize| table(b).rows[r][c].as_ref().map(|c| c.align);
    assert_eq!((align(1, 1), align(1, 0), align(2, 2)), (Some(Align::Right), Some(Align::Left), Some(Align::Center)));
}

#[test]
fn several_sheets_have_headings_and_hidden_ones_are_left_out() {
    let second = r#"<worksheet><sheetData><row><c t="str"><v>второй</v></c></row></sheetData></worksheet>"#;
    let book = r#"<sheet name="Два" r:id="i2"/><sheet name="тайный" state="hidden" r:id="i1"/>"#;
    let data = xlsx("<row><c><v>1</v></c></row>", "", "", &[], book, &[("xl/worksheets/sheet2.xml", second)]);
    let kinds: Vec<(String, String)> = parse_xlsx(&data, None)
        .expect("a book")
        .iter()
        .filter(|b| b.kind != Kind::Blank)
        .map(|b| (if matches!(b.kind, Kind::Heading { .. }) { "heading" } else { "table" }.to_owned(), b.text()))
        .collect();
    let want = [("heading", "Лист"), ("table", ""), ("heading", "Два"), ("table", "")];
    assert_eq!(kinds, want.map(|(k, t)| (k.to_owned(), t.to_owned())));
    assert_eq!(texts(&parse_xlsx(&data, Some(&[2])).expect("a sheet")[0]), some(&[&["второй"]]));
    let error = parse_xlsx(&data, Some(&[3])).expect_err("no such sheet");
    assert_eq!((error.to_string().as_str(), error.code()), ("the book has 2 sheets; no sheet 3", "DocumentError"));
}

#[test]
fn numbers_look_like_in_the_spreadsheet() {
    let cases = [
        ("1234.5", "General", "1234,5"),
        ("0.1", "General", "0,1"),
        ("3", "0.00", "3,00"),
        ("1234567.891", "#,##0", "1\u{202f}234\u{202f}568"),
        ("-5.5", "#,##0.00", "-5,50"),
        ("-5.5", "0.0;(0.0)", "(5,5)"),
        ("0", "0;-0;нет", "нет"),
        ("0.256", "0%", "26%"),
        ("0.256", "0.0%", "25,6%"),
        ("1.5", "0.0##", "1,5"),
        ("1.23456", "0.0##", "1,235"),
        ("5", "0\" шт.\"", "5\u{a0}шт."),
        ("7", "000", "007"),
        ("12", "[$₽-419]#,##0", "₽12"),
        ("45000", "dd.mm.yyyy", "15.03.2023"),
        ("45000.5", "dd/mm/yy h:mm", "15/03/23 12:00"),
        ("0.75", "h:mm:ss", "18:00:00"),
        ("1.5", "[h]:mm", "36:00"),
        ("45000", "d mmmm yyyy", "15 марта 2023"),
        ("45000", "mmm.yy", "мар.23"),
        ("0.0423611", "mm:ss", "01:00"),
        ("1e20", "General", "1e+20"),
        ("abc", "0.00", "abc"),
        ("-0.001", "0.00", "0,00"),
        ("2", "@", "2"),
        // small numbers are written without an exponent
        ("0.0000001", "0.0000000", "0,0000001"),
        ("1.0E-10", "0.0000000", "0,0000000"),
        ("1e-10", "0.00000000000", "0,00000000010"),
        ("0.00000012", "#,##0.0000000", "0,0000001"),
        ("-0.0000001", "0.0000000", "-0,0000001"),
        ("0.000000049", "0.0000000", "0,0000000"),
        ("1e-9", "0.0%", "0,0%"),
        ("0.000000001", "0.000000000%", "0,000000100%"),
        ("1E+2", "0.0", "100,0"),
        // many figures
        ("1234567890123456789.1234567891", "0.0000000000", "1234567890123456789,1234567891"),
    ];
    for (value, format, shown) in cases {
        assert_eq!(format_number(value, format, false).as_deref(), Ok(shown), "{value} in {format}");
    }
    let many = format_number("99999999999999999999.5", &format!("0.{}", "0".repeat(20)), false).expect("a number");
    assert!(many.starts_with("99999999999999999999,5"), "{many}");
    assert_eq!(format_number("0", "dd.mm.yyyy", true).as_deref(), Ok("01.01.1904"));
}

#[test]
fn what_is_no_number_stays_as_it_is() {
    for value in ["NaN", "-NaN", "sNaN", "Infinity", "-inf", "1e999999", "1e400"] {
        for format in ["General", "0.00", "#,##0", "0%", "dd.mm.yyyy", "0;-0;нет"] {
            assert_eq!(format_number(value, format, false).as_deref(), Ok(value), "{value} in {format}");
        }
    }
}

#[test]
fn an_opendocument_book_is_read_with_its_spans_and_spaces() {
    let ns = concat!(
        r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" "#,
        r#"xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0""#
    );
    let body = concat!(
        r#"<table:table table:name="Л"><table:table-row><table:table-cell table:number-columns-spanned="2"><text:p>Шапка</text:p></table:table-cell>"#,
        r#"<table:covered-table-cell/></table:table-row><table:table-row><table:table-cell><text:p>a<text:s text:c="2"/>b</text:p><text:p>c</text:p></table:table-cell>"#,
        r#"<table:table-cell><text:p>1,50</text:p></table:table-cell><table:table-cell table:number-columns-repeated="1000"/></table:table-row>"#,
        r#"<table:table-row table:number-rows-repeated="1048000"><table:table-cell/></table:table-row></table:table>"#
    );
    let content = format!("<office:document-content {ns}><office:body>{body}</office:body></office:document-content>");
    let blocks = parse_ods(&zip_of(&[("content.xml", &content)]), None).expect("a book");
    let [b] = blocks.as_slice() else { panic!("one table") };
    assert_eq!(texts(b), vec![vec![Some("Шапка".to_owned()), None], vec![Some("a  b\nc".to_owned()), Some("1,50".to_owned())]]);
    assert_eq!(spans(b), vec![((0, 0), (1, 2))]);
}

#[test]
fn tables_between_commas_semicolons_and_tabs_are_read() {
    let utf16: Vec<u8> =
        [&[0xFF, 0xFE][..], &"имя\tцена\nБолт\t1,5\n\t\nГайка\t2".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>()]
            .concat();
    let cp1251 = [
        &[0xE8, 0xEC, 0xFF][..],
        b";",
        &[0xF6, 0xE5, 0xED, 0xE0],
        b"\n",
        &[0xC1, 0xEE, 0xEB, 0xF2],
        b";1,5\n\n",
        &[0xC3, 0xE0, 0xE9, 0xEA, 0xE0],
        b";2\n",
    ]
    .concat();
    let cases: [(Vec<u8>, bool); 3] =
        [(cp1251, false), ("имя,цена\nБолт,\"1,5\"\n,\nГайка,2".as_bytes().to_vec(), false), (utf16, true)];
    for (data, tabs) in cases {
        let blocks = parse_csv(&decode_text(&data), tabs).expect("a table");
        let [b] = blocks.as_slice() else { panic!("one table") };
        let full: Vec<Vec<Option<String>>> =
            texts(b).into_iter().filter(|row| row.iter().any(|t| t.as_ref().is_some_and(|t| !t.is_empty()))).collect();
        assert_eq!(full, some(&[&["имя", "цена"], &["Болт", "1,5"], &["Гайка", "2"]]));
        assert_eq!(table(b).header, 1);
    }
}

#[test]
fn broken_books_and_tables_are_refused() {
    let code = |e: DocumentError| e.code();
    assert_eq!(parse_xlsx(b"", None).map_err(code), Err("sheet_unreadable"));
    assert_eq!(parse_xlsx(b"junk", None).map_err(code), Err("sheet_unreadable"));
    assert_eq!(parse_ods(b"junk", None).map_err(code), Err("sheet_unreadable"));
    assert_eq!(parse_csv("", false).map_err(code), Err("sheet_empty"));
    assert_eq!(parse_csv(" ;; \n;;", false).map_err(code), Err("sheet_empty"));
    assert_eq!(parse_xlsx(&xlsx("", "", "", &[], "", &[]), None).map_err(code), Err("sheet_empty"));
    let missing = parse_xlsx(&xlsx(r#"<row><c t="s"><v>9</v></c></row>"#, "", "", &[], "", &[]), None).expect_err("no string 9");
    assert_eq!(
        (missing.code(), missing.to_string()),
        ("sheet_unreadable", "not a readable .xlsx file: list index out of range".to_owned())
    );
    let wrong = parse_xlsx(&xlsx(r#"<row r="x"><c><v>1</v></c></row>"#, "", "", &[], "", &[]), None).expect_err("no row x");
    assert_eq!(wrong.to_string(), "not a readable .xlsx file: invalid literal for int() with base 10: 'x'");
    let empty = parse_xlsx(&zip_of(&[("a", "b")]), None).expect_err("no book");
    assert_eq!(empty.to_string(), "not a readable .xlsx file: \"There is no item named 'xl/workbook.xml' in the archive\"");
}

#[test]
fn a_huge_sheet_is_refused() {
    let text = vec!["1;2;3;4;5"; 5000].join("\n");
    assert_eq!(parse_csv(&text, false).map_err(|e| e.code()), Err("sheet_large"));
}

#[test]
fn integers_are_read_as_python_reads_them() {
    let value = |t: &str| int(t).map_err(|e| matches!(e, Fault::Other(_)));
    assert_eq!((value(" 1_000 "), value("-7"), value("+3"), value("١٢")), (Ok(1000), Ok(-7), Ok(3), Ok(12)));
    for bad in ["", "_1", "1_", "1__0", "1.0", "--1"] {
        assert!(value(bad).is_err(), "{bad}");
    }
    assert_eq!((at(&[1, 2, 3], -1).ok(), at(&[1, 2, 3], 3).ok()), (Some(3), None));
    assert_eq!((place("$B$12"), place("AAA1"), place("a1"), place("B12345678")), (Some((11, 1)), Some((0, 702)), None, None));
    assert_eq!(repr("it's"), "\"it's\"");
}
