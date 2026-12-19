//! A sheet that was begun and not ended, so that it can be gone on with (`unfinished.py`).
//!
//! It outlives the program: the strokes are written once when the job begins, how many of them are on the paper
//! every second after that. The files are those of the Python version, written to the same bytes, so either program
//! offers what the other left.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::Value;
use vecscribe_geometry::python::round_to;
use vecscribe_geometry::{Point, Stroke};

/// Between two notes of the progress.
const EVERY: Duration = Duration::from_secs(1);

/// What a job puts on the paper, independent of pen, speeds and axes: strokes in drawing order, mm on the sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetPlan {
    /// In drawing order.
    pub strokes: Vec<Stroke>,
    /// Of the sheet, mm.
    pub width: f64,
    /// Of the sheet, mm.
    pub height: f64,
    /// What the window calls it.
    pub label: String,
}

/// What the window is told of a sheet that was left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Left {
    /// What the window calls it.
    pub label: String,
    /// Strokes on the paper.
    pub drawn: usize,
    /// Strokes of the whole sheet.
    pub strokes: usize,
}

#[derive(Debug, Default)]
struct State {
    plan: Option<SheetPlan>,
    drawn: usize,
    /// The files belong to the running job.
    writing: bool,
    noted: Option<Instant>,
}

/// The sheet that was left, in memory and in two files of a folder.
#[derive(Debug)]
pub struct Unfinished {
    sheet: PathBuf,
    count: PathBuf,
    state: Mutex<State>,
}

impl Unfinished {
    /// What was left in this folder by an earlier run, if anything sound.
    pub fn new(folder: &Path) -> Self {
        let (sheet, count) = (folder.join("unfinished.json"), folder.join("unfinished.count"));
        let state = match (read_plan(&sheet), read_count(&count)) {
            (Some(plan), Some(drawn)) if drawn < plan.strokes.len() => State { plan: Some(plan), drawn, ..State::default() },
            _ => State::default(),
        };
        Self { sheet, count, state: Mutex::new(state) }
    }

    /// The sheet and how many of its strokes are on the paper.
    pub fn plan(&self) -> Option<(SheetPlan, usize)> {
        let s = self.state.lock();
        s.plan.clone().map(|p| (p, s.drawn))
    }

    /// What there is to offer.
    pub fn left(&self) -> Option<Left> {
        let s = self.state.lock();
        s.plan.as_ref().map(|p| Left { label: p.label.clone(), drawn: s.drawn, strokes: p.strokes.len() })
    }

    /// A job begins; `keep` also after the program has ended, which is not worth it for the simulator.
    pub fn begin(&self, plan: SheetPlan, drawn: usize, keep: bool) {
        let mut s = self.state.lock();
        if keep {
            write(&self.sheet, &sheet_text(&plan));
            write(&self.count, &drawn.to_string());
            s.noted = Some(Instant::now());
        }
        (s.plan, s.drawn, s.writing) = (Some(plan), drawn, keep);
    }

    /// So many strokes are on the paper now.
    pub fn progress(&self, drawn: usize) {
        let mut s = self.state.lock();
        if drawn == s.drawn {
            return;
        }
        s.drawn = drawn;
        if s.writing && s.noted.is_none_or(|noted| noted.elapsed() > EVERY) {
            s.noted = Some(Instant::now());
            write(&self.count, &drawn.to_string());
        }
    }

    /// The job is over; what is left of it stays here unless there is nothing.
    pub fn end(&self, done: bool) {
        let mut s = self.state.lock();
        let all = s.plan.as_ref().is_some_and(|p| s.drawn >= p.strokes.len());
        if done || all {
            self.forget_in(&mut s);
        } else if s.writing {
            write(&self.count, &s.drawn.to_string());
        }
    }

    /// No more offered; the files go too.
    pub fn forget(&self) {
        let mut s = self.state.lock();
        self.forget_in(&mut s);
    }

    fn forget_in(&self, s: &mut State) {
        if s.writing || self.sheet.exists() {
            for path in [&self.sheet, &self.count] {
                let _ = std::fs::remove_file(path);
            }
        }
        *s = State::default();
    }

    #[cfg(test)]
    fn age_note(&self, by: Duration) {
        let mut s = self.state.lock();
        s.noted = s.noted.and_then(|n| n.checked_sub(by));
    }
}

/// Text written over the old one at once; a full disk must not stop a drawing.
fn write(path: &Path, text: &str) {
    let part = path.with_file_name(format!("{}.part", path.file_name().and_then(|n| n.to_str()).unwrap_or("unfinished")));
    let written = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&part, text));
    if written.and_then(|()| std::fs::rename(&part, path)).is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

fn read_count(path: &Path) -> Option<usize> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

