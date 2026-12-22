//! Pictures at a place of their own, and the text that goes around them.

use serde_json::{Map, Value};
use vecscribe_fonts::{FontLibrary, Typeface};
use vecscribe_geometry::Point;
use vecscribe_layout::{Element, HandStyle, HandStyleData, NoteResult, PictureStrokes, Problem, Reach, SheetSpec, layout_note};
use vecscribe_text::model::{Block, Figure, Kind, Picture};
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

/// A frame two thirds as high as it is wide; 60 mm if nothing is asked.
fn draw(p: &Picture, width: f64, height: f64) -> Result<PictureStrokes, Problem> {
    let w = p.width.unwrap_or(60.0).min(width).min(height * 1.5);
    let h = w / 1.5;
    let corners = [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h), (0.0, 0.0)].map(|(x, y)| Point::new(x, y));
    Ok(PictureStrokes { strokes: vec![corners.to_vec()], width: w, height: h, missing: Vec::new(), least: 10.0 })
}

fn blocks(text: &str) -> Vec<Block> {
    let mut blocks = parse_text(text, Format::Markdown).expect("a text");
    for block in &mut blocks {
        if let Kind::Picture(Figure::Picture(p)) = &mut block.kind {
            p.data = vec![1];
        }
    }
    blocks
}

fn lay_out_on(text: &str, sheet: &SheetSpec) -> NoteResult {
    let style = HandStyle::new(HandStyleData { jitter: 0.0, ..HandStyleData::default() }).expect("a style");
    layout_note(&blocks(text), sheet, typeface(), &style, Some(&mut draw)).expect("a note")
}

fn lay_out(text: &str) -> NoteResult {
    lay_out_on(text, &sheet())
}

fn free(note: &NoteResult) -> Vec<&Element> {
    note.elements.iter().filter(|e| e.free).collect()
}

/// Nothing is written over a free picture; its own strokes are its edges.
fn is_clear(note: &NoteResult) -> bool {
    free(note).iter().all(|e| {
        let inside = |p: &Point| p.x > e.x + 0.1 && p.x < e.x + e.width - 0.1 && p.y > e.y + 0.1 && p.y < e.y + e.height - 0.1;
        let crosses = |s: &Vec<Point>| {
            s.windows(2).any(|pair| {
                (0..=20).any(|i| {
                    let t = f64::from(i) / 20.0;
                    inside(&Point::new(pair[0].x + (pair[1].x - pair[0].x) * t, pair[0].y + (pair[1].y - pair[0].y) * t))
                })
            })
        };
        !note.pages[e.sheet].marks.iter().flatten().any(crosses)
    })
}

/// The letters of the words in the order they are written, without the hyphens at the ends of lines.
fn letters(note: &NoteResult) -> String {
    note.words.iter().flat_map(|w| w.text.chars()).filter(|c| c.is_alphanumeric()).collect()
}

#[test]
fn it_stands_where_it_says_and_the_text_goes_around_it() {
    let note = lay_out(&format!("{TEXT}\n\n![](a.png){{width=60 x=80 y=50}}\n\n{TEXT}"));
    let [e] = free(&note)[..] else { panic!("one picture") };
    assert_eq!((e.sheet, e.x, e.y, e.width, e.height), (0, 80.0, 50.0, 60.0, 40.0));
    assert!(is_clear(&note));
    let beside = |w: &&vecscribe_layout::WrittenWord| w.sheet == 0 && w.y > 52.0 && w.y < 88.0;
    assert!(note.words.iter().filter(beside).count() > 5, "there is text beside it");
    assert!(note.words.iter().filter(beside).all(|w| w.x + w.width < 80.0), "on its wider side");
    assert!(note.words.iter().any(|w| w.y > 95.0 && w.x > 90.0), "and below it over the whole width");
    // the text is all there and in order, whatever its lines are
    assert_eq!(letters(&note), letters(&lay_out(&format!("{TEXT}\n\n{TEXT}"))));
}

