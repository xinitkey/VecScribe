//! What the golden files do not show; every answer here is the one Python gives.

use vecscribe_text::error::{DocumentError, ErrorValue};
use vecscribe_text::formula::{
    self, Formula, Frac, FracSize, Gap, Grid, Limits, Lost, MarkKind, Node, Place, Row, Sym, SymKind, decimal_commas, sign,
};
use vecscribe_text::latex::parse_latex;
use vecscribe_text::markdown::{parse_inline, parse_with_places};
use vecscribe_text::mathtext::math_spans;
use vecscribe_text::model::{Align, Block, Cell, Figure, Kind, Picture, Shift, Span, Table, Task};
use vecscribe_text::picture::{is_drawing, is_fenced, is_photo};
use vecscribe_text::qr::{Level, read_qr, read_qr_with_align};
use vecscribe_text::tables::{from_texts, header_rows, is_number, make_table, trimmed};
use vecscribe_text::writer::{inline, to_markdown};
use vecscribe_text::{Format, parse_text, parse_text_with_places};

fn markdown(text: &str) -> Vec<Block> {
    parse_text(text, Format::Markdown).expect("a text that is read")
}

fn texts(spans: &[Span]) -> Vec<&str> {
    spans.iter().map(|span| span.text.as_str()).collect()
}

fn latex_of(source: &str) -> String {
    formula::latex(&Node::Row(parse_latex(source, Place::Line).tree))
}

fn text_of(source: &str) -> String {
    parse_latex(source, Place::Line).text()
}

// -- inline marks ---------------------------------------------------------------------------- //

#[test]
fn marks_inside_a_line() {
    let spans = parse_inline("a **b *c* d** ~~e~~ `f*g` \\*h [i](j \"k\") <https://l.m> ![n](o.png)");
    assert_eq!(texts(&spans), ["a ", "b ", "c", " d", " ", "e", " ", "f*g", " ", "*", "h ", "i", " ", "https://l.m", " ", "n"]);
    assert!(spans[2].underline && spans[2].wavy && !spans[3].wavy && spans[5].strike);
    assert!(spans.iter().skip(6).all(Span::eq_plain), "{spans:?}");
}

trait Plain {
    fn eq_plain(&self) -> bool;
}

impl Plain for Span {
    fn eq_plain(&self) -> bool {
        !self.underline && !self.wavy && !self.strike && self.shift == Shift::None && self.math.is_none()
    }
}

#[test]
fn underscores_inside_words_are_letters() {
    assert_eq!(texts(&parse_inline("snake_case_name and _it_")), ["snake_case_name and ", "it"]);
    assert_eq!(texts(&parse_inline("ж_a_")), ["ж_a_"]);
    assert_eq!(texts(&parse_inline("*a*b")), ["*a*b"]);
    assert_eq!(texts(&parse_inline("_a_ж")), ["_a_ж"]);
    assert_eq!(texts(&parse_inline("__a__b")), ["a", "b"]);
}

#[test]
fn backticks_find_their_like() {
    assert_eq!(texts(&parse_inline("``a`b``")), ["a`b"]);
    assert_eq!(texts(&parse_inline("``a`")), ["`a"]);
    assert_eq!(texts(&parse_inline("` `")), [" "]);
    assert_eq!(texts(&parse_inline("`````")), ["`"]);
    assert_eq!(texts(&parse_inline("``")), ["``"]);
    assert_eq!(texts(&parse_inline("`a\nb`")), ["`a\nb`"]);
}

#[test]
fn money_is_no_formula() {
    assert_eq!(texts(&parse_inline("5$ and 10$")), ["5$ and 10$"]);
    let spans = parse_inline("м$^2$ and $x$5");
    assert_eq!(texts(&spans), ["м", "2", " and $x$5"]);
    assert_eq!(spans[1].shift, Shift::Up);
    let spans = parse_inline("٣$_x$ $$y$$ $ z$");
    assert_eq!(texts(&spans), ["٣", "x", " ", "y", " $ z$"]);
    assert_eq!((spans[1].shift, spans[3].math.is_some()), (Shift::Down, true));
}

