//! Sheets as a PDF file: every stroke of the pen is a line of its true size, to be printed or sent to somebody.
//!
//! The file holds no fonts and no pictures, and does not tell who made it or when: the same sheets give the same bytes.

use std::iter::successors;

use vecscribe_geometry::{Point, Stroke, in_parallel};

/// The dark blue the window draws ink with: red, green, blue.
pub const INK: [u8; 3] = [0x1b, 0x2f, 0x86];
/// The printed lines of the paper, as in the window.
const GRID: [u8; 3] = [0xcf, 0xe0, 0xee];
/// The line of the margin, as light as the others.
const MARGIN: [u8; 3] = [0xf3, 0xbc, 0xb8];
/// How wide the printed lines are, mm.
const PRINTED: f64 = 0.15;
/// Hundredths of a point in a millimetre. All places are whole hundredths, 0.0035 mm: finer than any printer.
const UNITS: f64 = 7200.0 / 25.4;
/// Programs that read PDF may refuse numbers beyond this many points.
const FARTHEST: f64 = 32_767.0;

/// The strokes of one pen.
#[derive(Debug, Clone, Copy)]
pub struct Ink<'a> {
    /// In mm from the top left corner of the sheet; a stroke of one point is a dot.
    pub strokes: &'a [Stroke],
    /// Red, green, blue; none: [`INK`].
    pub colour: Option<[u8; 3]>,
}

/// The lines printed on the paper, all over the sheet, in mm.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ruling {
    /// Squares.
    Squares {
        /// The side of a square.
        cell: f64,
        /// Where one of the upright lines is, from the left edge.
        x: f64,
        /// Where one of the level lines is, from the top edge.
        y: f64,
    },
    /// Level lines only.
    Lines {
        /// The distance of the lines.
        step: f64,
        /// Where one of them is, from the top edge.
        y: f64,
    },
}

/// A sheet, which becomes a page of the same size.
#[derive(Debug, Clone)]
pub struct Sheet<'a> {
    /// Its width, mm.
    pub width: f64,
    /// Its height, mm.
    pub height: f64,
    /// What is written on it; later ink is drawn over earlier ink.
    pub ink: Vec<Ink<'a>>,
    /// The printed lines; none: blank paper, or paper that has its lines already.
    pub ruling: Option<Ruling>,
    /// Where the red line of the margin is, mm from the left edge.
    pub margin: Option<f64>,
}

/// What is the same for all the sheets of a file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct How<'a> {
    /// What the file is called in the programs that show it, in any script; empty: nothing.
    pub title: &'a str,
    /// How wide the pen writes, mm.
    pub pen: f64,
}

impl Default for How<'_> {
    fn default() -> Self {
        Self { title: "", pen: 0.4 }
    }
}

/// A PDF file with a page for every sheet. Without a sheet it has no page, and most programs do not open it.
#[must_use]
pub fn pdf(sheets: &[Sheet<'_>], how: &How<'_>) -> Vec<u8> {
    let pages = in_parallel(sheets.len(), |i| miniz_oxide::deflate::compress_to_vec_zlib(&drawn(&sheets[i], how.pen), 6));
    let mut file = File::new();
    // the first three objects have fixed numbers, then every sheet has two: the page and what is drawn on it
    let page = |i: usize| 4 + 2 * i;
    file.object(b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..sheets.len()).map(|i| format!("{} 0 R", page(i))).collect();
    file.object(format!("<< /Type /Pages /Count {} /Kids [{}] >>", sheets.len(), kids.join(" ")).as_bytes());
    let title = if how.title.is_empty() { String::new() } else { format!("/Title {} ", text(how.title)) };
    file.object(format!("<< {title}/Producer (VecScribe) >>").as_bytes());
    for (i, (sheet, lines)) in sheets.iter().zip(pages).enumerate() {
        let mut size = Vec::new();
        number(&mut size, units(sheet.width));
        size.push(b' ');
        number(&mut size, units(sheet.height));
        let size = String::from_utf8_lossy(&size);
        file.object(
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {size}] /Resources << >> /Contents {} 0 R >>", page(i) + 1)
                .as_bytes(),
        );
        let mut stream = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", lines.len()).into_bytes();
        stream.extend_from_slice(&lines);
        stream.extend_from_slice(b"\nendstream");
        file.object(&stream);
    }
    file.finished()
}