#[test]
fn its_line_leaves_no_gap_in_the_text() {
    let with = lay_out(&format!("{TEXT}\n\n![](a.png){{x=20 y=170 sheet=2}}\n\n{TEXT}"));
    let without = lay_out(&format!("{TEXT}\n\n{TEXT}"));
    assert_eq!(with.words.len(), without.words.len());
    assert!(with.words.iter().zip(&without.words).all(|(a, b)| (a.x, a.y) == (b.x, b.y)));
    let list = |between: &str| lay_out(&format!("- один\n- два\n{between}\n- три\n\n# Тема\n\n{TEXT}"));
    let (with, without) = (list("\n![](a.png){x=80 y=140 sheet=2}\n"), list(""));
    assert_eq!(free(&with).len(), 1);
    assert!(with.words.iter().zip(&without.words).all(|(a, b)| (a.x, a.y) == (b.x, b.y)), "nor in a list");
}

#[test]
fn text_in_every_shape_keeps_clear_of_it_wherever_it_is() {
    let formula = "$$\\int_0^1 \\frac{x^2+1}{\\sqrt{x}} dx = \\sum_{n=1}^{\\infty} \\frac{1}{n^2}$$";
    let table = "| величина | обозначение | единица |\n|---|---|---|\n".to_owned() + &"| сила | F | ньютон |\n".repeat(7);
    let text = format!(
        "# Интеграл и его свойства\n\n{TEXT}\n\n- первый пункт списка, в котором больше одной строки, чтобы было что обходить\n\
         - второй\n  - вложенный пункт, тоже длинный, длиннее одной строки листа\n\n> Цитата, которая занимает не одну строку, \
         а две или три, смотря сколько места.\n\n```\nfor i in range(10):\n    print(i, i * i)\n```\n\n{formula}\n\n---\n\n{table}\n\
         ![](b.png){{width=50 align=right}}\n\n{TEXT}"
    );
    // the names of the columns are written again on the next sheet
    let columns = "величинаобозначениеединица";
    let whole = letters(&lay_out(&text)).replace(columns, "");
    for (width, x, y) in [
        (60, 0, 0),
        (60, 105, 20),
        (40, 55, 60),
        (90, 40, 100),
        (30, 20, 130),
        (120, 20, 90),
        (150, 0, 40),
        (25, 70, 70),
        (60, 20, 160),
        (45, 110, 110),
    ] {
        for sheet in 1..=3 {
            let line = format!("![Рис. 1. Подпись](a.png){{width={width} x={x} y={y} sheet={sheet}}}\n\n");
            for text in [format!("{line}{text}"), format!("{text}\n\n{line}")] {
                let note = lay_out(&text);
                assert!(is_clear(&note), "{width} mm at {x}, {y} on {sheet}");
                let written = letters(&note).replace("Рис1Подпись", "").replace(columns, "");
                assert_eq!(written, whole, "{width} mm at {x}, {y} on {sheet}");
            }
        }
    }
}

#[test]
fn it_stays_within_the_reach_with_its_caption() {
    let reach = Reach { left: 12.0, top: 9.0, right: 150.0, bottom: 190.0 };
    let sheet = sheet().within(reach).expect("a smaller sheet");
    for (x, y) in [(0, 0), (500, 500), (0, 500), (500, 0), (60, 170)] {
        let caption = "Рис. 1. Подпись, которая длиннее своего рисунка и занимает несколько строк";
        let note = lay_out_on(&format!("![{caption}](a.png){{width=45 x={x} y={y}}}\n\n{TEXT}"), &sheet);
        let [e] = free(&note)[..] else { panic!("one picture") };
        assert!(e.x >= 12.0 && e.x + e.width <= 150.0 + 1e-9 && e.y >= 9.0, "{e:?}");
        let lines: Vec<f64> = note.words.iter().filter(|w| w.block == 0).map(|w| w.y).collect();
        assert!(lines.iter().all(|&y| y > e.y + e.height && y <= 190.0), "{x}, {y}: {lines:?} under {e:?}");
        let all = note.pages.iter().flat_map(|p| p.marks.iter().flatten().flatten());
        assert!(all.clone().all(|p| (12.0..=150.0).contains(&p.x) && (9.0..=190.0).contains(&p.y)));
        assert!(is_clear(&note));
    }
    // as high as the sheet, and a caption of many lines: the picture is made smaller
    let caption = "слово ".repeat(60);
    let note = lay_out_on(&format!("![{}](a.png){{width=1000 x=0 y=0}}", caption.trim()), &sheet);
    assert!(note.words.iter().all(|w| w.y <= 190.0) && free(&note)[0].height > 60.0);
}

