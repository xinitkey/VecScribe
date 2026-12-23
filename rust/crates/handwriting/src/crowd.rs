//! Sheets of many people, neat ones and scrawls, photographed well and badly: what is read of each.

use vecscribe_geometry::{Point, Stroke};
use vecscribe_imaging::Grey;

use crate::alike::off;
use crate::hands::Hand;
use crate::sheet::CELL;
use crate::simulated::{Camera, Chance, NOTEBOOK, Notebook, Print, Sheeted, Written, in_rows, in_squares, on_form};
use crate::{HandwritingError, Paper, Sheet, SheetRead, State, read_sheet, sheet::PAGE};

/// A sheet somebody filled in and photographed.
struct Filled {
    sheet: Sheet,
    paper: Paper,
    hand: Hand,
    truth: Vec<Written>,
    photo: Grey,
}

impl Filled {
    /// By somebody so hasty, with a photo so bad. Everybody has a number.
    fn by(number: u64, sheet: Sheet, paper: Paper, hasty: f64, bad: f64) -> Self {
        let hand = Hand::of(hasty, number);
        let mut chance = Chance::new(number.wrapping_mul(7_331));
        let mut between = |least: f64, most: f64| least + (most - least) * (chance.next() + 1.0) / 2.0;
        let (places, room, mut page) = if paper == Paper::Form {
            let print = if between(0.0, 1.0) < 0.75 { Print::Colour } else { Print::AllBlack };
            (on_form(sheet), CELL.0, Sheeted::printed(sheet, print, 8.0))
        } else {
            let kind = Notebook {
                lines: between(0.62, 0.92) as f32,
                askew: between(0.2, 0.4 + 0.5 * hasty),
                pen: hand.pen,
                ink: hand.ink as f32,
                ..Notebook::of(sheet)
            };
            // a hasty one does not count the squares: the rows are not where they should be
            let places = if hasty > 0.45 && sheet == Sheet::Russian {
                let near = between(-0.4, 0.4 * hasty);
                let rows = [4.0, 7.0, 10.0, 13.0, 16.0, 19.0, 22.0, 25.0].map(|r| r + near + 0.5 * hasty * between(-1.0, 1.0));
                in_rows(sheet, &rows, between(-2.0, 2.5) * hasty)
            } else {
                in_squares(sheet)
            };
            (places, 15.0, Sheeted::squared(kind, number, 8.0))
        };
        // on the form there is more room
        let hand = if paper == Paper::Form { hand.larger(1.25) } else { hand };
        let truth = hand.write(&places, room);
        for stroke in truth.iter().flat_map(|l| &l.strokes) {
            let from = 6.0 * between(0.0, 1.0);
            page.pressed_line(stroke, |gone| {
                let more = hand.pressed * (0.9 * gone + from).sin();
                (hand.pen * (1.0 + 0.6 * more), (hand.ink - 0.35 * more).clamp(0.05, 0.75) as f32)
            });
        }
        let size = if paper == Paper::Form { PAGE } else { NOTEBOOK };
        let photo = Camera::bad(bad, number, size).photo(&page);
        Self { sheet, paper, hand, truth, photo }
    }

    fn read(&self) -> Result<SheetRead, HandwritingError> {
        read_sheet(&self.photo, self.paper, None)
    }
}

/// How well one letter was read.
struct Judged {
    ch: char,
    state: Option<State>,
    /// The farthest any of what was written is from what was read, and the other way round, millimetres; a little of both
    /// ends is left out.
    missed: f64,
    added: f64,
    /// How far from the line it was written on it stands.
    stands: f64,
    strokes: Vec<Stroke>,
}

fn judged(read: &SheetRead, truth: &[Written]) -> Vec<Judged> {
    let places = if read.paper == Paper::Form { on_form(read.sheet) } else { in_squares(read.sheet) };
    let middle = |strokes: &[Stroke]| {
        let all = |of: fn(&Point) -> f64| {
            let all = || strokes.iter().flatten().map(of);
            (all().fold(f64::INFINITY, f64::min) + all().fold(f64::NEG_INFINITY, f64::max)) / 2.0
        };
        (all(|p| p.x), all(|p| p.y))
    };
    let of = |w: &Written| {
        let letter = read.letters.iter().find(|l| l.ch == w.ch);
        let Some(letter) = letter.filter(|l| !l.strokes.is_empty()) else {
            let far = f64::INFINITY;
            return Judged {
                ch: w.ch,
                state: letter.map(|l| l.state),
                missed: far,
                added: far,
                stands: 0.0,
                strokes: Vec::new(),
            };
        };
        let (a, b) = (middle(&letter.strokes), middle(&w.strokes));
        let by = if read.paper == Paper::Form {
            places.iter().find(|p| p.0 == w.ch).map_or((0.0, 0.0), |p| (p.1, p.2))
        } else {
            // on squared paper a letter is told from the place where it was found
            (b.0 - a.0, b.1 - a.1)
        };
        let place = |p: &Point| Point::new(p.x + by.0, p.y + by.1);
        let strokes: Vec<Stroke> = letter.strokes.iter().map(|s| s.iter().map(place).collect()).collect();
        let (missed, added) = (off(&w.strokes, &strokes, 0.03), off(&strokes, &w.strokes, 0.03));
        Judged { ch: w.ch, state: Some(letter.state), missed, added, stands: by.1 - w.stands, strokes }
    };
    truth.iter().map(of).collect()
}

