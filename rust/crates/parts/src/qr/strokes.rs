//! The lines that blacken the modules.

use std::cmp::Ordering;

use super::code::{Code, Level, LevelChoice, encode};
use super::error::QrError;

/// A line drawn without lifting the pen, in mm.
pub type Stroke = Vec<(f64, f64)>;

/// The width of a code nobody gave one, in mm, with the quiet zone.
pub const WIDTH: f64 = 30.0;
/// Modules that stay free on every side.
pub const QUIET: usize = 4;
/// The line of a pen in mm: the rows that blacken a module are no further apart.
pub const PEN: f64 = 0.45;
/// The least module in mm; smaller ones run into each other.
pub const LEAST_MODULE: f64 = 0.7;
/// What is drawn a second time, in mm, rather than lifting the pen.
pub const RETRACE: f64 = 6.0;
/// The largest side in mm, ten metres: far more than any sheet, and few enough strokes to be kept.
pub const MAX_SIDE: f64 = 10_000.0;

/// What a code says, and how it is wanted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QrText {
    /// The text.
    pub text: String,
    /// The side in mm, if one is asked for.
    pub width: Option<f64>,
    /// The level, if one is asked for.
    pub level: Option<Level>,
}

/// A code as a pen draws it.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Drawn {
    /// Strokes from the corner of the quiet zone.
    pub strokes: Vec<Stroke>,
    /// The side of the square with the quiet zone, in mm.
    pub side: f64,
    /// The least side a pen can draw, in mm.
    pub least: f64,
}

/// Draws a code within a room of `width` by `height` mm; `side` comes before the width the text asks for.
///
/// # Errors
///
/// The errors of [`encode`], [`QrError::TooSmall`] if a pen cannot draw it in this room, [`QrError::Side`] if its size is
/// not a number.
///
/// # Examples
///
/// ```
/// use vecscribe_parts::qr::{QrText, draw_qr};
///
/// let wanted = QrText { text: "https://example.org".to_owned(), ..QrText::default() };
/// let drawn = draw_qr(&wanted, 140.0, 180.0, None)?;
/// assert_eq!((drawn.side, drawn.least), (30.0, 24.0));
/// # Ok::<(), vecscribe_parts::qr::QrError>(())
/// ```
pub fn draw_qr(wanted: &QrText, width: f64, height: f64, side: Option<f64>) -> Result<Drawn, QrError> {
    let code = encode(&wanted.text, wanted.level.map_or(LevelChoice::AtLeast(Level::M), LevelChoice::Exactly))?;
    let modules = (code.size() + 2 * QUIET) as f64;
    let least = (modules * LEAST_MODULE - 1e-6).ceil();
    let asked = side.filter(|&s| s != 0.0).or(wanted.width.filter(|&w| w != 0.0)).unwrap_or(WIDTH.max(least));
    // as `min` of Python: what is not a number is passed by, unless it comes first
    let side = [height, asked].into_iter().fold(width, |least, v| if v < least { v } else { least });
    if side < modules * LEAST_MODULE - 1e-6 {
        return Err(QrError::TooSmall { least: least as u32 });
    }
    Ok(Drawn { strokes: fill_modules(&code, side / modules)?, side, least })
}

/// Dark modules from `start` to `end`, in mm without the rim of the pen.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Run {
    start: f64,
    end: f64,
}

/// Fills the dark modules of a row line by line; the pen goes on into the row below where it can.
///
/// # Errors
///
/// [`QrError::Side`] if a module of that many mm cannot be drawn: it has to be above nought, and the code no wider than
/// [`MAX_SIDE`].
pub fn fill_modules(code: &Code, module: f64) -> Result<Vec<Stroke>, QrError> {
    let side = (code.size() + 2 * QUIET) as f64 * module;
    if !(module > 0.0 && side <= MAX_SIDE) {
        return Err(QrError::Side);
    }
    let lines = (module / PEN - 1e-9).ceil().max(1.0) as usize;
    let inset = PEN.min(0.8 * module) / 2.0;
    let quiet = QUIET as f64;
    let mut left: Vec<Vec<Run>> = code.rows().map(|row| runs(row, module, inset)).collect();
    let level = |row: usize, line: usize| (row as f64 + quiet + (line as f64 + 0.5) / lines as f64) * module;
    let mut out = Vec::new();
    for first in 0..left.len() {
        while !left[first].is_empty() {
            let mut row = first;
            let mut run = left[first].remove(0);
            let mut x = run.start;
            let mut path = Vec::new();
            loop {
                for line in 0..lines {
                    let (y, other) = (level(row, line), if x == run.start { run.end } else { run.start });
                    go(&mut path, (x, y));
                    go(&mut path, (other, y));
                    x = other;
                }
                let Some(below) = left.get_mut(row + 1) else { break };
                let Some((distance, start, at)) = nearest(below, run, x) else { break };
                if distance > RETRACE {
                    break;
                }
                // where the pen may go down and stay on black
                let across = start.max(run.start).min(run.end);
                go(&mut path, (across, level(row, lines - 1)));
                go(&mut path, (across, level(row + 1, 0)));
                run = below.remove(at);
                row += 1;
                x = start;
            }
            out.push(path);
        }
    }
    Ok(out)
}

/// The runs of dark modules in a row.
fn runs(row: &[bool], module: f64, inset: f64) -> Vec<Run> {
    let mut out = Vec::new();
    let mut at = QUIET;
    for part in row.chunk_by(|a, b| a == b) {
        let end = at + part.len();
        if part[0] {
            out.push(Run { start: at as f64 * module + inset, end: end as f64 * module - inset });
        }
        at = end;
    }
    out
}