/// The objects of a file one after another.
struct File {
    bytes: Vec<u8>,
    /// Where each object begins.
    starts: Vec<usize>,
}

impl File {
    fn new() -> Self {
        // the bytes above 127 tell programs that move files that this is not a text
        Self { bytes: b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec(), starts: Vec::new() }
    }

    /// The next object; they are numbered from 1.
    fn object(&mut self, body: &[u8]) {
        self.starts.push(self.bytes.len());
        self.bytes.extend_from_slice(format!("{} 0 obj\n", self.starts.len()).as_bytes());
        self.bytes.extend_from_slice(body);
        self.bytes.extend_from_slice(b"\nendobj\n");
    }

    /// With the table of the objects at the end. Each of its lines is 20 bytes long, as readers count on.
    fn finished(mut self) -> Vec<u8> {
        let table = self.bytes.len();
        let size = self.starts.len() + 1;
        let mut end = format!("xref\n0 {size}\n0000000000 65535 f \n");
        for start in &self.starts {
            end.push_str(&format!("{start:010} 00000 n \n"));
        }
        end.push_str(&format!("trailer\n<< /Size {size} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{table}\n%%EOF\n"));
        self.bytes.extend_from_slice(end.as_bytes());
        self.bytes
    }
}

/// A text for people, in any script: UTF-16 with its mark, as hexadecimal digits.
fn text(words: &str) -> String {
    let digits: String = words.encode_utf16().map(|unit| format!("{unit:04X}")).collect();
    format!("<FEFF{digits}>")
}

/// Millimetres in hundredths of a point.
fn units(mm: f64) -> i32 {
    (mm * UNITS).round().clamp(-FARTHEST * 100.0, FARTHEST * 100.0) as i32
}

