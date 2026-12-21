//! One window for one folder of notes: two would write over each other's draft, and only one of them can have the plotter.
//! Started again, the program shows the window that is open, hands it the file it was given, and ends.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use iced::Subscription;
use iced::futures::Stream;
use iced::futures::stream::unfold;
use serde_json::{Value, json};

/// Held for as long as the window lives; the system gives it back however the program ends.
const LOCK: &str = "window.lock";
/// What a program started later asks of the window.
const ASKED: &str = "window.json";
/// The window looks so often whether it is asked for.
const LOOK_EVERY: Duration = Duration::from_millis(400);
/// On a slow computer the first window takes its time to open, and a closing one to lift the pen; one that does not
/// answer for so long hangs.
pub const PATIENCE: Duration = Duration::from_secs(15);

/// A single launch can request a file, the notebook, or just the window.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Request {
    pub open: Option<PathBuf>,
    pub notes: bool,
}

/// What became of the start.
#[derive(Debug)]
pub enum Start {
    /// This is the window; the file is to be kept.
    First(File),
    /// The window that was open took over.
    Handed,
}

fn timeout() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "VecScribe is already open but did not respond")
}

/// Becomes the window of `home`, or hands a request to the one there.
/// A second lock protects the mailbox until its owner sees the acknowledgement.
/// If the window hangs, never start another editor on the same draft.
pub fn begin(home: &Path, request: Request, patience: Duration) -> io::Result<Start> {
    std::fs::create_dir_all(home)?;
    let file = |name: &str| OpenOptions::new().create(true).truncate(false).write(true).open(home.join(name));
    let lock = file(LOCK)?;
    let sender = file("window.send.lock")?;
    let deadline = Instant::now() + patience;
    loop {
        match sender.try_lock() {
            Ok(()) => break,
            Err(TryLockError::Error(e)) => return Err(e),
            Err(TryLockError::WouldBlock) if Instant::now() >= deadline => return Err(timeout()),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    let asked = home.join(ASKED);
    let mut sent = false;
    loop {
        if sent && !asked.try_exists()? {
            return Ok(Start::Handed);
        }
        match lock.try_lock() {
            Ok(()) => {
                let _ = std::fs::remove_file(asked);
                return Ok(Start::First(lock));
            }
            Err(TryLockError::Error(e)) => return Err(e),
            Err(TryLockError::WouldBlock) => {}
        }
        if Instant::now() >= deadline {
            if sent {
                let _ = std::fs::remove_file(asked);
            }
            return Err(timeout());
        }
        if !sent {
            ask(home, &request)?;
            sent = true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whole or not at all: the window may look at any moment.
fn ask(home: &Path, request: &Request) -> io::Result<()> {
    let open = request.open.as_deref().map(|path| std::path::absolute(path).unwrap_or_else(|_| path.to_owned()));
    let mine = home.join(format!("{ASKED}.{}", std::process::id()));
    std::fs::write(&mine, json!({ "open": open.map(|p| p.to_string_lossy().into_owned()), "notes": request.notes }).to_string())?;
    std::fs::rename(&mine, home.join(ASKED)).inspect_err(|_| {
        let _ = std::fs::remove_file(&mine);
    })
}

/// What another program asks for, once: to be shown, perhaps with a file.
fn answer(home: &Path) -> Option<Request> {
    let path = home.join(ASKED);
    let said = std::fs::read_to_string(&path).ok()?;
    std::fs::remove_file(&path).ok()?;
    let said: Value = serde_json::from_str(&said).unwrap_or_default();
    Some(Request { open: said["open"].as_str().map(PathBuf::from), notes: said["notes"].as_bool().unwrap_or_default() })
}

/// Tells the window when it is asked for.
pub fn asked(home: &Path) -> Subscription<Request> {
    Subscription::run_with(home.to_owned(), |home| requests(home.clone()))
}

fn requests(home: PathBuf) -> impl Stream<Item = Request> {
    unfold(home, async |home| {
        loop {
            smol::Timer::after(LOOK_EVERY).await;
            if let Some(open) = answer(&home) {
                return Some((open, home));
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_start_hands_its_file_to_the_window_that_is_open() {
        let home = std::env::temp_dir().join(format!("vecscribe-single-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let Start::First(window) = begin(&home, Request::default(), PATIENCE).unwrap() else { panic!("nobody was there") };
        assert_eq!(answer(&home), None);

        let (there, file) = (home.clone(), home.join("лекция 1.md"));
        let second = std::thread::spawn(move || begin(&there, Request { open: Some(file), notes: true }, PATIENCE).unwrap());
        let deadline = Instant::now() + PATIENCE;
        let asked = loop {
            if let Some(asked) = answer(&home) {
                break asked;
            }
            assert!(Instant::now() < deadline, "it did not ask");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(asked, Request { open: Some(home.join("лекция 1.md")), notes: true });
        assert!(matches!(second.join(), Ok(Start::Handed)));

        // A slow window still owns its draft.
        assert_eq!(begin(&home, Request::default(), Duration::from_millis(200)).unwrap_err().kind(), io::ErrorKind::TimedOut);
        assert_eq!(answer(&home), None, "nothing is left for later");

        drop(window);
        assert!(matches!(begin(&home, Request::default(), PATIENCE).unwrap(), Start::First(_)));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn simultaneous_launches_do_not_replace_one_another() {
        let home = std::env::temp_dir().join(format!("vecscribe-race-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let Start::First(window) = begin(&home, Request::default(), PATIENCE).unwrap() else {
            panic!("expected the main window")
        };
        let senders: Vec<_> = (0..3)
            .map(|n| {
                let there = home.clone();
                std::thread::spawn(move || {
                    begin(&there, Request { open: Some(there.join(format!("note-{n}.txt"))), notes: false }, PATIENCE).unwrap()
                })
            })
            .collect();
        let mut received = Vec::new();
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline && senders.iter().any(|s| !s.is_finished()) {
            std::thread::sleep(Duration::from_millis(150));
            if let Some(Request { open: Some(path), .. }) = answer(&home) {
                received.push(path);
            }
        }
        received.sort();
        for sender in senders {
            assert!(matches!(sender.join(), Ok(Start::Handed)));
        }
        drop(window);
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(received, (0..3).map(|n| home.join(format!("note-{n}.txt"))).collect::<Vec<_>>());
    }
}