/// The end of a run below `run` that is nearest to `x`: how far, where, and which run.
fn nearest(below: &[Run], run: Run, x: f64) -> Option<(f64, f64, usize)> {
    let touching = below.iter().enumerate().filter(|(_, r)| r.start <= run.end && r.end >= run.start);
    let ends = touching.flat_map(|(at, r)| [r.start, r.end].map(|start| ((x - start).abs(), start, at)));
    ends.min_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(Ordering::Equal).then(a.1.partial_cmp(&b.1).unwrap_or(Ordering::Equal)))
}

/// Points that stay where the pen is are left out.
fn go(path: &mut Stroke, to: (f64, f64)) {
    if path.last() != Some(&to) {
        path.push(to);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(text: &str, width: Option<f64>, level: Option<Level>) -> QrText {
        QrText { text: text.to_owned(), width, level }
    }

    fn side(text: &str, width: Option<f64>, room: (f64, f64)) -> Result<f64, QrError> {
        draw_qr(&wanted(text, width, None), room.0, room.1, None).map(|drawn| drawn.side)
    }

    #[test]
    fn the_side_follows_from_the_wish_and_the_room() {
        let room = (140.0, 180.0);
        assert_eq!(side("https://example.org", None, room), Ok(30.0));
        assert_eq!(side("https://example.org", Some(50.0), room), Ok(50.0));
        assert_eq!(side("https://example.org", Some(50.0), (45.0, 40.0)), Ok(40.0));
        assert_eq!(side("https://example.org", Some(0.0), room), Ok(30.0));
        let long = "x".repeat(100);
        assert_eq!(side(&long, None, room), Ok(35.0));
        assert_eq!(side(&long, Some(35.0), room), Ok(35.0));
        assert_eq!(side(&long, None, (30.0, 180.0)), Err(QrError::TooSmall { least: 35 }));
        assert_eq!(side("a", Some(20.0), room), Err(QrError::TooSmall { least: 21 }));
        assert_eq!(side("a", Some(21.0), room), Ok(21.0));
        let given = draw_qr(&wanted("a", Some(50.0), None), 140.0, 180.0, Some(60.0)).map(|drawn| drawn.side);
        assert_eq!(given, Ok(60.0));
    }

    #[test]
    fn a_size_that_is_none() {
        for bad in [f64::NAN, f64::INFINITY, 1e300] {
            assert_eq!(side("a", Some(bad), (bad, bad)), Err(QrError::Side), "{bad}");
        }
        assert_eq!(side("a", Some(f64::NAN), (40.0, 180.0)), Ok(40.0));
        assert_eq!(side("a", None, (40.0, f64::NAN)), Ok(30.0));
        for bad in [-1.0, f64::NEG_INFINITY] {
            assert_eq!(side("a", Some(bad), (140.0, 180.0)), Err(QrError::TooSmall { least: 21 }), "{bad}");
        }
        let code = encode("a", LevelChoice::Exactly(Level::M)).expect("it fits");
        for bad in [f64::NAN, f64::INFINITY, 0.0, -1.0, 1e300] {
            assert_eq!(fill_modules(&code, bad), Err(QrError::Side), "{bad}");
        }
    }

    #[test]
    fn every_dark_module_is_filled_and_no_light_one() {
        let code = encode("Привет, мир!", LevelChoice::AtLeast(Level::M)).expect("it fits");
        for module in [0.7, 0.9, 0.95, 1.4, 3.0] {
            let mut touched = vec![false; code.size() * code.size()];
            for stroke in fill_modules(&code, module).expect("it can be drawn") {
                for pair in stroke.windows(2) {
                    for step in 0..=100 {
                        let part = f64::from(step) / 100.0;
                        let at = |from: f64, to: f64| ((from + (to - from) * part) / module) as usize - QUIET;
                        touched[at(pair[0].1, pair[1].1) * code.size() + at(pair[0].0, pair[1].0)] = true;
                    }
                }
            }
            assert_eq!(touched, code.dark, "{module}");
        }
    }

    #[test]
    fn the_lines_are_no_further_apart_than_the_pen_is_wide() {
        let code = Code { size: 1, dark: vec![true] };
        let heights = |module: f64| -> Vec<f64> {
            let strokes = fill_modules(&code, module).expect("it can be drawn");
            let mut heights: Vec<f64> = strokes.iter().flatten().map(|p| p.1).collect();
            heights.dedup();
            heights
        };
        assert_eq!(heights(0.45).len(), 1);
        assert_eq!(heights(0.46).len(), 2);
        assert_eq!(heights(0.9).len(), 2);
        assert_eq!(heights(0.91).len(), 3);
    }

    #[test]
    fn the_pen_goes_on_below_if_it_is_near() {
        let of = |rows: [&str; 2]| {
            let code = Code { size: 2, dark: rows.concat().chars().map(|c| c == '#').collect() };
            fill_modules(&code, 4.0).expect("it can be drawn").len()
        };
        assert_eq!(of(["##", "##"]), 1);
        assert_eq!(of(["#.", "#."]), 1);
        // the module below touches only with its corner, the pen would leave the black
        assert_eq!(of(["#.", ".#"]), 2);
    }

    #[test]
    fn up_to_six_mm_are_drawn_twice() {
        // three lines end on the right of the upper run, 5.5 mm from the end of the lower one
        let of = |lower: &str| {
            let code = Code { size: 12, dark: ["#".repeat(12), lower.to_owned()].concat().chars().map(|c| c == '#').collect() };
            fill_modules(&code, 1.1).expect("it can be drawn").len()
        };
        assert_eq!(of("#######....."), 1);
        assert_eq!(of("######......"), 2);
    }
}
