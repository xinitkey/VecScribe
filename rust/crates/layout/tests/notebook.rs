//! Notes on sheets: what the golden files do not say outright.

use serde_json::Map;
use vecscribe_fonts::{FontLibrary, Typeface};
use vecscribe_layout::{
    HandStyle, HandStyleData, LayoutError, MAX_PAGES, NoteResult, PictureStrokes, Problem, Reach, SheetSpec, layout_note,
};
use vecscribe_text::model::{Block, Figure, Kind, Picture};
use vecscribe_text::{Format, parse_text};

fn typeface() -> Typeface {
    let library = FontLibrary::new("no such folder");
    Typeface::new(library.chain(None).expect("the fonts of the program")).expect("a typeface")
}

fn sheet() -> SheetSpec {
    SheetSpec::named("notebook", &Map::new()).expect("a sheet")
}

fn lay_out(text: &str, style: &HandStyle) -> NoteResult {
    let blocks = parse_text(text, Format::Markdown).expect("a text");
    layout_note(&blocks, &sheet(), typeface(), style, None).expect("a note")
}

fn points(note: &NoteResult) -> impl Iterator<Item = vecscribe_geometry::Point> + '_ {
    note.pages.iter().flat_map(|p| p.marks.iter().flatten().flatten().copied())
}

#[test]
fn a_paragraph_stays_on_its_sheet() {
    let note = lay_out("Конспект лекции: интеграл и производная.", &HandStyle::default());
    assert_eq!(note.pages.len(), 1);
    assert!(note.missing.is_empty());
    let s = sheet();
    assert!(points(&note).all(|p| (0.0..=s.width).contains(&p.x) && (0.0..=s.height).contains(&p.y)));
    let words: Vec<&str> = note.words.iter().map(|w| w.text.as_str()).collect();
    assert_eq!(words, ["Конспект", "лекции:", "интеграл", "и", "производная."]);
    assert!(note.words.windows(2).all(|w| w[0].x + w[0].width < w[1].x), "words follow each other");
}

#[test]
fn the_same_seed_writes_the_same_letters() {
    let text = "Один и тот же текст $x^2$";
    let other = HandStyle::new(HandStyleData { seed: 2, ..HandStyleData::default() }).expect("a style");
    assert_eq!(lay_out(text, &HandStyle::default()), lay_out(text, &HandStyle::default()));
    assert_ne!(lay_out(text, &HandStyle::default()).pages, lay_out(text, &other).pages);
}

#[test]
fn what_cannot_be_drawn_is_told() {
    let note = lay_out("漢字 и $\\unknowncommand{x}$", &HandStyle::default());
    assert_eq!(note.missing, ["\\unknowncommand", "字", "漢"]);
}

#[test]
fn a_formula_wider_than_its_column_does_not_stop_the_note() {
    // Python 0.3.12 fell over the empty rest of the formula when a word followed it in its cell
    let small = HandStyle::new(HandStyleData { x_height: 3.0, ..HandStyleData::default() }).expect("a style");
    let long = "электромагнитный".repeat(3);
    let text = format!("| $\\frac{{abcdefgh}}{{x}}$ слово | {long} | {long} |\n|---|---|---|\n");
    let blocks = parse_text(&text, Format::Markdown).expect("a text");
    let a5 = SheetSpec::named("a5", &Map::new()).expect("a sheet");
    let note = layout_note(&blocks, &a5, typeface(), &small, None).expect("a note");
    let words: Vec<_> = note.words.iter().filter(|w| w.text == "слово").collect();
    let ([word], [table]) = (&words[..], &note.elements[..]) else { panic!("one word, one table") };
    assert!(table.x < word.x && word.x < table.x + table.columns[0], "the word is in the first column");
    assert!(table.y < word.y && word.y < table.y + table.height);
    let bars: Vec<_> = note.pages[0]
        .marks
        .iter()
        .filter_map(|m| match &m[..] {
            [s] if s.len() == 2 && s[0].y == s[1].y && table.x < s[0].x && s[0].x < word.x + 5.0 => Some(s[0].y),
            _ => None,
        })
        .collect();
    assert!(matches!(bars[..], [bar] if bar < word.y), "the fraction is drawn above the word: {bars:?}");
}

#[test]
fn a_note_has_at_most_so_many_sheets() {
    let text = "слово\n\n<!-- pagebreak -->\n\n".repeat(MAX_PAGES + 1);
    let blocks = parse_text(&text, Format::Markdown).expect("a text");
    let found = layout_note(&blocks, &sheet(), typeface(), &HandStyle::default(), None);
    assert_eq!(found, Err(LayoutError::TooLong));
    let text = "слово\n\n<!-- pagebreak -->\n\n".repeat(MAX_PAGES - 1) + "слово";
    let blocks = parse_text(&text, Format::Markdown).expect("a text");
    let note = layout_note(&blocks, &sheet(), typeface(), &HandStyle::default(), None).expect("a note");
    assert_eq!(note.pages.len(), MAX_PAGES);
}

#[test]
fn nothing_goes_where_the_pen_cannot() {
    let reach = Reach { left: 30.0, top: 40.0, right: 120.0, bottom: 150.0 };
    let s = sheet().within(reach).expect("a smaller sheet");
    let style = HandStyle::new(HandStyleData { jitter: 2.0, slant: 30.0, ..HandStyleData::default() }).expect("a style");
    let text = "# Заголовок\n\n- пункт **жирный** ~~зачёркнутый~~\n\n> цитата\n\n$$\\sum_{i=1}^{n} \\frac{1}{i^2}$$\n\n| a | b |\n|---|---|\n| 1 | 2 |";
    let blocks = parse_text(&text.repeat(3), Format::Markdown).expect("a text");
    let note = layout_note(&blocks, &s, typeface(), &style, None).expect("a note");
    let ok = |p: &vecscribe_geometry::Point| (30.0..=120.0).contains(&p.x) && (40.0..=150.0).contains(&p.y);
    // letters that are not joined: every point is held within the reach
    assert!(points(&note).all(|p| ok(&p)));
}

#[test]
fn pictures_that_are_not_drawn_are_counted() {
    let lost = |figure| Block::new(Kind::Picture(figure), Vec::new());
    let file = Picture { name: "photo.jpg".into(), ..Picture::default() };
    let qr = Picture { name: "code.qr".into(), data: b"text".to_vec(), ..Picture::default() };
    let blocks = [lost(Figure::LostPicture), lost(Figure::LostEquation), lost(Figure::Picture(file)), lost(Figure::Picture(qr))];
    let refuse = &mut |_: &Picture, _: f64, _: f64| -> Result<PictureStrokes, Problem> {
        Err(Problem { code: "qr_empty".into(), values: Map::new(), message: "nothing".into() })
    };
    let note = layout_note(&blocks, &sheet(), typeface(), &HandStyle::default(), Some(refuse)).expect("a note");
    let counted: Vec<(&str, usize)> = note.left_out.iter().map(|(k, v)| (k.as_str(), *v)).collect();
    assert_eq!(counted, [("equation", 1), ("file", 1), ("picture", 1)]);
    assert_eq!(note.problems.len(), 1, "a fenced picture says why it is not drawn");
    assert!(note.pages[0].marks.is_empty());
}