#[test]
fn a_sheet_that_is_full_of_pictures_is_left_to_them() {
    let whole = "![](a.png){width=1000 x=0 y=0}\n\n![](b.png){width=1000 x=0 y=80}\n\n";
    let note = lay_out(&format!("{whole}{TEXT}"));
    assert_eq!(note.pages.len(), 2);
    assert!(note.words.iter().all(|w| w.sheet == 1));
    // a sheet nothing is written on yet is still turned by the break after a picture
    let note = lay_out(&format!("![](a.png){{x=20 y=20}}\n\n<!-- pagebreak -->\n\n{TEXT}"));
    assert!(note.pages.len() == 2 && note.words.iter().all(|w| w.sheet == 1));
}

#[test]
fn sheets_the_text_does_not_get_to_are_not_left_empty() {
    let note = lay_out(&format!(
        "{TEXT}\n\n![](a.png){{x=20 y=20 sheet=9}}\n\n![](b.png){{x=20 y=80 sheet=9}}\n\n![](c.png){{x=20 y=20 sheet=40}}"
    ));
    assert_eq!(free(&note).iter().map(|e| e.sheet).collect::<Vec<_>>(), [1, 1, 2]);
    assert!(note.pages.len() == 3 && note.pages.iter().all(|p| !p.marks.is_empty()));
    let alone = lay_out("![](a.png){x=20 y=20 sheet=5}");
    assert_eq!((alone.pages.len(), free(&alone)[0].sheet), (1, 0));
}

#[test]
fn a_place_takes_both_lengths() {
    for options in ["x=20", "y=20", "x=20 y=", "x=a y=20", "x=20 y=nan", "sheet=2"] {
        let note = lay_out(&format!("{TEXT}\n\n![](a.png){{{options}}}"));
        assert!(free(&note).is_empty() && note.elements.len() == 1, "{options}");
    }
    let note = lay_out(&format!("{TEXT}\n\n![](a.png){{x=20,5 y=60mm sheet=0}}"));
    assert_eq!((free(&note)[0].x, free(&note)[0].y, free(&note)[0].sheet), (20.5, 60.0, 0));
    let note = lay_out(&format!("{TEXT}\n\n![](a.png){{x=-5 y=60 sheet=x}}"));
    assert_eq!((free(&note)[0].x, free(&note)[0].sheet), (0.0, 0));
}

#[test]
fn mirrored_sheets_and_a_picture_on_the_second() {
    let mirrored = Map::from_iter([("mirror".to_owned(), Value::Bool(true))]);
    let sheet = SheetSpec::named("notebook", &mirrored).expect("a sheet");
    let text = format!("{TEXT}\n\n{TEXT}\n\n{TEXT}\n\n![](a.png){{width=70 x=10 y=30 sheet=2}}\n\n{TEXT}");
    let note = lay_out_on(&text, &sheet);
    assert!(note.pages.len() >= 2 && is_clear(&note));
    let beside = note.words.iter().filter(|w| w.sheet == 1 && w.y > 35.0 && w.y < 70.0);
    assert!(beside.clone().count() > 3 && beside.clone().all(|w| w.x > 80.0));
}
