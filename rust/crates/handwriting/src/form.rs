//! The form as lines and filled rectangles, for a printer or for the plotter's own pen.

use std::sync::Arc;

use vecscribe_fonts::{FontLibrary, GlyphShape, Typeface, kern};
use vecscribe_geometry::{Point, Stroke};

use crate::sheet::{Cell, GUIDES, LINE, MARK, MARKS, MODULE, PAGE, STRIP, X_HEIGHT, corner};
use crate::{Characters, Lang, Sheet, code};

/// How the form gets onto paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Way {
    /// By a printer: thin light lines that vanish next to the ink.
    #[default]
    Printed,
    /// By the plotter: its lines are as dark and wide as the letters, so within the cells only ticks at the sides show
    /// how high to write.
    Drawn,
}

/// How dark something of the form is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The corner marks and the title.
    Black,
    /// The letters that show what goes where, and the advice.
    Grey,
    /// The sides of the cells.
    Frame,
    /// The lines that show how high to write.
    Guide,
}

impl Tone {
    /// Red, green and blue.
    #[must_use]
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Self::Black => [0, 0, 0],
            Self::Grey => [130, 130, 130],
            Self::Frame => [150, 180, 215],
            Self::Guide => [180, 205, 230],
        }
    }
}

/// A line of the form.
#[derive(Debug, Clone, PartialEq)]
pub struct FormLine {
    /// Its points, millimetres from the top left corner of the sheet.
    pub stroke: Stroke,
    /// Millimetres.
    pub width: f64,
    /// How dark it is.
    pub tone: Tone,
}

/// A black rectangle, millimetres from the top left corner of the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FormFill {
    /// Its left side.
    pub x: f64,
    /// Its top.
    pub y: f64,
    /// From left to right.
    pub width: f64,
    /// From top to bottom.
    pub height: f64,
}

/// One sheet of the form, A4 upright.
#[derive(Debug, Clone, PartialEq)]
pub struct FormPage {
    /// Which one it is.
    pub sheet: Sheet,
    /// Millimetres across.
    pub width: f64,
    /// Millimetres down.
    pub height: f64,
    /// The lines and all letters.
    pub lines: Vec<FormLine>,
    /// The corner marks and the row of squares.
    pub fills: Vec<FormFill>,
}

impl FormPage {
    /// The whole sheet as strokes of a pen `pen` millimetres wide, the rectangles filled to and fro.
    #[must_use]
    pub fn pen_strokes(&self, pen: f64) -> Vec<Stroke> {
        let filled = self.fills.iter().map(|f| f.hatched(pen));
        filled.chain(self.lines.iter().map(|l| l.stroke.clone())).collect()
    }
}

impl FormFill {
    /// One stroke to and fro that leaves no paper between its rows.
    fn hatched(&self, pen: f64) -> Stroke {
        let (left, right) = (self.x + pen / 2.0, self.x + self.width - pen / 2.0);
        let (top, down) = (self.y + pen / 2.0, self.height - pen);
        let rows = (down / (0.8 * pen)).ceil().max(1.0);
        (0..=rows as usize)
            .flat_map(|i| {
                let y = top + down * i as f64 / rows;
                let (from, to) = if i % 2 == 0 { (left, right) } else { (right, left) };
                [Point::new(from, y), Point::new(to, y)]
            })
            .collect()
    }
}

/// The sheets of the form that have these letters.
#[must_use]
pub fn form(characters: Characters, way: Way, lang: Lang) -> Vec<FormPage> {
    characters.sheets().iter().map(|&sheet| form_page(sheet, way, lang)).collect()
}

/// One sheet of the form.
#[must_use]
pub fn form_page(sheet: Sheet, way: Way, lang: Lang) -> FormPage {
    let mut page = Drawing { lines: Vec::new(), letters: Letters::new() };
    page.grid(&sheet.rows(), way);
    for cell in sheet.cells() {
        page.sample(&cell, lang);
    }
    page.words(lang.of("VecScribe — мой почерк", "VecScribe — my handwriting"), (21.0, 13.2), 2.0, Tone::Black);
    page.words(sheet.title(lang), (21.0, 17.6), 1.5, Tone::Black);
    let advice = match lang {
        Lang::Ru => [
            "Пишите чёрной или тёмно-синей ручкой, один знак в клетке: буквы стоят на нижней линии,",
            "маленькие достают до средней, большие до верхней. Лишние клетки оставьте пустыми.",
            "Снимайте сверху при ровном свете, чтобы были видны все четыре квадрата по углам.",
        ],
        Lang::En => [
            "Write with a black or dark blue pen, one character in a cell: letters stand on the lower line,",
            "small ones reach the middle line, capitals the upper one. Leave cells you do not need empty.",
            "Take the photo from above in even light, with all four corner squares in the picture.",
        ],
    };
    for (i, line) in advice.into_iter().enumerate() {
        page.words(line, (24.0, 276.0 + 5.0 * i as f64), 1.45, Tone::Grey);
    }
    FormPage { sheet, width: PAGE.0, height: PAGE.1, lines: page.lines, fills: fills(sheet) }
}

