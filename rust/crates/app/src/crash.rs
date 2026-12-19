//! What is left of an error of the program itself, for the person to tell of at the next start if they like.
//!
//! Only the place in the code is kept, and the words that stand in the code there. An error can quote what it was
//! working on, a piece of somebody's text: such words are left out.

use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use serde_json::{Value, json};

use crate::update::VERSION;

/// An error the program ran into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crash {
    pub version: String,
    /// File, line and column.
    pub place: String,
    /// The words of the code; empty when they were put together while it ran.
    pub words: String,
}

fn file(home: &Path) -> PathBuf {
    home.join("crash.json")
}

/// From now on the first error is written down in `home`; it is said on the console as before.
pub fn watch(home: &Path) {
    static WRITTEN: AtomicBool = AtomicBool::new(false);
    let path = file(home);
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        // what follows the first is most often its consequence
        if !WRITTEN.swap(true, Ordering::Relaxed) {
            let _ = write(&path, &of(info));
        }
        usual(info);
    }));
}

fn of(info: &PanicHookInfo<'_>) -> Crash {
    let place = info.location().map(|l| format!("{}:{}:{}", in_the_code(l.file()), l.line(), l.column()));
    // words with something put into them are a `String`, those that stand in the code a `&str`
    let words = info.payload().downcast_ref::<&'static str>().copied().unwrap_or_default();
    Crash { version: VERSION.to_owned(), place: place.unwrap_or_default(), words: words.to_owned() }
}

/// A file of the code without the folders of the computer it was built on.
fn in_the_code(file: &str) -> String {
    let file = file.replace('\\', "/");
    for mark in ["/registry/src/", "/rustc/"] {
        if let Some((_, rest)) = file.split_once(mark) {
            // after the name of the registry, or the number of the compiler
            return rest.split_once('/').map_or(rest, |(_, rest)| rest).to_owned();
        }
    }
    match file.rfind("/crates/") {
        Some(at) => file[at + 1..].to_owned(),
        // `crates/...` as cargo gives it, or something unknown, of which the name is enough
        None if file.starts_with("crates/") => file,
        None => file.rsplit('/').next().unwrap_or_default().to_owned(),
    }
}

fn write(path: &Path, crash: &Crash) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let said = json!({"version": crash.version, "place": crash.place, "words": crash.words});
    std::fs::write(path, said.to_string())
}

/// The error of an earlier start, if there was one that nobody has looked at.
pub fn last(home: &Path) -> Option<Crash> {
    let said: Value = serde_json::from_slice(&std::fs::read(file(home)).ok()?).ok()?;
    let word = |key: &str| said.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
    Some(Crash { version: word("version"), place: word("place"), words: word("words") }).filter(|c| !c.place.is_empty())
}

/// It was told of or put aside.
pub fn forget(home: &Path) {
    let _ = std::fs::remove_file(file(home));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_told_without_the_folders_of_the_computer() {
        for (file, told) in [
            ("crates/app/src/work.rs", "crates/app/src/work.rs"),
            ("/Users/someone/VecScribe/crates/app/src/work.rs", "crates/app/src/work.rs"),
            (r"C:\Users\someone\VecScribe\crates\app\src\work.rs", "crates/app/src/work.rs"),
            (
                "/Users/someone/.cargo/registry/src/index.crates.io-1949cf8c/iced_core-0.14.0/src/a.rs",
                "iced_core-0.14.0/src/a.rs",
            ),
            ("cargo/registry/src/index.crates.io-1949cf8c/png-0.18.0/src/a.rs", "png-0.18.0/src/a.rs"),
            ("/rustc/0123abcd/library/core/src/str/mod.rs", "library/core/src/str/mod.rs"),
            ("/home/someone/secret/a.rs", "a.rs"),
        ] {
            assert_eq!(in_the_code(file), told);
        }
    }

    #[test]
    #[ignore = "falls on purpose, for the test below"]
    fn falls() {
        watch(Path::new(&std::env::var_os("VECSCRIBE_FALLS_IN").expect("started by the test below")));
        // the first error is the one to know, also when it is of another thread
        let _ = std::thread::spawn(|| panic!("the first")).join();
        panic!("the second");
    }

    #[test]
    fn a_program_that_falls_leaves_word_of_it() {
        let home = std::env::temp_dir().join(format!("vecscribe-falls-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let fallen = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--ignored", "--exact", "crash::tests::falls"])
            .env("VECSCRIBE_FALLS_IN", &home)
            .output()
            .expect("started");
        assert!(!fallen.status.success());
        let said = last(&home).expect("a word of it");
        assert_eq!((said.version.as_str(), said.words.as_str()), (VERSION, "the first"));
        assert!(said.place.starts_with("crates/app/src/crash.rs:"), "{}", said.place);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_error_is_kept_without_what_it_quotes() {
        let home = std::env::temp_dir().join(format!("vecscribe-crash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(last(&home), None);
        let caught = |work: fn()| {
            let seen = std::sync::Arc::new(std::sync::Mutex::new(None));
            let keep = std::sync::Arc::clone(&seen);
            let usual = std::panic::take_hook();
            let here = std::thread::current().id();
            std::panic::set_hook(Box::new(move |info| {
                if std::thread::current().id() == here {
                    *keep.lock().expect("no other error") = Some(of(info));
                }
            }));
            assert!(std::panic::catch_unwind(work).is_err());
            std::panic::set_hook(usual);
            seen.lock().expect("no other error").take().expect("seen")
        };
        let plain = caught(|| panic!("the words of the code"));
        assert_eq!(plain.words, "the words of the code");
        assert!(plain.place.starts_with("crates/app/src/crash.rs:"), "{}", plain.place);
        let quoting = caught(|| {
            let text = std::hint::black_box(String::from("Дорогой дневник"));
            let _ = &text[..1];
        });
        assert_eq!(quoting.words, "");
        write(&file(&home), &quoting).expect("written");
        assert!(!std::fs::read_to_string(file(&home)).expect("a file").contains("дневник"));
        assert_eq!(last(&home), Some(quoting));
        forget(&home);
        assert_eq!(last(&home), None);
        let _ = std::fs::remove_dir_all(&home);
    }
}