#[test]
fn a_formula_keeps_bold_but_not_italic() {
    let spans = parse_inline("***a $x$***");
    let formula = spans.iter().find(|span| span.math.is_some()).expect("a formula");
    assert!(formula.underline && !formula.wavy);
}

#[test]
fn marks_one_in_the_other_need_no_stack() {
    let count = 5000;
    let text = "_a ".repeat(count) + "b" + &"_".repeat(count);
    let spans = parse_inline(&text);
    assert_eq!(spans.len(), count);
    assert!(spans.iter().all(|span| span.wavy));
}

// -- Markdown --------------------------------------------------------------------------------- //

#[test]
fn places_are_lines() {
    let text = "# Title\n\npara one\npara two\n\n- a\n  goes on\n- b\n\n$$\nx\n$$\n\n| a |\n|---|\n| b |";
    let (blocks, places) = parse_text_with_places(text, Format::Markdown).expect("a text that is read");
    let kinds: Vec<&str> = blocks.iter().map(|block| kind(&block.kind)).collect();
    assert_eq!(
        kinds,
        ["heading", "blank", "paragraph", "blank", "list_item", "list_item", "blank", "paragraph", "blank", "table"]
    );
    assert_eq!(places, [0..1, 1..2, 2..4, 4..5, 5..7, 7..8, 8..9, 9..12, 12..13, 13..16]);
    assert_eq!(texts(&blocks[4].spans), ["a", " ", "goes on"]);
    let (_, places) = parse_with_places("```\n```\n").expect("a text that is read");
    assert!(places.is_empty());
    assert!(parse_text_with_places("a", Format::Plain).expect("plain text").1.is_empty());
}

fn kind(kind: &Kind) -> &'static str {
    match kind {
        Kind::Paragraph { .. } => "paragraph",
        Kind::Heading { .. } => "heading",
        Kind::ListItem { .. } => "list_item",
        Kind::Quote { .. } => "quote",
        Kind::Code => "code",
        Kind::Rule => "rule",
        Kind::Table(_) => "table",
        Kind::Picture(_) => "picture",
        Kind::Blank => "blank",
        Kind::PageBreak => "page_break",
    }
}

#[test]
fn lists_tasks_and_quotes() {
    let blocks = markdown("1. one\n   - [x] done\n     * [ ] open\n2) two\n> > deep\n> on\n>\n> next");
    let items: Vec<(usize, &str, Option<Task>)> = blocks
        .iter()
        .filter_map(|block| match &block.kind {
            Kind::ListItem { level, marker, task } => Some((*level, marker.as_str(), *task)),
            _ => None,
        })
        .collect();
    assert_eq!(items, [(0, "1.", None), (1, "", Some(Task::Done)), (2, "", Some(Task::Open)), (0, "2)", None)]);
    let quotes: Vec<(&Kind, String)> = blocks.iter().skip(4).map(|block| (&block.kind, block.text())).collect();
    assert_eq!(quotes, [(&Kind::Quote { level: 2 }, "deep on".to_owned()), (&Kind::Quote { level: 2 }, "next".to_owned())]);
}

#[test]
fn headings_rules_and_page_breaks() {
    let blocks = markdown("# A #\n####### seven\n   ## B ##  \n- - -\n\\PAGEBREAK\n<!--  pagebreak -->\n\\newpage x");
    assert_eq!(blocks[0].align, Align::Center);
    assert_eq!((blocks[0].text(), blocks[1].text()), ("A".to_owned(), "####### seven".to_owned()));
    assert_eq!((&blocks[2].kind, blocks[2].text()), (&Kind::Heading { level: 2 }, "B".to_owned()));
    let kinds: Vec<&str> = blocks.iter().skip(3).map(|block| kind(&block.kind)).collect();
    assert_eq!(kinds, ["rule", "page_break", "page_break", "paragraph"]);
}

