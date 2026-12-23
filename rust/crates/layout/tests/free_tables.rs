//! Tables at a place of their own, and the text that goes around them.

use serde_json::Map;
use vecscribe_fonts::{FontLibrary, Typeface};
use vecscribe_geometry::Point;
use vecscribe_layout::{Element, HandStyle, HandStyleData, LayoutError, MAX_PAGES, NoteResult, Reach, SheetSpec, layout_note};
use vecscribe_text::{Format, parse_text};

const TEXT: &str = "Определённый интеграл от функции на отрезке есть предел интегральных сумм при стремлении \
    наибольшей длины частичного отрезка к нулю, если этот предел существует и не зависит ни от способа разбиения \
    отрезка, ни от выбора точек. Геометрически он равен площади криволинейной трапеции под графиком функции, \
    взятой со знаком. Формула Ньютона и Лейбница связывает интеграл с первообразной и сводит вычисление площадей \
    к разности двух значений одной функции на концах отрезка интегрирования.";

fn typeface() -> Typeface {
    let library = FontLibrary::new("no such folder");
    Typeface::new(library.chain(None).expect("the fonts of the program")).expect("a typeface")
}

fn sheet() -> SheetSpec {
    SheetSpec::named("notebook", &Map::new()).expect("a sheet")
}

fn try_on(text: &str, sheet: &SheetSpec) -> Result<NoteResult, LayoutError> {
    let style = HandStyle::new(HandStyleData { jitter: 0.0, ..HandStyleData::default() }).expect("a style");
    layout_note(&parse_text(text, Format::Markdown).expect("a text"), sheet, typeface(), &style, None)
}

fn lay_out(text: &str) -> NoteResult {
    try_on(text, &sheet()).expect("a note")
}

/// A table of so many rows under its names, with these settings.
fn table(settings: &str, rows: usize) -> String {
    let rows: String = (1..=rows).map(|n| format!("| сила {n} | F | ньютон |\n")).collect();
    format!("<!-- table: {settings} -->\n| величина | знак | единица |\n|---|---|---|\n{rows}")
}

fn free(note: &NoteResult) -> Vec<&Element> {
    note.elements.iter().filter(|e| e.free).collect()
}

/// Nothing but the table itself is written where it stands.
fn is_clear(note: &NoteResult) -> bool {
    free(note).iter().all(|e| {
        let near = |w: &&vecscribe_layout::WrittenWord| {
            w.sheet == e.sheet && w.x < e.x + e.width && w.x + w.width > e.x && w.y > e.y && w.y < e.y + e.height
        };
        note.words.iter().filter(|w| w.block != e.block).all(|w| !near(&w))
    })
}

fn letters(note: &NoteResult, block: impl Fn(usize) -> bool) -> String {
    note.words.iter().filter(|w| block(w.block)).flat_map(|w| w.text.chars()).filter(|c| c.is_alphanumeric()).collect()
}

/// The number of the block of the table.
fn block_of(note: &NoteResult) -> usize {
    free(note)[0].block
}

#[test]
fn it_stands_where_it_says_and_the_text_goes_around_it() {
    let (text, put) = (format!("{TEXT}\n\n{TEXT}"), table("20 15 25 x=80 y=50", 3));
    let note = lay_out(&format!("{TEXT}\n\n{put}\n{TEXT}"));
    let [e] = free(&note)[..] else { panic!("one table") };
    assert_eq!((e.sheet, e.x, e.y, e.width, e.height), (0, 80.0, 50.0, 60.0, 40.0));
    assert_eq!((&*e.columns, e.began, e.goes_on), (&[20.0, 15.0, 25.0][..], false, false));
    assert!(is_clear(&note));
    let beside = |w: &&vecscribe_layout::WrittenWord| w.sheet == 0 && w.y > 52.0 && w.y < 88.0 && w.block != e.block;
    assert!(note.words.iter().filter(beside).count() > 5, "there is text beside it");
    assert!(note.words.iter().filter(beside).all(|w| w.x + w.width < 80.0), "on its wider side");
    // the text is all there and in order, whatever its lines are, and no gap is left where the table is written
    assert_eq!(letters(&note, |b| b != e.block), letters(&lay_out(&text), |_| true));
    let elsewhere = lay_out(&format!("{TEXT}\n\n{}\n{TEXT}", table("x=20 y=20 sheet=9", 3)));
    let own = block_of(&elsewhere);
    let places = |note: &NoteResult, own: usize| -> Vec<(f64, f64)> {
        note.words.iter().filter(|w| w.block != own).map(|w| (w.x, w.y)).collect()
    };
    assert_eq!(places(&elsewhere, own), places(&lay_out(&text), usize::MAX));
}

#[test]
fn it_is_as_wide_as_in_the_text_until_it_asks_for_more() {
    for settings in ["", "20 * 30", "* 40 *", "noheader"] {
        let there = lay_out(&table(settings, 4));
        let put = lay_out(&table(&format!("{settings} x=0 y=60"), 4));
        assert_eq!(there.elements[0].columns, free(&put)[0].columns, "{settings}");
        assert_eq!(there.elements[0].height, free(&put)[0].height, "{settings}");
    }
    // in the text there is no room for so much
    let (there, put) = (lay_out(&table("60 40 50", 4)), lay_out(&table("60 40 50 x=0 y=60", 4)));
    assert!(there.elements[0].width < 149.0, "{:?}", there.elements[0]);
    assert_eq!(free(&put)[0].columns, [60.0, 40.0, 50.0]);
    assert!(free(&lay_out(&table("300 300 300 x=0 y=0", 2)))[0].width <= 165.0 + 1e-6);
}

