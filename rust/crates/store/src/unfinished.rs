//! A sheet that was begun and not ended, so that it can be gone on with.
//!
//! It outlives the program: the strokes are written once when the job begins, how many of them are on the paper every
//! second after that.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vecscribe_geometry::{Point, Stroke};

use crate::files::replace;

/// Time between two notes of the progress.
const EVERY: Duration = Duration::from_secs(1);

/// What a job puts on the paper, whatever the pen, the speeds and the axes.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetPlan {
    /// In the order they are drawn, on the sheet, mm.
    pub strokes: Vec<Stroke>,
    /// Width of the sheet, mm.
    pub width: f64,
    /// Height of the sheet, mm.
    pub height: f64,
    /// What the window calls it.
    pub label: String,
}

impl SheetPlan {
    /// The text of the file; coordinates to a thousandth of a millimetre.
    fn to_text(&self) -> String {
        let round = |v: f64| format!("{v:.3}").parse::<f64>().unwrap_or(v);
        let strokes: Vec<Vec<f64>> =
            self.strokes.iter().map(|s| s.iter().flat_map(|p| [round(p.x), round(p.y)]).collect()).collect();
        json!({"label": self.label, "width": self.width, "height": self.height, "strokes": strokes}).to_string()
    }

    /// None for anything that is not a sheet with at least one stroke.
    fn from_text(text: &str) -> Option<Self> {
        let kept: Value = serde_json::from_str(text).ok()?;
        let number = |v: &Value| v.as_f64().or_else(|| v.as_str()?.trim().parse().ok());
        let stroke = |s: &Value| -> Option<Stroke> {
            let values = s.as_array()?.iter().map(number).collect::<Option<Vec<f64>>>()?;
            Some(values.as_chunks().0.iter().map(|&[x, y]| Point::new(x, y)).collect())
        };
        let strokes: Vec<Stroke> = kept.get("strokes")?.as_array()?.iter().map(stroke).collect::<Option<_>>()?;
        let label = kept.get("label")?;
        Some(Self {
            strokes: strokes.into_iter().filter(|s| !s.is_empty()).collect(),
            width: number(kept.get("width")?)?,
            height: number(kept.get("height")?)?,
            label: label.as_str().map_or_else(|| label.to_string(), str::to_owned),
        })
    }
}

/// Whether a sheet is written down, so that the next run of the program can go on with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// It is: a real plotter.
    OnDisk,
    /// Only while the program runs: the simulator.
    InMemory,
}

#[derive(Debug, Default)]
struct State {
    plan: Option<SheetPlan>,
    drawn: usize,
    noted: Option<Instant>,
    /// The files belong to the running job.
    writing: bool,
}

/// The sheet left unfinished, if there is one.
#[derive(Debug)]
pub struct Unfinished {
    sheet: PathBuf,
    count: PathBuf,
    state: Mutex<State>,
}

impl Unfinished {
    /// Looks for a sheet a former run left in a folder; damaged files offer nothing.
    #[must_use]
    pub fn new(folder: &Path) -> Self {
        let (sheet, count) = (folder.join("unfinished.json"), folder.join("unfinished.count"));
        let mut state = State::default();
        let plan = fs::read_to_string(&sheet).ok().and_then(|t| SheetPlan::from_text(&t));
        let drawn = fs::read_to_string(&count).ok().and_then(|t| t.trim().parse::<i64>().ok());
        if let (Some(plan), Some(drawn)) = (plan, drawn.and_then(|d| usize::try_from(d).ok()))
            && drawn < plan.strokes.len()
        {
            state.plan = Some(plan);
            state.drawn = drawn;
        }
        Self { sheet, count, state: Mutex::new(state) }
    }

    /// The sheet and how many of its strokes are drawn.
    #[must_use]
    pub fn found(&self) -> Option<(SheetPlan, usize)> {
        let state = self.lock();
        state.plan.clone().map(|plan| (plan, state.drawn))
    }

    /// A job begins.
    pub fn begin(&self, plan: SheetPlan, drawn: usize, keep: Keep) {
        let mut state = self.lock();
        let writing = keep == Keep::OnDisk;
        if writing {
            write(&self.sheet, &plan.to_text());
            write(&self.count, &drawn.to_string());
        }
        *state = State { plan: Some(plan), drawn, noted: writing.then(Instant::now), writing };
    }

    /// So many strokes are on the paper; written at most once a second.
    pub fn progress(&self, drawn: usize) {
        let mut state = self.lock();
        if drawn == state.drawn {
            return;
        }
        state.drawn = drawn;
        if state.writing && state.noted.is_none_or(|t| t.elapsed() > EVERY) {
            state.noted = Some(Instant::now());
            write(&self.count, &drawn.to_string());
        }
    }

    /// The job is over; what is left of it stays unless there is nothing.
    pub fn end(&self, done: bool) {
        let mut state = self.lock();
        let all = state.plan.as_ref().is_some_and(|p| state.drawn >= p.strokes.len());
        if done || all {
            self.forget_in(&mut state);
        } else if state.writing {
            write(&self.count, &state.drawn.to_string());
        }
    }

    /// No sheet is left, on the disk either.
    pub fn forget(&self) {
        self.forget_in(&mut self.lock());
    }

    fn forget_in(&self, state: &mut State) {
        let had = state.writing || self.sheet.exists();
        *state = State::default();
        if had {
            for path in [&self.sheet, &self.count] {
                let _ = fs::remove_file(path);
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("no thread panics while it holds the unfinished sheet")
    }
}

/// A full disk must not stop a drawing.
fn write(path: &Path, text: &str) {
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let _ = replace(path, text, Path::new(&part));
}
