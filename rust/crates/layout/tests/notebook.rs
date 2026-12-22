//! Notes on sheets: what the golden files do not say outright.

use std::sync::Arc;

use serde_json::Map;
use vecscribe_fonts::{FontLibrary, StrokeFont, Typeface};
use vecscribe_geometry::Point;
use vecscribe_layout::{
    HandStyle, HandStyleData, LayoutError, MAX_PAGES, NoteResult, Part, PictureStrokes, Problem, Reach, SheetSpec, layout_note,
};
use vecscribe_text::model::{Block, Figure, Kind, Picture, Span};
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

fn points(note: &NoteResult) -> impl Iterator<Item = Point> + '_ {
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

/// How many strokes of a note belong to each part, in the order of [`Part::ALL`].
fn counted(note: NoteResult) -> [usize; Part::ALL.len()] {
    let mut count = [0; Part::ALL.len()];
    for page in note.pages {
        let strokes = page.strokes();
        let (same, parts) = page.into_strokes_and_parts();
        assert_eq!((strokes == same, parts.len()), (true, strokes.len()), "one part for every stroke, and no stroke changed");
        parts.iter().for_each(|&part| count[part as usize] += 1);
    }
    count
}

#[test]
fn every_stroke_knows_what_it_belongs_to() {
    let style = HandStyle::default();
    let of = |text: &str| counted(lay_out(text, &style));
    let [text, rest @ ..] = of("Текст ~~зачёркнутый~~ и <u>подчёркнутый</u>\n\n> цитата\n\n- пункт\n\n---\n\n`код`");
    assert!(text > 40 && rest == [0; 4], "{text} {rest:?}");
    let [text, heading, formula, ..] = of("# Заголовок $x^2$");
    assert!(text == 0 && heading >= 9 && formula >= 2, "{text} {heading} {formula}");
    let [text, heading, formula, table, picture] = of("Слово\n\n$$\\int_0^1 x\\,dx$$\n");
    assert!(text >= 5 && heading == 0 && formula >= 4 && table + picture == 0);
    // four lines of a table of two rows and one column, or more when they are drawn in pieces; the words in it are text
    let [text, _, formula, table, picture] = of("| а | $b$ |\n|---|---|\n| б | в |\n");
    assert!(text >= 3 && formula >= 1 && table >= 6 && picture == 0, "{text} {formula} {table}");
}

#[test]
fn the_strokes_of_a_picture_are_told_from_the_words_below_it() {
    let draw = &mut |_: &Picture, _: f64, _: f64| -> Result<PictureStrokes, Problem> {
        let line = |y: f64| vec![(0.0, y).into(), (20.0, y).into()];
        let strokes = (0..7).map(f64::from).map(line).collect();
        Ok(PictureStrokes { strokes, width: 20.0, height: 6.0, missing: Vec::new(), least: 10.0 })
    };
    let file = Picture { name: "photo.jpg".into(), data: b"x".to_vec(), ..Picture::default() };
    let blocks = [Block::new(Kind::Picture(Figure::Picture(file)), vec![Span::new("подпись")])];
    let note = layout_note(&blocks, &sheet(), typeface(), &HandStyle::default(), Some(draw)).expect("a note");
    let [text, _, _, _, picture] = counted(note);
    assert!(text >= 7 && picture == 7, "{text} {picture}");
}

#[test]
fn parts_follow_their_strokes_over_the_sheets_and_through_a_shaky_joined_hand() {
    let style = HandStyleData { jitter: 0.5, joined: true, ..HandStyleData::default() };
    let style = HandStyle::new(style).expect("a style");
    let text = "# Глава\n\nТекст с формулой $a+b$ в строке.\n\n| а | б |\n|---|---|\n| в | г |\n\n".repeat(25);
    let note = lay_out(&text, &style);
    assert!(note.pages.len() > 2);
    let once = counted(lay_out("# Глава\n\n", &style));
    let [_, heading, formula, table, picture] = counted(note);
    assert_eq!((heading, picture), (25 * once[1], 0));
    assert!(formula >= 75 && table >= 150);
}

/// Letters written in several ways differ in width: each takes the room of its own, or neighbours run into each other.
#[test]
fn a_letter_takes_the_room_of_the_way_it_is_written() {
    let boxed = |w: f64| vec![[(0.0, 0.0), (w, 0.0), (w, -500.0), (0.0, -500.0), (0.0, 0.0)].map(Point::from).to_vec()];
    let mut font = StrokeFont { name: "two ways".to_owned(), units: 1000, ..StrokeFont::default() };
    font.glyphs = "аеимнопрстух".chars().map(|ch| (ch.to_string(), boxed(150.0))).collect();
    for ch in ["н", "о"] {
        font.more.insert(ch.to_owned(), vec![boxed(900.0)]);
    }
    let face = Typeface::new(vec![Arc::new(font)]).expect("a typeface");
    let blocks = parse_text("ононононон ононононон ононононон", Format::Plain).expect("a text");
    let style = HandStyle::new(HandStyleData { slant: 0.0, ..HandStyleData::default() }).expect("a style");
    let note = layout_note(&blocks, &sheet(), face, &style, None).expect("a note");
    let mut widths = Vec::new();
    let sides = |stroke: &[Point]| {
        let xs = stroke.iter().map(|p| p.x);
        (xs.clone().fold(f64::INFINITY, f64::min), xs.fold(f64::NEG_INFINITY, f64::max), stroke[0].y)
    };
    let letters: Vec<_> = note.pages.iter().flat_map(|p| p.marks.iter().flatten()).map(|stroke| sides(stroke)).collect();
    for pair in letters.windows(2) {
        let ((left, right, y), (next, _, below)) = (pair[0], pair[1]);
        widths.push(right - left);
        assert!((below - y).abs() > 3.0 || next > right - 0.3, "{pair:?}");
    }
    let wide = widths.iter().filter(|&&w| w > 3.0).count();
    assert!((8..=21).contains(&wide), "both ways are written: {wide} of {}", widths.len());
}