/// Whoever writes, and however the photo comes out, a font is made of it: no letter is lost, and hardly any looks different.
#[test]
fn whoever_writes_the_letters_are_read_as_they_were_written() {
    // a neat hand, a usual one with a bad photo, and a scrawl; how many letters may have a stroke too few or too many
    let all = [
        (301, Sheet::Latin, Paper::Squared, 0.0, 0.3, 0),
        (302, Sheet::Russian, Paper::Form, 0.4, 0.7, 2),
        (303, Sheet::Russian, Paper::Squared, 1.0, 0.3, 5),
        (304, Sheet::Signs, Paper::Squared, 0.6, 0.3, 2),
    ];
    for (number, sheet, paper, hasty, bad, most) in all {
        let filled = Filled::by(number, sheet, paper, hasty, bad);
        let read = filled.read().unwrap_or_else(|why| panic!("{number}: {why:?}"));
        assert_eq!(read.sheet, sheet, "{number}");
        let letters = judged(&read, &filled.truth);
        let lost: String = letters.iter().filter(|l| !l.state.is_some_and(State::usable)).map(|l| l.ch).collect();
        assert_eq!(lost, "", "{number}: lost");
        let unlike: String = letters.iter().filter(|l| l.missed.max(l.added) > 0.45).map(|l| l.ch).collect();
        assert!(unlike.chars().count() <= most, "{number}: {unlike} do not look as they were written");
    }
}

/// `CROWD=folder FROM=0 TO=24 cargo test -- --ignored crowd`: sheets of all kinds with what was read of each, for looking at.
#[test]
#[ignore = "makes many sheets to look at"]
fn a_crowd_fills_in_sheets() {
    use std::fmt::Write as _;
    let number = |name: &str, usual: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(usual);
    let Ok(folder) = std::env::var("CROWD") else { return };
    let line = |strokes: &[Stroke]| {
        let stroke = |s: &Stroke| s.iter().map(|p| format!("{:.2},{:.2}", p.x, p.y)).collect::<Vec<_>>().join(" ");
        strokes.iter().map(stroke).collect::<Vec<_>>().join(";")
    };
    for n in number("FROM", 0)..number("TO", 8) {
        // every pair of hands and photos comes by
        let (hasty, bad) = ((n % 5) as f64 / 4.0, (n / 5 % 4) as f64 / 3.0);
        let sheet = [Sheet::Russian, Sheet::Russian, Sheet::Latin, Sheet::Russian, Sheet::Signs][(n / 20 % 5) as usize];
        let paper = if n / 5 % 3 == 2 { Paper::Form } else { Paper::Squared };
        let filled = Filled::by(n, sheet, paper, hasty, bad);
        let start = std::time::Instant::now();
        let read = filled.read();
        let took = start.elapsed().as_secs_f64();
        let mut out = format!(
            "{n} hasty {hasty:.2} bad {bad:.2} {:?} {:?} high {:.2} pen {:.2} ",
            sheet, paper, filled.hand.high, filled.hand.pen
        );
        match &read {
            Err(why) => writeln!(out, "refused {why:?}").expect("written"),
            Ok(read) if read.sheet != filled.sheet => writeln!(out, "refused wrong {:?}", read.sheet).expect("written"),
            Ok(read) => {
                writeln!(out, "took {took:.1} unclear {:?}", read.unclear).expect("written");
                for (j, w) in judged(read, &filled.truth).iter().zip(&filled.truth) {
                    let state = j.state.map_or("None".to_owned(), |s| format!("{s:?}"));
                    let numbers = format!("{:.3}\t{:.3}\t{:.2}", j.missed, j.added, j.stands);
                    writeln!(out, "{}\t{state}\t{numbers}\t{}\t{}", j.ch, line(&w.strokes), line(&j.strokes)).expect("written");
                }
            }
        }
        std::fs::write(format!("{folder}/{n}.txt"), out).expect("written");
        let mut pgm = format!("P5 {} {} 255\n", filled.photo.width(), filled.photo.height()).into_bytes();
        pgm.extend(filled.photo.pixels());
        std::fs::write(format!("{folder}/{n}.pgm"), pgm).expect("written");
    }
}
