//! The answers of the Python version to single questions, see `golden/README.md` there.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

/// The cases that are about this crate.
const CASES: [&str; 15] = [
    "expressions",
    "hyphens",
    "numbers",
    "numpy-random-0",
    "numpy-random-1",
    "numpy-random-123456789",
    "numpy-random-2",
    "numpy-random-77",
    "qr",
    "random-0",
    "random-1",
    "random-123456789",
    "random-2",
    "random-77",
    "read-text",
];

fn golden() -> PathBuf {
    env::var_os("VECSCRIBE_GOLDEN")
        .map_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden")), PathBuf::from)
}

fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()));
    let mut names: Vec<String> = entries
        .map(|entry| entry.expect("an entry").path().file_stem().expect("a name").to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn every_case_is_answered_as_python_answers_it() {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join("golden");
    if out.join("parts").is_dir() {
        for name in names(&out.join("parts")) {
            fs::remove_file(out.join("parts").join(format!("{name}.json"))).expect("an old answer can be removed");
        }
    }
    let status = Command::new(env!("CARGO_BIN_EXE_parts-answers")).arg(golden()).arg(&out).status().expect("parts-answers runs");
    assert!(status.success(), "parts-answers: {status}");
    assert_eq!(names(&out.join("parts")), CASES);
    for name in CASES {
        let file = format!("{name}.json");
        let want = fs::read_to_string(golden().join("expected/parts").join(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        let got = fs::read_to_string(out.join("parts").join(&file)).unwrap_or_else(|e| panic!("{file}: {e}"));
        for (n, (got, want)) in got.lines().zip(want.lines()).enumerate() {
            assert_eq!(got, want, "{file}, line {}", n + 1);
        }
        assert_eq!(got.len(), want.len(), "{file}");
    }
}
