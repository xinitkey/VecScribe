//! The golden files of the Python version, and the strokes it laid out (tools/dump_strokes.py).
#![allow(dead_code, reason = "every test uses some of it")]

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use vecscribe_machine::geometry::{Order, Point, Stroke};
use vecscribe_machine::profile::MachineProfile;

/// The folder `golden` of the repository.
pub fn golden() -> PathBuf {
    env::var_os("VECSCRIBE_GOLDEN").map_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden").into(), PathBuf::from)
}

/// Where `dump_strokes.py` wrote.
pub fn dumped() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/strokes");
    env::var_os("VECSCRIBE_STROKES").map_or(here, PathBuf::from)
}

/// A golden case.
pub struct Case {
    pub id: String,
    pub question: Value,
    pub answer: Value,
}

impl Case {
    pub fn profile(&self) -> MachineProfile {
        let fresh = MachineProfile::default();
        match self.question.get("profile") {
            Some(patch) => fresh.patched(patch).unwrap_or_else(|e| panic!("{}: {e}", self.id)),
            None => fresh,
        }
    }

    /// A file beside the answer.
    pub fn file(&self, ending: &str) -> String {
        let path = golden().join("expected").join(format!("{}.{ending}", self.id));
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
    }
}

/// All golden cases of some groups, or of every group.
pub fn cases(groups: &[&str]) -> Vec<Case> {
    let expected = golden().join("expected");
    let mut out = Vec::new();
    for group in names(&expected) {
        if !groups.is_empty() && !groups.contains(&group.as_str()) {
            continue;
        }
        for name in names(&expected.join(&group)) {
            let Some(case) = name.strip_suffix(".json") else { continue };
            let path = expected.join(&group).join(&name);
            let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let mut value: Value = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            out.push(Case { id: format!("{group}/{case}"), question: value["case"].take(), answer: value["answer"].take() });
        }
    }
    out
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()));
    let mut out: Vec<String> =
        entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| !n.starts_with('.')).collect();
    out.sort();
    out
}

/// A sheet as it was laid out.
pub struct Sheet {
    pub width: f64,
    pub height: f64,
    pub order: Order,
    pub strokes: Vec<Stroke>,
}

/// The sheets of a case; none when it has none.
pub fn sheets(id: &str) -> Option<Vec<Sheet>> {
    let data = fs::read(dumped().join(format!("{id}.strokes"))).ok()?;
    let end = data.iter().position(|&b| b == b'\n').expect("a line of JSON");
    let head: Value = serde_json::from_slice(&data[..end]).expect("JSON");
    let mut values = data[end + 1..].as_chunks().0.iter().map(|&b| f64::from_le_bytes(b));
    let mut next = || values.next().expect("a number");
    let out = head["sheets"].as_array().expect("sheets").iter().map(|s| Sheet {
        width: s["width"].as_f64().expect("a width"),
        height: s["height"].as_f64().expect("a height"),
        order: if s["optimize"] == Value::Bool(true) { Order::Best } else { Order::AsGiven },
        strokes: s["points"]
            .as_array()
            .expect("points")
            .iter()
            .map(|n| (0..n.as_u64().expect("a count")).map(|_| Point::new(next(), next())).collect())
            .collect(),
    });
    Some(out.collect())
}

/// Where two texts part, for a message that can be read.
pub fn first_difference(want: &str, got: &str) -> String {
    let (a, b): (Vec<&str>, Vec<&str>) = (want.lines().collect(), got.lines().collect());
    let n = (0..a.len().max(b.len())).find(|&n| a.get(n) != b.get(n)).unwrap_or(0);
    format!("line {}: {:?} / {:?}", n + 1, a.get(n), b.get(n))
}