#[test]
fn it_stays_within_the_reach() {
    let reach = Reach { left: 12.0, top: 9.0, right: 150.0, bottom: 190.0 };
    let sheet = sheet().within(reach).expect("a smaller sheet");
    for (x, y) in [(0, 0), (500, 500), (0, 500), (500, 0), (60, 170)] {
        for rows in [2, 9, 40] {
            let text = format!("{}\n{TEXT}", table(&format!("30 20 30 x={x} y={y}"), rows));
            let note = try_on(&text, &sheet).expect("a note");
            let all = note.pages.iter().flat_map(|p| p.marks.iter().flatten().flatten());
            let inside = |p: &Point| (12.0 - 1e-6..=150.0 + 1e-6).contains(&p.x) && (9.0 - 1e-6..=190.0 + 1e-6).contains(&p.y);
            assert!(all.clone().all(inside), "{rows} rows at {x}, {y}");
            assert!(is_clear(&note), "{rows} rows at {x}, {y}");
        }
    }
}

#[test]
fn one_higher_than_a_sheet_goes_on_at_the_top_of_the_next() {
    let body = |note: &NoteResult| letters(note, |b| b == block_of(note)).replace("величиназнакединица", "");
    for (y, sheet) in [(120, 1), (0, 1), (500, 1), (120, 2), (60, 7)] {
        for rows in [20, 30, 60] {
            let note = lay_out(&format!("{TEXT}\n\n{}\n{TEXT}\n\n{TEXT}", table(&format!("x=30 y={y} sheet={sheet}"), rows)));
            let said = format!("{rows} rows at {y} on {sheet}");
            let pieces = free(&note);
            let count = pieces.len();
            assert!(count > 1, "{said}");
            for (n, e) in pieces.iter().enumerate() {
                assert_eq!((e.x, e.sheet, e.began, e.goes_on), (30.0, pieces[0].sheet + n, n > 0, n + 1 < count), "{said}");
                assert!(e.y >= 0.0 && e.y + e.height <= 205.0 + 1e-6, "{said}");
                assert!(n == 0 || e.y == pieces[1].y, "{said}");
                // the names of the columns are above every piece, and never alone
                let first: String =
                    note.words.iter().filter(|w| w.block == e.block && w.sheet == e.sheet).map(|w| &*w.text).collect();
                assert!(
                    first.starts_with("величина") && first.chars().filter(|c| c.is_alphabetic()).count() > 25,
                    "{said}: {first}"
                );
            }
            let all: String = (1..=rows).map(|n| format!("сила{n}Fньютон")).collect();
            assert_eq!(body(&note), all, "{said}");
            assert!(is_clear(&note), "{said}");
            assert_eq!(
                letters(&note, |b| b != pieces[0].block),
                letters(&lay_out(&format!("{TEXT}\n\n{TEXT}\n\n{TEXT}")), |_| true)
            );
            assert!(note.pages.iter().all(|p| !p.marks.is_empty()), "{said}: no sheet is left empty");
        }
    }
}

#[test]
fn a_row_higher_than_a_sheet_is_cut() {
    let cell = "слово ".repeat(260);
    let note =
        lay_out(&format!("<!-- table: 60 30 x=10 y=40 -->\n| что | где |\n|---|---|\n| {} | тут |\n| ещё | там |", cell.trim()));
    let pieces = free(&note);
    assert!(pieces.len() > 1 && pieces.iter().all(|e| e.y + e.height <= 205.0));
    assert_eq!(note.words.iter().filter(|w| w.text == "слово").count(), 260);
    assert_eq!(note.words.iter().filter(|w| w.text == "там").count(), 1);
}

#[test]
fn merged_cells_and_several_free_things() {
    let merged = "<!-- table: 30 20 30 x=60 y=20 -->\n| а | << | б |\n|---|---|---|\n| в | г | ^^ |\n| ^^ | д | е |\n";
    let (there, put) = (lay_out(&merged.replace(" x=60 y=20", "")), lay_out(merged));
    let moved = |note: &NoteResult| -> Vec<(i64, i64)> {
        let e = &note.elements[0];
        let points = note.pages[0].marks.iter().flatten().flatten();
        points.map(|p| (((p.x - e.x) * 1e4).round() as i64, ((p.y - e.y) * 1e4).round() as i64)).collect()
    };
    assert_eq!(moved(&there), moved(&put), "it is drawn the same anywhere");
    let note = lay_out(&format!("{}\n{merged}\n{TEXT}\n\n{}", table("x=10 y=120", 4), table("x=20 y=30 sheet=2", 30)));
    assert!(free(&note).len() >= 4 && is_clear(&note));
}

#[test]
fn a_table_in_the_text_says_that_it_goes_on() {
    let note = lay_out(&format!("{TEXT}\n\n{}\n{TEXT}\n\n{}", table("", 30), table("", 2)));
    let parts: Vec<(bool, bool, bool)> = note.elements.iter().map(|e| (e.free, e.began, e.goes_on)).collect();
    let [first, between @ .., last, other] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((*first, *last, *other), ((false, false, true), (false, true, false), (false, false, false)));
    assert!(between.iter().all(|part| *part == (false, true, true)));
}

#[test]
fn one_of_too_many_sheets_is_refused() {
    let long = lay_out(&table("x=0 y=0 sheet=4000000000", 40));
    assert!(long.pages.len() == free(&long).len() && !long.pages[0].marks.is_empty());
    assert_eq!(try_on(&table("x=0 y=0", MAX_PAGES * 20), &sheet()).err(), Some(LayoutError::TooLong));
}