/// The corner marks and the row of squares.
fn fills(sheet: Sheet) -> Vec<FormFill> {
    let mut out = Vec::new();
    for (x, y) in MARKS {
        let (left, top) = (x - MARK / 2.0, y - MARK / 2.0);
        let mut add = |x: f64, y: f64, width: f64, height: f64| {
            let k = MODULE;
            out.push(FormFill { x: left + x * k, y: top + y * k, width: width * k, height: height * k });
        };
        add(0.0, 0.0, 7.0, 1.0);
        add(0.0, 6.0, 7.0, 1.0);
        add(0.0, 1.0, 1.0, 5.0);
        add(6.0, 1.0, 1.0, 5.0);
        add(2.0, 2.0, 3.0, 3.0);
    }
    for (i, _) in code::squares(sheet).into_iter().enumerate().filter(|&(_, filled)| filled) {
        let (x, y) = code::place(i);
        out.push(FormFill { x, y, width: crate::sheet::CODE_SQUARE, height: crate::sheet::CODE_SQUARE });
    }
    out
}

struct Drawing {
    lines: Vec<FormLine>,
    letters: Letters,
}

impl Drawing {
    fn line(&mut self, from: (f64, f64), to: (f64, f64), width: f64, tone: Tone) {
        self.lines.push(FormLine { stroke: vec![from.into(), to.into()], width, tone });
    }

    /// The sides of the cells, each drawn once, and the lines that show how high to write.
    fn grid(&mut self, rows: &[usize], way: Way) {
        let left = corner(0, 0).0;
        let last = |row: usize| rows.get(row).copied().unwrap_or(0);
        for (row, &n) in rows.iter().enumerate() {
            let (_, y) = corner(0, row);
            let right = corner(n, 0).0;
            let above = if row == 0 { 0 } else { last(row - 1) };
            self.line((left, y), (corner(n.max(above), 0).0, y), 0.25, Tone::Frame);
            self.line((left, y + STRIP), (right, y + STRIP), 0.2, Tone::Frame);
            for guide in GUIDES {
                let y = y + STRIP + guide;
                match way {
                    Way::Printed => self.line((left, y), (right, y), if guide == LINE { 0.25 } else { 0.18 }, Tone::Guide),
                    Way::Drawn => {
                        let long = if guide == LINE || guide == LINE - X_HEIGHT { 1.3 } else { 0.8 };
                        for column in 0..=n {
                            let x = corner(column, 0).0;
                            let (from, to) = (if column == 0 { x } else { x - long }, if column == n { x } else { x + long });
                            self.line((from, y), (to, y), 0.2, Tone::Guide);
                        }
                    }
                }
            }
        }
        let bottom = corner(0, rows.len()).1;
        self.line((left, bottom), (corner(last(rows.len() - 1), 0).0, bottom), 0.25, Tone::Frame);
        for column in 0..=rows.iter().copied().max().unwrap_or(0) {
            let x = corner(column, 0).0;
            let mut row = 0;
            while row < rows.len() {
                let end = (row..rows.len()).find(|&r| rows[r] < column).unwrap_or(rows.len());
                if end > row {
                    self.line((x, corner(0, row).1), (x, corner(0, end).1), 0.25, Tone::Frame);
                }
                row = end + 1;
            }
        }
    }

    /// The letter of a cell, small at the top; signs that look like others have their name beside them.
    fn sample(&mut self, cell: &Cell, lang: Lang) {
        let line = cell.y + STRIP - 1.15;
        let end = self.words(cell.ch.encode_utf8(&mut [0; 4]), (cell.x + 1.3, line), 1.9, Tone::Grey);
        if let Some(name) = name(cell.ch, lang) {
            self.words(name, (end + 1.6, line), 1.05, Tone::Grey);
        }
    }

    /// A line of text with small letters `size` high; where it ends.
    fn words(&mut self, text: &str, at: (f64, f64), size: f64, tone: Tone) -> f64 {
        let (strokes, end) = self.letters.line(text, at, size);
        let width = if size < 1.2 { 0.16 } else { 0.22 };
        self.lines.extend(strokes.into_iter().map(|stroke| FormLine { stroke, width, tone }));
        end
    }
}