/// Hundredths as a number, without noughts at its end. A sheet may have 200 000 of them, and `format!` is slow.
fn number(out: &mut Vec<u8>, hundredths: i32) {
    if hundredths < 0 {
        out.push(b'-');
    }
    let v = hundredths.unsigned_abs();
    let whole = v / 100;
    let mut digits = [0; 10];
    let mut from = digits.len();
    let mut rest = whole;
    loop {
        from -= 1;
        digits[from] = b'0' + (rest % 10) as u8;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    out.extend_from_slice(&digits[from..]);
    let (tenths, last) = ((v / 10 % 10) as u8, (v % 10) as u8);
    if tenths > 0 || last > 0 {
        out.extend_from_slice(&[b'.', b'0' + tenths]);
    }
    if last > 0 {
        out.push(b'0' + last);
    }
}

/// What a page tells to draw: the paper's lines, then the ink over them.
fn drawn(sheet: &Sheet<'_>, pen: f64) -> Vec<u8> {
    let mut page = Page { out: Vec::new(), height: units(sheet.height) };
    let (w, h) = (sheet.width, sheet.height);
    let level = |y: f64| [Point::new(0.0, y), Point::new(w, y)];
    let upright = |x: f64| [Point::new(x, 0.0), Point::new(x, h)];
    if let Some(ruling) = sheet.ruling {
        page.pencil(GRID, PRINTED);
        let (columns, (y, step)) = match ruling {
            Ruling::Squares { cell, x, y } => (Some((x, cell)), (y, cell)),
            Ruling::Lines { step, y } => (None, (y, step)),
        };
        if let Some((x, step)) = columns {
            every(step, x, w).for_each(|x| page.line(&upright(x)));
        }
        every(step, y, h).for_each(|y| page.line(&level(y)));
    }
    if let Some(x) = sheet.margin {
        page.pencil(MARGIN, 2.0 * PRINTED);
        page.line(&upright(x));
    }
    page.out.extend_from_slice(b"1 J 1 j\n"); // round ends and corners
    for ink in &sheet.ink {
        page.pencil(ink.colour.unwrap_or(INK), pen);
        ink.strokes.iter().for_each(|stroke| page.line(stroke));
    }
    page.out
}

/// The places of printed lines from one edge of the sheet to the other, one of them at `at`; none if they would touch.
fn every(step: f64, at: f64, to: f64) -> impl Iterator<Item = f64> {
    let first = (step > PRINTED).then(|| at.rem_euclid(step));
    successors(first, move |v| Some(v + step)).take_while(move |v| *v <= to)
}

/// What is drawn on a page, whose zero is the lower left corner.
struct Page {
    out: Vec<u8>,
    height: i32,
}

impl Page {
    /// The colour and the width, in mm, of the lines that follow.
    fn pencil(&mut self, colour: [u8; 3], width: f64) {
        let [r, g, b] = colour.map(|c| f64::from(c) / 255.0);
        self.out.extend_from_slice(format!("{r:.3} {g:.3} {b:.3} RG\n").as_bytes());
        number(&mut self.out, units(width));
        self.out.extend_from_slice(b" w\n");
    }

    /// Each stroke is drawn by itself: some programs give up on a path of very many points.
    fn line(&mut self, points: &[Point]) {
        let mut last = None;
        let mut long = false;
        for p in points {
            let at = (units(p.x), self.height - units(p.y));
            if last != Some(at) {
                long = last.is_some();
                self.place(at, if long { b" l\n" } else { b" m\n" });
                last = Some(at);
            }
        }
        let Some((x, y)) = last else { return };
        if !long {
            self.place((x + 1, y), b" l\n"); // a dot: not every program draws a line that has no length
        }
        self.out.extend_from_slice(b"S\n");
    }

    fn place(&mut self, (x, y): (i32, i32), then: &[u8]) {
        number(&mut self.out, x);
        self.out.push(b' ');
        number(&mut self.out, y);
        self.out.extend_from_slice(then);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note<'a>(strokes: &'a [Stroke]) -> Sheet<'a> {
        let ink = vec![Ink { strokes, colour: None }];
        Sheet { width: 165.0, height: 205.0, ink, ruling: Some(Ruling::Squares { cell: 5.0, x: 0.0, y: 0.0 }), margin: None }
    }

    /// The place of `what` in a file, from `from`.
    fn find(file: &[u8], what: &[u8], from: usize) -> Option<usize> {
        file[from..].windows(what.len()).position(|w| w == what).map(|i| i + from)
    }

    /// What the page of a sheet tells to draw, as text.
    fn lines(sheet: &Sheet<'_>) -> String {
        String::from_utf8(drawn(sheet, 0.4)).expect("a text")
    }

    #[test]
    fn numbers_have_at_most_two_decimals_and_no_noughts_at_the_end() {
        let written = [0, 1, 10, 100, 101, 110, 12_345, 84_189, -5, -1_230, i32::MAX].map(|v| {
            let mut out = Vec::new();
            number(&mut out, v);
            String::from_utf8(out).expect("a number")
        });
        assert_eq!(written, ["0", "0.01", "0.1", "1", "1.01", "1.1", "123.45", "841.89", "-0.05", "-12.3", "21474836.47"]);
        assert_eq!([units(25.4), units(f64::NAN), units(f64::INFINITY)], [7200, 0, 3_276_700]);
    }

    #[test]
    fn the_table_points_at_every_object_and_every_stream_is_as_long_as_it_says() {
        let strokes = vec![vec![Point::new(20.0, 20.0), Point::new(60.0, 25.0)], vec![Point::new(80.0, 80.0)]];
        let file = pdf(&[note(&strokes), note(&[]), note(&strokes)], &How { title: "Три листа", ..How::default() });
        assert!(file.starts_with(b"%PDF-1.4\n") && file.ends_with(b"\n%%EOF\n"));
        let end = file.windows(10).rposition(|w| w == b"startxref\n").expect("the end") + 10;
        let table: usize = std::str::from_utf8(&file[end..file.len() - 7]).unwrap().parse().expect("where the table is");
        let table = std::str::from_utf8(&file[table..end]).expect("a text");
        let rest = table.strip_prefix("xref\n0 10\n0000000000 65535 f \n").expect("nine objects and the free one");
        for (n, entry) in rest.as_bytes().chunks(20).take(9).enumerate() {
            let entry = std::str::from_utf8(entry).expect("a text");
            let start: usize = entry.strip_suffix(" 00000 n \n").expect("an object").parse().expect("its place");
            assert!(file[start..].starts_with(format!("{} 0 obj\n", n + 1).as_bytes()), "object {}", n + 1);
        }
        assert!(rest[9 * 20..].starts_with("trailer\n<< /Size 10 /Root 1 0 R /Info 3 0 R >>\n"));
        let mut at = 0;
        let mut streams = 0;
        while let Some(found) = find(&file, b"/Length ", at) {
            let digits = file[found + 8..].iter().take_while(|b| b.is_ascii_digit()).count();
            let length: usize = std::str::from_utf8(&file[found + 8..found + 8 + digits]).unwrap().parse().unwrap();
            let start = find(&file, b"stream\n", found).expect("a stream") + 7;
            assert!(file[start + length..].starts_with(b"\nendstream\nendobj\n"));
            assert!(miniz_oxide::inflate::decompress_to_vec_zlib(&file[start..start + length]).is_ok());
            (at, streams) = (start + length, streams + 1);
        }
        assert_eq!(streams, 3);
    }

    #[test]
    fn the_same_sheets_give_the_same_file_which_tells_nothing_else() {
        let strokes: Vec<Stroke> = (0..500)
            .map(|i| (0..9).map(|k| Point::new(f64::from(i % 150) + 0.1 * f64::from(k), f64::from(i) / 3.0)).collect())
            .collect();
        let sheets = vec![note(&strokes); 12];
        let how = How { title: "Лекция (1)", ..How::default() };
        let file = pdf(&sheets, &how);
        assert_eq!(file, pdf(&sheets, &how));
        assert!(find(&file, b"/Title <FEFF041B0435043A04460438044F0020002800310029> /Producer (VecScribe) >>", 0).is_some());
        assert!(find(&file, b"Date", 0).is_none() && find(&file, b"/Author", 0).is_none());
        assert!(find(&pdf(&sheets, &How::default()), b"/Title", 0).is_none(), "a file without a title");
    }

    #[test]
    fn a_dot_is_a_line_that_can_be_seen_and_places_that_are_the_same_are_written_once() {
        let dot = Point::new(25.4, 25.4);
        let near = Point::new(25.4005, 25.4);
        let strokes = vec![vec![dot], vec![dot, near], vec![], vec![dot, near, Point::new(50.8, 25.4)]];
        let sheet = Sheet { width: 101.6, height: 101.6, ruling: None, ..note(&strokes) };
        let want = "1 J 1 j\n0.106 0.184 0.525 RG\n1.13 w\n\
                    72 216 m\n72.01 216 l\nS\n72 216 m\n72.01 216 l\nS\n72 216 m\n144 216 l\nS\n";
        assert_eq!(lines(&sheet), want);
    }

    #[test]
    fn every_pen_has_its_colour_and_the_paper_lies_under_them() {
        let strokes = vec![vec![Point::new(10.0, 10.0), Point::new(20.0, 10.0)]];
        let red = Ink { strokes: &strokes, colour: Some([255, 0, 0]) };
        let mut sheet = note(&strokes);
        sheet.ink.push(red);
        sheet.margin = Some(20.0);
        let page = lines(&sheet);
        let colours: Vec<&str> = page.lines().filter_map(|line| line.strip_suffix(" RG")).collect();
        assert_eq!(colours, ["0.812 0.878 0.933", "0.953 0.737 0.722", "0.106 0.184 0.525", "1.000 0.000 0.000"]);
        // 165 mm has 34 upright lines, 205 mm has 42 level ones; then the margin and a stroke of either pen
        assert_eq!(page.lines().filter(|&line| line == "S").count(), 34 + 42 + 1 + 2);
    }

    #[test]
    fn a_ruled_sheet_has_level_lines_only_and_lines_that_would_touch_are_left_out() {
        let ruled = |ruling| lines(&Sheet { ruling: Some(ruling), ..note(&[]) }).lines().filter(|&line| line == "S").count();
        assert_eq!(ruled(Ruling::Lines { step: 8.0, y: 10.0 }), 26, "from 2 mm to 202 mm");
        assert_eq!(ruled(Ruling::Lines { step: 0.0, y: 0.0 }), 0);
        assert_eq!(ruled(Ruling::Squares { cell: 1e-9, x: 0.0, y: 0.0 }), 0);
    }
}
