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
/// Held by the one that asks.
const SENDING: &str = "window.send.lock";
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
    /// There is a window and it does not answer: another editor on the same draft would spoil it.
    Unanswered,
    /// There is a window, and nothing could be written for it to read.
    Unasked(io::Error),
}

/// Becomes the window of `home`, or hands a request to the one there.
/// A second lock protects the mailbox until its owner sees the acknowledgement.
///
/// # Errors
///
/// Only when nobody can tell whether there is a window: the folder cannot be written to, or its disk knows no locks.
/// A window that is known to be there is never an error.
pub fn begin(home: &Path, request: Request, patience: Duration) -> io::Result<Start> {
    std::fs::create_dir_all(home)?;
    let file = |name: &str| OpenOptions::new().create(true).truncate(false).write(true).open(home.join(name));
    let lock = file(LOCK)?;
    let asked = home.join(ASKED);
    let deadline = Instant::now() + patience;
    // held while the request lies there, so that programs started together do not replace each other's
    let mut turn: Option<File> = None;
    let mut sent = false;
    let mut hindered = None;
    loop {
        if sent && asked.try_exists().is_ok_and(|there| !there) {
            return Ok(Start::Handed);
        }
        match lock.try_lock() {
            Ok(()) => {
                // what lies there is of a program that ended before it was answered, unless one is asking just now
                let turn = turn.or_else(|| file(SENDING).ok().filter(|f| f.try_lock().is_ok()));
                if turn.is_some() {
                    let _ = std::fs::remove_file(asked);
                }
                return Ok(Start::First(lock));
            }
            Err(TryLockError::Error(e)) => return Err(e),
            Err(TryLockError::WouldBlock) => {}
        }
        if Instant::now() >= deadline {
            if sent {
                let _ = std::fs::remove_file(asked);
            }
            return Ok(hindered.map_or(Start::Unanswered, Start::Unasked));
        }
        if turn.is_none() {
            match file(SENDING).map(|f| f.try_lock().map(|()| f)) {
                Ok(Ok(f)) => turn = Some(f),
                Ok(Err(TryLockError::WouldBlock)) => {}
                Ok(Err(TryLockError::Error(e))) | Err(e) => hindered = Some(e),
            }
        }
        if turn.is_some() && !sent {
            // a full disk may have room again in a moment
            hindered = ask(home, &request).err();
            sent = hindered.is_none();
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
        assert!(matches!(begin(&home, Request::default(), Duration::from_millis(200)), Ok(Start::Unanswered)));
        assert_eq!(answer(&home), None, "nothing is left for later");

        drop(window);
        ask(&home, &Request { open: Some(home.join("of yesterday.md")), notes: false }).unwrap();
        assert!(matches!(begin(&home, Request::default(), PATIENCE).unwrap(), Start::First(_)));
        assert_eq!(answer(&home), None, "a request nobody waits for is not carried out");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_window_that_cannot_be_written_to_is_still_the_only_one() {
        let home = std::env::temp_dir().join(format!("vecscribe-unasked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let Start::First(window) = begin(&home, Request::default(), PATIENCE).unwrap() else { panic!("nobody was there") };
        // folders in place of the files it is asked through
        for name in [SENDING, ASKED] {
            let _ = std::fs::remove_file(home.join(name));
            std::fs::create_dir(home.join(name)).unwrap();
            assert!(matches!(begin(&home, Request::default(), Duration::from_millis(200)), Ok(Start::Unasked(_))), "{name}");
            std::fs::remove_dir(home.join(name)).unwrap();
        }
        drop(window);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_folder_that_cannot_be_locked_is_told_apart_from_a_window_that_hangs() {
        let home = std::env::temp_dir().join(format!("vecscribe-nowhere-{}", std::process::id()));
        std::fs::write(&home, "a file, not a folder").unwrap();
        assert!(begin(&home, Request::default(), PATIENCE).is_err());
        std::fs::remove_file(&home).unwrap();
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