#[test]
fn formulas_on_lines_of_their_own() {
    let blocks = markdown("$$\na +\nb\n$${size=250}\n\n$$x$$ {size = 20 %}\n\n$$y$$ trailing");
    assert_eq!(blocks[0].kind, Kind::Paragraph { indent: false, scale: 2.5 });
    assert_eq!((blocks[0].align, blocks[0].text()), (Align::Center, "a + b".to_owned()));
    assert_eq!(blocks[1].kind, Kind::Paragraph { indent: false, scale: 0.5 });
    let trailing = (&blocks[2].kind, blocks[2].text());
    assert_eq!(trailing, (&Kind::Paragraph { indent: true, scale: 1.0 }, "y trailing".to_owned()));
    let math = blocks[0].spans[0].math.as_ref().expect("a formula");
    assert_eq!((math.place, math.source.as_str()), (Place::Display, "a + b"));
}

#[test]
fn a_formula_has_sixty_lines_at_most() {
    let formula = |lines: usize| markdown(&format!("$$\n{}$$", "x\n".repeat(lines))).remove(0);
    let longest = formula(58);
    assert_eq!(
        (longest.align, &longest.kind, longest.spans[0].math.is_some()),
        (Align::Center, &Kind::Paragraph { indent: false, scale: 1.0 }, true)
    );
    let longer = formula(59);
    assert_eq!(
        (longer.align, &longer.kind, longer.spans[0].math.is_some()),
        (Align::Left, &Kind::Paragraph { indent: true, scale: 1.0 }, false)
    );
}

#[test]
fn hard_breaks_and_alignment() {
    let blocks = markdown("one  \ntwo\\\nthree\n-> centred <-\n-> right ->\n->   <-");
    let found: Vec<(String, Align)> = blocks.iter().map(|block| (block.text(), block.align)).collect();
    let want =
        [("one", Align::Left), ("two", Align::Left), ("three", Align::Left), ("centred", Align::Center), ("right", Align::Right)];
    assert_eq!(found[..5], want.map(|(text, align)| (text.to_owned(), align)));
    assert_eq!(found[5], (" ".to_owned(), Align::Center));
    assert_eq!(blocks[0].kind, Kind::Paragraph { indent: true, scale: 1.0 });
    assert_eq!(blocks[1].kind, Kind::Paragraph { indent: false, scale: 1.0 });
}

#[test]
fn blank_lines_stay_only_around_structure() {
    let kinds = |text: &str| markdown(text).iter().map(|block| kind(&block.kind)).collect::<Vec<_>>();
    assert_eq!(kinds("a\n\nb"), ["paragraph", "paragraph"]);
    assert_eq!(kinds("a\n\n# b"), ["paragraph", "blank", "heading"]);
    assert_eq!(kinds("- a\n\n- b\n\nc"), ["list_item", "list_item", "blank", "paragraph"]);
    assert_eq!(kinds("a\n\n&nbsp;\n\nb"), ["paragraph", "blank", "paragraph"]);
    assert_eq!(kinds("\n\n\na\n\n\n"), ["paragraph"]);
}

#[test]
fn pictures_in_a_text() {
    let text = "![A cap](photo.JPG){width=60,5mm mode=waves dark= align=right x=y width=bad}\n![b](a.txt)\n![c [d]](e.png)";
    let blocks = markdown(text);
    let Kind::Picture(Figure::Picture(picture)) = &blocks[0].kind else { panic!("{:?}", blocks[0]) };
    assert_eq!(picture.width, None);
    assert_eq!(picture.options, [("mode".to_owned(), "waves".to_owned())]);
    assert_eq!((blocks[0].align, blocks[0].text()), (Align::Right, "A cap".to_owned()));
    assert_eq!(blocks[1].text(), "b ![c [d]](e.png)");
    let blocks = markdown("![x](d.svg){width=1e9 thick=1 align=nowhere}");
    let Kind::Picture(Figure::Picture(picture)) = &blocks[0].kind else { panic!("{:?}", blocks[0]) };
    assert_eq!((picture.width, blocks[0].align), (Some(1000.0), Align::Center));
    assert!(is_photo("a.TIFF") && is_drawing("b.Svg") && !is_photo("c.svg") && is_fenced("code.qr") && !is_fenced("a.png"));
}