fn read_plan(path: &Path) -> Option<SheetPlan> {
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
    let mut strokes = Vec::new();
    for s in kept.get("strokes")?.as_array()? {
        let values = s.as_array()?.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>()?;
        let points: Vec<Point> = values.as_chunks::<2>().0.iter().map(|&[x, y]| Point::new(x, y)).collect();
        if !points.is_empty() {
            strokes.push(points);
        }
    }
    Some(SheetPlan {
        strokes,
        width: kept.get("width")?.as_f64()?,
        height: kept.get("height")?.as_f64()?,
        label: kept.get("label")?.as_str()?.to_owned(),
    })
}

/// `json.dumps` of Python: `", "` and `": "` between, every letter beyond ASCII as `\uXXXX`, coordinates to a
/// thousandth of a millimetre.
fn sheet_text(plan: &SheetPlan) -> String {
    let number = |v: f64| Value::from(v).to_string();
    let strokes: Vec<String> = plan
        .strokes
        .iter()
        .map(|s| {
            let values: Vec<String> = s.iter().flat_map(|p| [p.x, p.y]).map(|v| number(round_to(v, 3))).collect();
            format!("[{}]", values.join(", "))
        })
        .collect();
    format!(
        "{{\"label\": {}, \"width\": {}, \"height\": {}, \"strokes\": [{}]}}",
        ascii_json(&plan.label),
        number(plan.width),
        number(plan.height),
        strokes.join(", ")
    )
}

