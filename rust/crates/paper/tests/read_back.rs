//! The files read again with pdfium and with the program's own reader of drawings.
//!
//! pdfium has to be found (`VECSCRIBE_PDFIUM`); without it nothing is compared.

use vecscribe_drawings::{DrawingOptions, draw_drawing};
use vecscribe_fonts::{FontLibrary, TECHNICAL_FONT};
use vecscribe_geometry::{Point, Stroke, distance};
use vecscribe_paper::{How, INK, Ink, Ruling, Sheet, pdf};
use vecscribe_pdfium::{Pdfium, SEGMENT_LINETO, SEGMENT_MOVETO, pdfium};

/// Mm in a point of PDF.
const MM: f64 = 25.4 / 72.0;
/// How far a point read back may be from the one written, mm.
const NEAR: f64 = 0.02;

/// Waves from edge to edge, as uneven as letters, and dots.
fn writing() -> Vec<Stroke> {
    let wave = |row: u32| {
        let y = 12.0 + 7.3 * f64::from(row);
        (0..400)
            .map(move |i| f64::from(i) * 0.4)
            .map(|x| Point::new(2.0 + x, y + 3.0 * (x * 0.9).sin() * (x * 0.17).cos()))
            .collect()
    };
    let dots = (0..20).map(|i| vec![Point::new(7.7 * f64::from(i) + 3.21, 199.87)]);
    (0..24).map(wave).chain(dots).collect()
}

/// The library, or none and a word about it.
fn library() -> Option<std::sync::MutexGuard<'static, Pdfium>> {
    pdfium().map_err(|e| eprintln!("not compared: {e}")).ok()
}

fn assert_same(got: &[Stroke], want: &[Stroke]) {
    assert_eq!(got.len(), want.len());
    for (n, (got, want)) in got.iter().zip(want).enumerate() {
        let dot = if let [only] = want[..] { Some(vec![only, only]) } else { None };
        let want = dot.as_ref().unwrap_or(want);
        assert_eq!(got.len(), want.len(), "stroke {n}");
        let far = got.iter().zip(want).map(|(&p, &q)| distance(p, q)).fold(0.0, f64::max);
        assert!(far < NEAR, "stroke {n} is {far} mm away");
    }
}

#[test]
fn the_strokes_are_read_back_where_they_were_written() {
    let Some(pdfium) = library() else { return };
    let (blue, red) = (writing(), vec![vec![Point::new(0.0, 0.0), Point::new(148.0, 210.0)]]);
    let first = Sheet {
        width: 165.0,
        height: 205.0,
        ink: vec![Ink { strokes: &blue, colour: None }],
        ruling: Some(Ruling::Squares { cell: 5.0, x: 0.0, y: 0.0 }),
        margin: None,
    };
    let second = Sheet {
        width: 148.0,
        height: 210.0,
        ink: vec![Ink { strokes: &blue, colour: None }, Ink { strokes: &red, colour: Some([200, 30, 31]) }],
        ruling: None,
        margin: None,
    };
    let sheets = [first, second];
    let file = pdf(&sheets, &How { title: "Туда и обратно", pen: 0.5 });
    let document = pdfium.open(&file).expect("a PDF");
    assert_eq!(document.len(), 2);
    for (n, (sheet, printed)) in sheets.iter().zip([34 + 42, 0]).enumerate() {
        let page = document.page(n).expect("a page");
        let size = [page.width(), page.height()].map(|v| f64::from(v) * MM);
        assert!((size[0] - sheet.width).abs() < 0.002 && (size[1] - sheet.height).abs() < 0.002, "{size:?}");
        let objects = page.objects();
        let (lines, ink) = objects.split_at(printed);
        assert!(lines.iter().all(|line| line.stroke_color()[..3] == [0xcf, 0xe0, 0xee]));
        let mut ink = ink.iter();
        for pen in &sheet.ink {
            let colour = pen.colour.unwrap_or(INK).map(u32::from);
            let read = ink.by_ref().take(pen.strokes.len()).map(|object| {
                assert_eq!((object.draw_mode(), &object.stroke_color()[..3]), ((0, true), &colour[..]));
                assert!((f64::from(object.stroke_width()) * MM - 0.5).abs() < 0.002);
                let segments = object.segments();
                assert_eq!(segments[0].kind, SEGMENT_MOVETO);
                assert!(segments[1..].iter().all(|s| s.kind == SEGMENT_LINETO));
                let place = |x: f32, y: f32| Point::new(f64::from(x) * MM, sheet.height - f64::from(y) * MM);
                segments.iter().map(|s| place(s.x, s.y)).collect()
            });
            assert_same(&read.collect::<Vec<Stroke>>(), pen.strokes);
        }
        assert_eq!(ink.count(), 0);
    }
}

#[test]
fn the_program_opens_its_own_file_as_a_drawing() {
    if library().is_none() {
        return;
    }
    let strokes = writing();
    let ink = vec![Ink { strokes: &strokes, colour: None }];
    let sheet = Sheet { width: 165.0, height: 205.0, ink, ruling: None, margin: None };
    let file = pdf(&[sheet], &How::default());
    let fonts = FontLibrary::new(std::env::temp_dir().join("vecscribe-paper-test-fonts"));
    let fonts = fonts.chain(Some(TECHNICAL_FONT)).expect("the font");
    let options = DrawingOptions { scale: 1.0, thick: false, ..DrawingOptions::default() };
    let drawn = draw_drawing(&file, "sheet.pdf", &options, fonts, (165.0, 205.0), 1).expect("a drawing");
    // a drawing begins at its own corner
    let all = || strokes.iter().flatten();
    let (x, y) = all().fold((f64::MAX, f64::MAX), |(x, y), p| (x.min(p.x), y.min(p.y)));
    let want: Vec<Stroke> = strokes.iter().map(|s| s.iter().map(|p| Point::new(p.x - x, p.y - y)).collect()).collect();
    assert_same(&drawn.strokes, &want);
}

#[test]
fn a_page_shows_its_lines_and_its_dots() {
    let Some(pdfium) = library() else { return };
    let strokes = vec![vec![Point::new(20.0, 30.0), Point::new(60.0, 30.0)], vec![Point::new(82.5, 82.5)]];
    let sheet = Sheet {
        width: 100.0,
        height: 120.0,
        ink: vec![Ink { strokes: &strokes, colour: None }],
        ruling: Some(Ruling::Squares { cell: 5.0, x: 0.0, y: 0.0 }),
        margin: None,
    };
    let file = pdf(&[sheet], &How::default());
    let document = pdfium.open(&file).expect("a PDF");
    // ten pixels in a millimetre
    let picture = document.page(0).and_then(|page| page.render_grey(10.0 * MM)).expect("a picture");
    let grey = |x: f64, y: f64| picture.pixels[(y * 10.0) as usize * picture.width + (x * 10.0) as usize];
    assert!(grey(40.0, 30.0) < 80, "on the line");
    assert!(grey(82.5, 82.5) < 80, "on the dot");
    assert_eq!(grey(82.5, 81.5), 255, "beside it");
    assert!((180..250).contains(&grey(45.0, 82.5)), "a printed line");
}