#[test]
fn fenced_blocks_that_are_pictures() {
    let blocks =
        markdown("Число 2,5\n```График\ny = x\nWIDTH = 70,5 mm\nalign\n= left\n```\n~~~qr\nhttps://a.b\nalign = right\n~~~");
    let Kind::Picture(Figure::Picture(graph)) = &blocks[1].kind else { panic!("{:?}", blocks[1]) };
    assert_eq!((graph.name.as_str(), graph.width, blocks[1].align), ("plot.graph", Some(70.5), Align::Left));
    let options = [("comma", "true"), ("fence", "график")].map(|(key, value)| (key.to_owned(), value.to_owned()));
    assert_eq!(graph.options, options);
    assert_eq!(graph.data, b"y = x\nWIDTH = 70,5 mm\nalign\n= left");
    assert_eq!(blocks[2].align, Align::Right);
    // only the first eighty letters of a line can be a setting
    let width = |spaces: usize| {
        let blocks = markdown(&format!("```graph\nwidth{}=3\ny = x\n```", " ".repeat(spaces)));
        match &blocks[0].kind {
            Kind::Picture(Figure::Picture(picture)) => picture.width,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!((width(73), width(74)), (Some(3.0), None));
    let blocks = markdown("```graph\nalign = rıght\n```\n```py\nx\n```");
    assert_eq!(blocks[0].align, Align::Center);
    assert_eq!(kind(&blocks[1].kind), "code");
}

// -- tables ------------------------------------------------------------------------------------ //

#[test]
fn tables_merge_cells() {
    let text = "<!-- table: 20 * 1234 12.5 right noheader -->\n| a | << | b |\n|:-|-:|:-:|\n| ^^ | ^^ | c<br/> d |\n| e \\| f |";
    let blocks = markdown(text);
    let Kind::Table(table) = &blocks[0].kind else { panic!("{:?}", blocks[0]) };
    assert_eq!((blocks[0].align, table.header), (Align::Right, 0));
    assert_eq!(table.widths, [Some(20.0), None, Some(12.5)]);
    let first = table.rows[0][0].as_ref().expect("a cell");
    assert_eq!((first.across, first.down, first.align), (2, 2, Align::Center));
    assert!(table.rows[0][1].is_none() && table.rows[1][0].is_none() && table.rows[1][1].is_none());
    let merged = table.rows[1][2].as_ref().expect("a cell");
    assert_eq!((texts(&merged.spans), merged.align), (vec!["c", "\n", "d"], Align::Center));
    assert_eq!(table.rows[2][0].as_ref().map(Cell::text), Some("e | f".to_owned()));
    assert_eq!(to_markdown(&blocks), format!("{}\n", write_back()));
}

fn write_back() -> &'static str {
    "<!-- table: 20 * 12.5 right noheader -->\n| a | << | b |\n| --- | --: | :-: |\n| ^^ | << | c<br>d |\n| e \\| f |   |   |"
}

#[test]
fn a_table_at_a_place_of_its_own() {
    let place = |options: &str| {
        let blocks = markdown(&format!("<!-- table: {options} -->\n| a | b |\n|---|---|\n| c | d |"));
        let Kind::Table(table) = &blocks[0].kind else { panic!("{:?}", blocks[0]) };
        (table.place.map(|p| (p.sheet, p.x, p.y)), table.widths.clone(), to_markdown(&blocks))
    };
    let (at, widths, written) = place("20 * noheader x=20,5 y=40mm sheet=2");
    assert_eq!((at, widths), (Some((2, 20.5, 40.0)), vec![Some(20.0), None]));
    assert_eq!(written.lines().next(), Some("<!-- table: 20 * noheader x=20.5 y=40 sheet=2 -->"));
    // the first sheet need not be said, and the last word counts
    let (at, _, written) = place("x=5 x=7 y=-3 sheet=1");
    assert_eq!((at, written.lines().next()), (Some((1, 7.0, 0.0)), Some("<!-- table: x=7 y=0 -->")));
    for options in ["x=20", "y=20", "x= y=20", "x=a y=20", "x=nan y=20", "sheet=2"] {
        assert_eq!(place(options).0, None, "{options}");
    }
}

#[test]
fn odd_shapes_are_cells_of_their_own() {
    let blocks = markdown("| a | b |\n|---|---|\n| ^^ | << |");
    let Kind::Table(table) = &blocks[0].kind else { panic!("{:?}", blocks[0]) };
    let shapes: Vec<Option<(usize, usize)>> =
        table.rows.iter().flatten().map(|cell| cell.as_ref().map(|c| (c.across, c.down))).collect();
    assert_eq!(shapes, [Some((1, 1)); 4]);
}

#[test]
fn tables_are_clipped() {
    let tall = Cell { across: 5, down: 5, ..Cell::default() };
    let block = make_table(vec![vec![None, Some(tall)], vec![Some(Cell::default())]], 3, &[Some(1.0); 4], &[Align::Right]);
    let Kind::Table(table) = &block.kind else { panic!("{block:?}") };
    let shapes: Vec<Option<(usize, usize, Align)>> =
        table.rows.iter().flatten().map(|cell| cell.as_ref().map(|c| (c.across, c.down, c.align))).collect();
    assert_eq!(shapes, [Some((1, 1, Align::Left)), Some((1, 2, Align::Left)), Some((1, 1, Align::Right)), None]);
    assert_eq!((table.header, &*table.widths), (2, &[Some(1.0), Some(1.0)][..]));
}

#[test]
fn numbers_and_names_of_columns() {
    for number in ["5", " -1 000,50 ₽", "−3", "12\u{a0}345.6\u{202f}€", "٣٣", "+ 7", "5 %", "1,5"] {
        assert!(is_number(number), "{number:?}");
    }
    for word in ["", "1,", ",5", "--1", "€", "1.5,5", "x5", "5%%", "1 000.000.000", "²"] {
        assert!(!is_number(word), "{word:?}");
    }
    let rows =
        |rows: &[&[&str]]| rows.iter().map(|row| row.iter().map(|text| (*text).to_owned()).collect()).collect::<Vec<Vec<_>>>();
    assert_eq!(header_rows(&rows(&[&["Name", "Price", ""], &["a", "1"], &["b", "2"]])), 1);
    assert_eq!(header_rows(&rows(&[&["Name", "5"], &["a", "1"], &["b", "2"]])), 0);
    assert_eq!(header_rows(&rows(&[&["Name", "Price"], &["a", "1"]])), 0);
    assert_eq!(trimmed(&rows(&[&["", ""], &["", "a", ""], &["", "", "b"], &[" "]])), rows(&[&["a", ""], &["", "b"]]));
    let block = from_texts(&rows(&[&["Name", "Price"], &["a", "1"], &["b", ""]]), None);
    let Kind::Table(Table { rows: cells, header, .. }) = &block.kind else { panic!("{block:?}") };
    assert_eq!(*header, 1);
    assert_eq!(cells[1][1].as_ref().map(|cell| cell.align), Some(Align::Right));
    assert_eq!(cells[2][1].as_ref().map(|cell| cell.spans.len()), Some(0));
}

#[test]
fn too_many_cells_are_refused() {
    let wide = "|a".repeat(1100) + "\n|-|\n" + &"|\n".repeat(1000);
    let error = parse_text(&wide, Format::Markdown).expect_err("too many cells");
    assert_eq!(error, DocumentError::TableLarge);
    assert_eq!((error.code(), error.to_string()), ("sheet_large", "the table has too many cells".to_owned()));
}

// -- plain text ----------------------------------------------------------------------------- //

#[test]
fn plain_text_is_read_line_by_line() {
    let blocks = parse_text("  one  \r\n\r\n-> two <-\x0cthree\n| a |\n|-|\n\n\n", Format::Plain).expect("plain text");
    let kinds: Vec<&str> = blocks.iter().map(|block| kind(&block.kind)).collect();
    assert_eq!(kinds, ["paragraph", "blank", "paragraph", "page_break", "paragraph", "table"]);
    assert_eq!((blocks[0].text(), &blocks[0].kind), ("one".to_owned(), &Kind::Paragraph { indent: true, scale: 1.0 }));
    assert_eq!((blocks[2].text(), blocks[2].align), ("two".to_owned(), Align::Center));
    assert_eq!("html".parse::<Format>(), Err(DocumentError::UnknownFormat("html".to_owned())));
}

// -- formulas -------------------------------------------------------------------------------- //

#[test]
fn formulas_are_read() {
    assert_eq!(text_of("\\frac{a+b}{2} \\cdot \\sqrt[3]{x}"), "(a + b)/2 · 3√x");
    assert_eq!(text_of("\\sum\\limits_{i=1}^n i^2"), "∑_(i = 1)^n i^2");
    assert_eq!(text_of("\\lim_{x \\to 0} \\frac{\\sin x}{x}"), "lim_(x → 0) (sin x)/x");
    assert_eq!(text_of("f(2,5) = f(2, 5)"), "f(2,5) = f(2, 5)");
    assert_eq!(text_of("90^\\circ + x'' + \\not= \\not\\in \\not x"), "90° + x^(′′) + ≠ ∉ x");
    assert_eq!(text_of("\\begin{pmatrix} a & b \\\\ c \\end{pmatrix}"), "(a b; c)");
    assert_eq!(text_of("\\left\\{ x \\middle| y \\right."), "{x ∣ y");
    assert_eq!(text_of("\\text{a~b} \\operatorname{rot} x \\mathbb{RZ} \\unknown \\tag{1}"), "a brot xℝℤ\\unknown(1)");
    assert_eq!(text_of("скорость равна v"), "скорость равна v");
    assert_eq!(text_of("\\tan x \\cot y \\max_{a} b"), "tg xctg ymax_a b");
}

#[test]
fn formulas_are_written_back() {
    assert_eq!(latex_of("\\binom{n}{k} \\pmatrix x"), "\\binom{n}{k}\\pmatrix x");
    assert_eq!(latex_of("\\begin{cases} a & b \\\\ c \\end{cases}"), "\\begin{cases}a & b \\\\ c & \\end{cases}");
    assert_eq!(latex_of("\\begin{array}{lr} a \\end{array}"), "\\begin{array}{l}a\\end{array}");
    assert_eq!(latex_of("\\vec{ab} \\hat x \\tan x"), "\\overrightarrow{ab}\\hat{x}\\tg x");
    assert_eq!(latex_of("\\alpha b \\left< x \\right>"), "\\alpha b\\left<x\\right>");
    assert_eq!(latex_of("\\overset{a}{=} \\underbrace{x}_{n}"), "\\overset{a}{=}\\underbrace{x}_{n}");
    assert_eq!(latex_of("\\xrightarrow[a]{b} \\int\\nolimits_0 x"), "\\xrightarrow[a]{b}\\int\\nolimits_{0} x");
    assert_eq!(latex_of("\\, \\; \\quad \\! ~"), "\\,\\;\\quad \\!\\ ");
}

#[test]
fn parts_that_are_not_read_from_latex_are_written() {
    let gap = |width| formula::latex(&Node::Gap(Gap { width }));
    assert_eq!([gap(0.3), gap(0.375), gap(1.0), gap(9.0)], ["\\,", "\\:", "\\enspace ", "\\qquad "]);
    let letters = Node::Sym(Sym::new("α\nb%$&{", SymKind::Ord));
    assert_eq!(formula::latex(&letters), "\\alpha\n b\\%\\&\\{");
    let grid = Node::Grid(Grid { rows: vec![vec![Sym::new("a", SymKind::Ord).into()], Vec::new()], align: vec![Align::Left] });
    assert_eq!(formula::latex(&grid), "\\begin{array}{l}a \\\\ \\end{array}");
    assert_eq!(formula::plain(&grid), "a; ");
    let frac = Node::Frac(Frac {
        top: Box::new(Sym::new("1", SymKind::Ord).into()),
        bottom: Box::new(Row::default().into()),
        bar: false,
        size: FracSize::Text,
    });
    assert_eq!(formula::latex(&frac), "\\begin{matrix}1 \\\\ \\end{matrix}");
    let formula = Formula::of(Node::Lost(Lost { name: " \\x ".to_owned() }), Place::Display);
    assert_eq!((formula.source.as_str(), formula.tree.items.len()), ("\\x", 1));
    assert_eq!(MarkKind::of_accent('\u{20d7}'), Some(MarkKind::Vec));
    assert_eq!(MarkKind::of_accent('x'), None);
}

#[test]
fn rows_join_letters_and_brackets() {
    let items: Vec<Node> = "(2,5)".chars().map(|c| sign(c).into()).collect();
    let row: Row = decimal_commas(items).into_iter().collect();
    let [Node::Fence(fence)] = &*row.items else { panic!("{row:?}") };
    assert_eq!(formula::plain(&fence.body), "2,5");
    let many: Row = "(".repeat(31).chars().chain(")".repeat(31).chars()).map(|c| Node::from(sign(c))).collect();
    let Node::Fence(outer) = &many.items[0] else { panic!("{many:?}") };
    assert_eq!(formula::plain(&outer.body).len(), 59);
}

#[test]
fn scripts_and_limits() {
    let formula = parse_latex("\\sum\\nolimits_a^b x_1_2^3", Place::Line);
    let [Node::Big(big), Node::Script(script)] = &*formula.tree.items else { panic!("{formula:?}") };
    assert_eq!(big.limits, Limits::Behind);
    assert_eq!(formula::plain(script.sub.as_deref().expect("an index")), "12");
    let formula = parse_latex("\\dfrac12 \\tfrac34 \\frac56", Place::Line);
    let sizes: Vec<FracSize> =
        formula.tree.items.iter().filter_map(|node| if let Node::Frac(frac) = node { Some(frac.size) } else { None }).collect();
    assert_eq!(sizes, [FracSize::Display, FracSize::Text, FracSize::Auto]);
}

#[test]
fn small_letters_are_no_formula() {
    let spans = math_spans("^{12}", Place::Line);
    assert_eq!((texts(&spans), spans[0].shift, spans[0].math.is_none()), (vec!["12"], Shift::Up, true));
    assert!(math_spans("\\displaystyle", Place::Line).is_empty());
    assert!(math_spans("_1^2", Place::Line)[0].math.is_some());
    assert!(math_spans("^{\\frac12}", Place::Line)[0].math.is_some());
}

#[test]
fn deeper_than_anybody_writes() {
    let deep = "{".repeat(39) + "x";
    assert!(parse_latex(&deep, Place::Line).tree.items.is_empty());
    let chain = parse_latex(&("\\hat".repeat(400) + " x"), Place::Line);
    assert!(matches!(&*chain.tree.items, [Node::Lost(_)]));
}

// -- QR codes ------------------------------------------------------------------------------ //

#[test]
fn settings_of_a_code() {
    let (code, align) = read_qr_with_align(b"width = 3,5 mm\n\nhello\n\n world \nlevel = q\nALIGN = Left").expect("a code");
    assert_eq!((code.text.as_str(), code.width, code.level, align), ("hello\n\nworld", Some(3.5), Some(Level::Q), Align::Left));
    let code = read_qr(b"width = 12\nwidth = \xd9\xa3\xd9\xa3\xd0\xbc\xd0\xbc\nalign = up").expect("a code");
    assert_eq!((code.text.as_str(), code.width), ("align = up", Some(33.0)));
    let error = read_qr(&[b"level = ", &[b'x'; 100][..]].concat()).expect_err("a wrong level");
    assert_eq!(error.code(), "qr_setting");
    assert_eq!(error.to_string(), format!("QR code: unknown setting: level = {}", "x".repeat(40)));
    assert_eq!(error.values(), [("what", ErrorValue::Text(format!("level = {}", "x".repeat(40))))]);
    let error = read_qr(&[b'8'; 30_000]).expect_err("too long");
    assert_eq!((error.code(), error.to_string()), ("qr_long", "too much text for a QR code: 30000 bytes, 2953 fit".to_owned()));
    assert_eq!(read_qr(b"width = 12345").map(|code| code.width), Err(DocumentError::QrSetting { what: "width = 12345".into() }));
    let level = |spaces: usize| read_qr(format!("level{}=q\nx", " ".repeat(spaces)).as_bytes());
    assert_eq!(level(73).map(|code| code.level), Ok(Some(Level::Q)));
    assert_eq!(level(74).map(|code| code.level), Err(DocumentError::QrSetting { what: "level = ".into() }));
}

// -- writing ----------------------------------------------------------------------------------- //

#[test]
fn writing_escapes_only_what_would_be_marks() {
    let spans = [Span::new("2*3 and *a* "), Span { underline: true, ..Span::new(" b ") }, Span::new("_c")];
    assert_eq!(inline(&spans), "2\\*3 and \\*a\\*  **b** _c");
    let spans = [Span { shift: Shift::Up, ..Span::new(" {2}$ ") }, Span { wavy: true, strike: true, ..Span::new("w") }];
    assert_eq!(inline(&spans), "$^{2}$*~~w~~*");
    assert_eq!(inline(&[Span::new("costs $x$ or 5$")]), "costs \\$x\\$ or 5\\$");
}

#[test]
fn blocks_are_written_as_markdown() {
    let mut blocks = vec![
        Block { kind: Kind::Heading { level: 9 }, ..Block::paragraph("a\n b") },
        Block { kind: Kind::ListItem { level: 1, marker: String::new(), task: Some(Task::Done) }, ..Block::paragraph("c") },
        Block { kind: Kind::Code, ..Block::paragraph("x") },
        Block { kind: Kind::Code, ..Block::paragraph("y") },
        Block::paragraph("1. not a list"),
        Block::paragraph("# not a heading"),
        Block { align: Align::Right, ..Block::paragraph("r") },
        Block { kind: Kind::Picture(Figure::LostEquation), ..Block::paragraph("lost") },
        Block { kind: Kind::Quote { level: 0 }, ..Block::paragraph("q") },
    ];
    let formula = parse_latex("x^2", Place::Display);
    blocks.push(Block {
        kind: Kind::Paragraph { indent: false, scale: 1.255 },
        ..Block::new(Kind::Blank, vec![Span { math: Some(formula), ..Span::default() }])
    });
    let picture =
        Picture { name: "p.png".into(), width: Some(12.5), options: vec![("mode".into(), "waves".into())], ..Picture::default() };
    blocks.push(Block { kind: Kind::Picture(Figure::Picture(picture)), align: Align::Left, ..Block::paragraph("[cap]") });
    let fenced = Picture { name: "code.qr".into(), data: b"```\n~~~".to_vec(), ..Picture::default() };
    blocks.push(Block::new(Kind::Picture(Figure::Picture(fenced)), Vec::new()));
    let want = "###### a b\n\n   - [x] c\n\n```\nx\ny\n```\n\n1\\. not a list\n\n\\# not a heading\n\n-> r ->\n\n> q\n\n$$x^2$${size=125}\n\n\
                ![cap](p.png){width=12.5 mode=waves align=left}\n\n```````````qr\n```\n~~~\n```````````\n";
    assert_eq!(to_markdown(&blocks), want);
}