fn ascii_json(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            ' '..='~' => out.push(c),
            _ => {
                let mut units = [0u16; 2];
                for unit in c.encode_utf16(&mut units) {
                    out.push_str(&format!("\\u{unit:04x}"));
                }
            }
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let f = std::env::temp_dir().join(format!("vecscribe-unfinished-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&f);
        std::fs::create_dir_all(&f).expect("a folder");
        f
    }

    fn stroke(points: &[(f64, f64)]) -> Stroke {
        points.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    fn plan() -> SheetPlan {
        SheetPlan {
            strokes: vec![
                stroke(&[(1.0, 2.0), (3.0, 4.0)]),
                stroke(&[(5.0, 6.0), (7.0, 8.0), (9.0, 10.0)]),
                stroke(&[(11.0, 12.0)]),
            ],
            width: 100.0,
            height: 120.0,
            label: "sheet 1".to_owned(),
        }
    }

    fn files(f: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(f).expect("read").map(|e| e.expect("entry").file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_sheet_is_kept_with_its_progress_and_offered_to_the_next_run() {
        let f = folder("kept");
        let left = Unfinished::new(&f);
        assert!(left.plan().is_none());
        left.begin(plan(), 0, true);
        left.progress(2);
        left.end(false);
        assert_eq!(Unfinished::new(&f).plan(), Some((plan(), 2)));
        assert_eq!(files(&f), ["unfinished.count", "unfinished.json"]);
    }

    #[test]
    fn the_file_is_the_one_python_writes() {
        let f = folder("bytes");
        let p = SheetPlan {
            strokes: vec![stroke(&[(1.23456789, 2.0), (3.0, 4.00049)])],
            width: 100.0,
            height: 50.5,
            label: "ы\"".into(),
        };
        Unfinished::new(&f).begin(p, 0, true);
        let text = std::fs::read_to_string(f.join("unfinished.json")).expect("written");
        // json.dumps({"label": 'ы"', "width": 100.0, "height": 50.5, "strokes": [[1.235, 2.0, 3.0, 4.0]]})
        assert_eq!(text, r#"{"label": "\u044b\"", "width": 100.0, "height": 50.5, "strokes": [[1.235, 2.0, 3.0, 4.0]]}"#);
        let found = Unfinished::new(&f).plan().expect("offered").0;
        assert_eq!((found.strokes, found.label.as_str()), (vec![stroke(&[(1.235, 2.0), (3.0, 4.0)])], "ы\""));
    }

    #[test]
    fn a_sheet_of_the_simulator_is_not_written() {
        let f = folder("simulator");
        let left = Unfinished::new(&f);
        left.begin(plan(), 1, false);
        left.progress(2);
        left.end(false);
        assert_eq!((left.plan(), files(&f).len()), (Some((plan(), 2)), 0));
        assert!(Unfinished::new(&f).plan().is_none());
    }

    #[test]
    fn the_progress_is_noted_every_second_and_not_more_often() {
        let f = folder("every");
        let left = Unfinished::new(&f);
        left.begin(plan(), 0, true);
        let count = || std::fs::read_to_string(f.join("unfinished.count")).expect("count");
        left.progress(1);
        assert_eq!(count(), "0");
        left.age_note(EVERY + Duration::from_millis(100));
        left.progress(2);
        assert_eq!(count(), "2");
        left.progress(2);
        left.end(false);
        assert_eq!(count(), "2");
    }

    #[test]
    fn a_finished_sheet_is_forgotten() {
        for (done, drawn) in [(true, 1), (false, 3), (true, 3)] {
            let f = folder(&format!("finished-{done}-{drawn}"));
            let left = Unfinished::new(&f);
            left.begin(plan(), 0, true);
            left.progress(drawn);
            left.end(done);
            assert!(left.plan().is_none() && files(&f).is_empty() && Unfinished::new(&f).plan().is_none());
        }
    }

    #[test]
    fn forgetting_removes_what_was_found_and_is_harmless_twice() {
        let f = folder("forget");
        Unfinished::new(&f).begin(plan(), 1, true);
        let found = Unfinished::new(&f);
        assert!(found.plan().is_some());
        found.forget();
        found.forget();
        assert!(files(&f).is_empty() && Unfinished::new(&f).plan().is_none());
        Unfinished::new(&f.join("nowhere")).forget();
    }

    #[test]
    fn damaged_files_offer_nothing() {
        let good = r#"{"label": "a", "width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}"#;
        let cases: [(Option<&str>, Option<&str>); 20] = [
            (Some(good), None),
            (None, Some("0")),
            (Some(""), Some("0")),
            (Some("not json"), Some("0")),
            (Some("[1, 2]"), Some("0")),
            (Some("null"), Some("0")),
            (Some(r#"{"width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}"#), Some("0")),
            (Some(r#"{"label": "a", "height": 1, "strokes": [[0, 0, 1, 1]]}"#), Some("0")),
            (Some(r#"{"label": "a", "width": 1, "height": 1}"#), Some("0")),
            (Some(r#"{"label": "a", "width": 1, "height": 1, "strokes": "ab"}"#), Some("0")),
            (Some(r#"{"label": "a", "width": 1, "height": 1, "strokes": [5]}"#), Some("0")),
            (Some(r#"{"label": "a", "width": 1, "height": 1, "strokes": [["x", "y"]]}"#), Some("0")),
            (Some(r#"{"label": "a", "width": "wide", "height": 1, "strokes": [[0, 0, 1, 1]]}"#), Some("0")),
            (Some(r#"{"label": "a", "width": 1, "height": 1, "strokes": [[]]}"#), Some("0")),
            (Some(good), Some("")),
            (Some(good), Some("abc")),
            (Some(good), Some("-1")),
            (Some(good), Some("1")),
            (Some(good), Some("9")),
            (Some(&good[..good.len() - 2]), Some("0")),
        ];
        for (n, (sheet, count)) in cases.iter().enumerate() {
            let f = folder(&format!("damaged-{n}"));
            if let Some(t) = sheet {
                std::fs::write(f.join("unfinished.json"), t).expect("written");
            }
            if let Some(t) = count {
                std::fs::write(f.join("unfinished.count"), t).expect("written");
            }
            assert!(Unfinished::new(&f).plan().is_none(), "case {n}");
        }
        let f = folder("junk");
        std::fs::write(f.join("unfinished.json"), b"\xff\xfe\x00\x01 junk").expect("written");
        std::fs::write(f.join("unfinished.count"), b"\xff\xff").expect("written");
        assert!(Unfinished::new(&f).plan().is_none());
        let f = folder("folders");
        std::fs::create_dir(f.join("unfinished.json")).expect("a folder");
        std::fs::create_dir(f.join("unfinished.count")).expect("a folder");
        assert!(Unfinished::new(&f).plan().is_none());
        let f = folder("good");
        std::fs::write(
            f.join("unfinished.json"),
            r#"{"label": "a", "width": 9, "height": 8, "strokes": [[0, 0, 1, 1], [2, 2, 3, 3]]}"#,
        )
        .expect("written");
        std::fs::write(f.join("unfinished.count"), "1\n").expect("written");
        let (found, drawn) = Unfinished::new(&f).plan().expect("offered");
        assert_eq!((found.strokes.len(), found.width, found.height, found.label.as_str(), drawn), (2, 9.0, 8.0, "a", 1));
    }

    #[test]
    fn a_folder_that_cannot_be_made_does_not_stop_the_record() {
        let f = folder("blocked");
        std::fs::write(f.join("file"), "x").expect("written");
        let left = Unfinished::new(&f.join("file").join("inside"));
        left.begin(plan(), 0, true);
        left.progress(1);
        left.end(false);
        assert_eq!(left.plan(), Some((plan(), 1)));
        left.begin(plan(), 0, true);
        left.end(true);
        assert!(left.plan().is_none());
    }
}