/// What a sign is called that could be taken for another one.
fn name(ch: char, lang: Lang) -> Option<&'static str> {
    Some(match ch {
        '0' => lang.of("ноль", "zero"),
        '.' => lang.of("точка", "full stop"),
        ',' => lang.of("запятая", "comma"),
        '-' => lang.of("дефис", "hyphen"),
        '–' => lang.of("тире", "dash"),
        '—' => lang.of("длинное", "long dash"),
        '"' => lang.of("кавычки", "quotes"),
        '\'' => lang.of("апостроф", "apostrophe"),
        '×' => lang.of("умножить", "times"),
        '*' => lang.of("звёздочка", "asterisk"),
        '|' => lang.of("черта", "bar"),
        '°' => lang.of("градус", "degree"),
        '~' => lang.of("волна", "tilde"),
        '_' => lang.of("внизу", "low line"),
        'l' => lang.of("эль", "small L"),
        'I' => lang.of("большая i", "capital i"),
        _ => return None,
    })
}

/// Plain letters for the texts of the form.
struct Letters(Typeface);

impl Letters {
    fn new() -> Self {
        let font = |id| -> Arc<_> { FontLibrary::bundled(id).expect("the fonts of the program are whole") };
        Self(Typeface::new(["technical", "pangolin"].map(font)).expect("the fonts of the program can be measured"))
    }

    /// The strokes of a line of text that begins at `at`, and where it ends.
    fn line(&mut self, text: &str, at: (f64, f64), size: f64) -> (Vec<Stroke>, f64) {
        let (mut strokes, mut x) = (Vec::new(), at.0);
        let mut before: Option<Arc<GlyphShape>> = None;
        for ch in text.chars() {
            let Some(shape) = self.0.glyph(ch) else {
                x += 1.1 * size;
                before = None;
                continue;
            };
            if let Some(before) = &before {
                x += (0.38 - 0.5 * kern(before, &shape)) * size;
            }
            let place = |p: &Point| Point::new(x + p.x * size, at.1 + p.y * size);
            strokes.extend(shape.strokes.iter().map(|s| s.iter().map(place).collect::<Stroke>()));
            x += shape.width * size;
            before = Some(shape);
        }
        (strokes, x)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::CELL;

    #[test]
    fn nothing_of_the_form_leaves_the_sheet_or_covers_the_marks() {
        for sheet in Sheet::ALL {
            for (way, lang) in [(Way::Printed, Lang::Ru), (Way::Drawn, Lang::En)] {
                let page = form_page(sheet, way, lang);
                assert_eq!(page.fills.len(), 20 + code::squares(sheet).into_iter().filter(|&s| s).count());
                for p in page.pen_strokes(0.5).iter().flatten() {
                    assert!((5.0..=205.0).contains(&p.x) && (5.0..=292.0).contains(&p.y), "{sheet:?} {p:?}");
                }
                for p in page.lines.iter().flat_map(|l| &l.stroke) {
                    for (x, y) in MARKS {
                        let far = (p.x - x).abs().max((p.y - y).abs());
                        assert!(far > MARK / 2.0 + MODULE, "{sheet:?} {lang:?}: {p:?} is in the way of a corner mark");
                    }
                }
            }
        }
    }

    #[test]
    fn a_sample_stays_in_the_strip_of_its_cell() {
        for lang in [Lang::Ru, Lang::En] {
            for sheet in Sheet::ALL {
                for cell in sheet.cells() {
                    let mut page = Drawing { lines: Vec::new(), letters: Letters::new() };
                    page.sample(&cell, lang);
                    assert!(!page.lines.is_empty(), "{:?} is not shown", cell.ch);
                    for p in page.lines.iter().flat_map(|l| &l.stroke) {
                        let within =
                            (cell.x + 0.5..cell.x + CELL.0 - 0.5).contains(&p.x) && (cell.y + 0.2..cell.top()).contains(&p.y);
                        assert!(within, "{lang:?} {:?}: {p:?} in {cell:?}", cell.ch);
                    }
                }
            }
        }
    }

    #[test]
    fn a_pen_fills_a_square_without_gaps() {
        let fill = FormFill { x: 1.0, y: 2.0, width: 3.0, height: 4.0 };
        let stroke = fill.hatched(0.5);
        let rows: Vec<f64> = stroke.iter().step_by(2).map(|p| p.y).collect();
        assert_eq!((rows[0], rows[rows.len() - 1]), (2.25, 5.75));
        assert!(rows.windows(2).all(|w| w[1] - w[0] <= 0.5), "{rows:?}");
        assert!(stroke.iter().all(|p| (1.25..=3.75).contains(&p.x)));
    }
}
