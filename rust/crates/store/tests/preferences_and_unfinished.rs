//! The window's choices, the draft, and a sheet that was not finished.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::{Map, Value, json};
use vecscribe_geometry::{Point, Stroke};
use vecscribe_store::{Keep, MAX_DRAFT, Preferences, SheetPlan, Unfinished};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("vecscribe-kept-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn names(&self) -> Vec<String> {
        let mut out: Vec<String> =
            fs::read_dir(&self.0).expect("a folder").map(|e| e.expect("a file").file_name().to_string_lossy().into()).collect();
        out.sort();
        out
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn values(value: Value) -> Map<String, Value> {
    value.as_object().expect("an object").clone()
}

fn stroke(points: &[(f64, f64)]) -> Stroke {
    points.iter().map(|&p| p.into()).collect()
}

fn plan() -> SheetPlan {
    let strokes = vec![stroke(&[(1.0, 2.0), (3.0, 4.0)]), stroke(&[(5.0, 6.0)]), stroke(&[(7.0, 8.0), (9.0, 1.5)])];
    SheetPlan { strokes, width: 165.0, height: 205.0, label: "лист 1".into() }
}

#[test]
fn preferences_and_the_draft_are_kept_apart() {
    let folder = Folder::new();
    let (choices, draft) = (Preferences::new(&folder.0), Preferences::draft(&folder.0));
    assert!(choices.get().is_empty() && draft.get().is_empty());
    draft.update(values(json!({"text": "x".repeat(200_000), "format": "plain"}))).expect("kept");
    choices.update(values(json!({"font": "caveat", "lang": "ru"}))).expect("kept");
    let all = choices.update(values(json!({"lang": "en"}))).expect("kept");
    assert_eq!(Value::Object(all), json!({"font": "caveat", "lang": "en"}));
    assert_eq!(Preferences::new(&folder.0).get(), values(json!({"font": "caveat", "lang": "en"})));
    assert_eq!(Preferences::draft(&folder.0).get()["format"], "plain");
    assert_eq!(folder.names(), ["draft.json", "preferences.json"]);
}

#[test]
fn what_cannot_be_read_just_now_is_not_written_over() {
    let folder = Folder::new();
    // a folder in place of the file: there, and not to be read
    fs::create_dir(folder.0.join("preferences.json")).expect("a folder");
    let choices = Preferences::new(&folder.0);
    assert!(choices.get().is_empty());
    assert_eq!(choices.update(values(json!({"lang": "en"}))).expect_err("not read").code(), "OSError");
    assert_eq!(folder.names(), ["preferences.json"], "nothing half written is left");
}

#[test]
fn too_much_is_refused_and_the_old_stays() {
    let folder = Folder::new();
    let draft = Preferences::draft(&folder.0);
    draft.update(values(json!({"text": "kept"}))).expect("kept");
    let refused = draft.update(values(json!({"text": "я".repeat(MAX_DRAFT / 2 + 1)}))).expect_err("too much");
    assert_eq!(refused.code(), "PreferencesError");
    assert_eq!(draft.get()["text"], "kept");
    draft.update(values(json!({"text": "a".repeat(MAX_DRAFT / 2)}))).expect("kept");
}

#[test]
fn a_damaged_file_remembers_nothing_and_can_be_written_over() {
    for junk in [&b"\xff\xfe\x00 not utf-8 \x80"[..], b"{\"text\": \"cut off", b"", b"[1, 2]", b"\"text\""] {
        let folder = Folder::new();
        fs::write(folder.0.join("draft.json"), junk).expect("a file");
        let draft = Preferences::draft(&folder.0);
        assert!(draft.get().is_empty());
        draft.update(values(json!({"text": "again"}))).expect("kept");
        assert_eq!(draft.get()["text"], "again");
    }
}

#[test]
fn a_sheet_is_kept_with_its_progress_for_the_next_run() {
    let folder = Folder::new();
    let left = Unfinished::new(&folder.0);
    assert_eq!(left.found(), None);
    left.begin(plan(), 0, Keep::OnDisk);
    left.progress(2);
    left.end(false);
    assert_eq!(Unfinished::new(&folder.0).found(), Some((plan(), 2)));
    assert_eq!(folder.names(), ["unfinished.count", "unfinished.json"]);
}

#[test]
fn coordinates_are_kept_to_a_thousandth_of_a_millimetre() {
    let folder = Folder::new();
    let sheet = SheetPlan {
        strokes: vec![stroke(&[(1.234_567_89, 2.0), (3.0, 4.000_49)])],
        width: 100.0,
        height: 50.5,
        label: "ы".into(),
    };
    Unfinished::new(&folder.0).begin(sheet, 0, Keep::OnDisk);
    let (found, _) = Unfinished::new(&folder.0).found().expect("a sheet");
    assert_eq!(found.strokes, [vec![Point::new(1.235, 2.0), Point::new(3.0, 4.0)]]);
    assert_eq!((found.width, found.height, found.label.as_str()), (100.0, 50.5, "ы"));
}

#[test]
fn a_sheet_of_the_simulator_is_not_written() {
    let folder = Folder::new();
    let left = Unfinished::new(&folder.0);
    left.begin(plan(), 1, Keep::InMemory);
    left.progress(2);
    left.end(false);
    assert_eq!(left.found(), Some((plan(), 2)));
    assert!(folder.names().is_empty());
}

#[test]
fn the_last_progress_is_written_when_the_job_ends_and_a_finished_sheet_is_forgotten() {
    let folder = Folder::new();
    let left = Unfinished::new(&folder.0);
    left.begin(plan(), 0, Keep::OnDisk);
    left.progress(1);
    left.end(false);
    assert_eq!(fs::read_to_string(folder.0.join("unfinished.count")).expect("a count"), "1");
    for (done, drawn) in [(true, 1), (false, 3)] {
        left.begin(plan(), 0, Keep::OnDisk);
        left.progress(drawn);
        left.end(done);
        assert_eq!(left.found(), None);
        assert!(folder.names().is_empty());
    }
    left.forget();
    left.forget();
    let other = SheetPlan { label: "sheet 2".into(), ..plan() };
    left.begin(plan(), 2, Keep::OnDisk);
    left.begin(other.clone(), 0, Keep::OnDisk);
    assert_eq!(Unfinished::new(&folder.0).found(), Some((other, 0)));
}

#[test]
fn damaged_files_offer_nothing() {
    let sheet = |v: Value| v.to_string();
    let good = sheet(json!({"label": "a", "width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}));
    let cases: Vec<Vec<(&str, String)>> = vec![
        vec![],
        vec![("unfinished.json", good.clone())],
        vec![("unfinished.count", "0".into())],
        vec![("unfinished.json", String::new()), ("unfinished.count", "0".into())],
        vec![("unfinished.json", "not json".into()), ("unfinished.count", "0".into())],
        vec![("unfinished.json", "[1, 2]".into()), ("unfinished.count", "0".into())],
        vec![
            ("unfinished.json", sheet(json!({"width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}))),
            ("unfinished.count", "0".into()),
        ],
        vec![
            ("unfinished.json", sheet(json!({"label": "a", "height": 1, "strokes": [[0, 0, 1, 1]]}))),
            ("unfinished.count", "0".into()),
        ],
        vec![
            ("unfinished.json", sheet(json!({"label": "a", "width": 1, "height": 1, "strokes": "ab"}))),
            ("unfinished.count", "0".into()),
        ],
        vec![
            ("unfinished.json", sheet(json!({"label": "a", "width": 1, "height": 1, "strokes": [5]}))),
            ("unfinished.count", "0".into()),
        ],
        vec![
            ("unfinished.json", sheet(json!({"label": "a", "width": 1, "height": 1, "strokes": [["x", "y"]]}))),
            ("unfinished.count", "0".into()),
        ],
        vec![
            ("unfinished.json", sheet(json!({"label": "a", "width": "wide", "height": 1, "strokes": [[0, 0, 1, 1]]}))),
            ("unfinished.count", "0".into()),
        ],
        vec![
            ("unfinished.json", sheet(json!({"label": "a", "width": 1, "height": 1, "strokes": [[]]}))),
            ("unfinished.count", "0".into()),
        ],
        vec![("unfinished.json", good.clone()), ("unfinished.count", String::new())],
        vec![("unfinished.json", good.clone()), ("unfinished.count", "abc".into())],
        vec![("unfinished.json", good.clone()), ("unfinished.count", "-1".into())],
        vec![("unfinished.json", good.clone()), ("unfinished.count", "1".into())],
        vec![("unfinished.json", good[..good.len() - 2].to_owned()), ("unfinished.count", "0".into())],
    ];
    for files in cases {
        let folder = Folder::new();
        for (name, text) in &files {
            fs::write(folder.0.join(name), text).expect("a file");
        }
        assert_eq!(Unfinished::new(&folder.0).found(), None, "{files:?}");
    }
    let folder = Folder::new();
    fs::write(folder.0.join("unfinished.json"), b"\xff\xfe\x00\x01 junk").expect("a file");
    fs::write(folder.0.join("unfinished.count"), b"\xff\xff").expect("a file");
    assert_eq!(Unfinished::new(&folder.0).found(), None);
    let folders = Folder::new();
    fs::create_dir(folders.0.join("unfinished.json")).expect("a folder");
    fs::create_dir(folders.0.join("unfinished.count")).expect("a folder");
    assert_eq!(Unfinished::new(&folders.0).found(), None);
    let fine = Folder::new();
    fs::write(
        fine.0.join("unfinished.json"),
        sheet(json!({"label": "a", "width": 9, "height": 8, "strokes": [[0, 0, 1, 1], [2, 2, 3, 3]]})),
    )
    .expect("a file");
    fs::write(fine.0.join("unfinished.count"), "1\n").expect("a file");
    let (found, drawn) = Unfinished::new(&fine.0).found().expect("a sheet");
    assert_eq!((found.strokes.len(), found.width, drawn), (2, 9.0, 1));
}

#[test]
fn a_folder_that_cannot_be_made_does_not_stop_the_record() {
    let folder = Folder::new();
    let blocked = folder.0.join("a file");
    fs::write(&blocked, "in the way").expect("a file");
    let left = Unfinished::new(&blocked.join("inside"));
    left.begin(plan(), 0, Keep::OnDisk);
    left.progress(1);
    left.end(false);
    assert_eq!(left.found(), Some((plan(), 1)));
}
