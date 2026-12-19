//! A sheet done for somebody who walked away (`web/notify.js`): a soft chime, and a notice of the system when the window
//! is not in front. The system's own helpers do both; where there is none, nothing happens, as a page stays silent
//! where the browser cannot.

use std::process::{Command, Stdio};

/// Runs a helper of the system without waiting for it; one that is missing or fails is no error.
fn run(program: &str, args: &[&str]) {
    let spawned = Command::new(program).args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    if let Ok(mut child) = spawned {
        std::thread::spawn(move || child.wait());
    }
}

/// Two soft notes on the page; a sound of the system here.
pub fn chime() {
    if cfg!(target_os = "macos") {
        run("/usr/bin/afplay", &["/System/Library/Sounds/Glass.aiff"]);
    } else if cfg!(target_os = "linux") {
        run("canberra-gtk-play", &["--id", "complete"]);
    }
}

/// A notice of the system with these words.
pub fn notice(words: &str) {
    if cfg!(target_os = "macos") {
        // the words go in as an argument, so that nothing in them is read as a script
        let script = ["on run argv", "display notification (item 1 of argv) with title \"VecScribe\"", "end run"];
        run("/usr/bin/osascript", &["-e", script[0], "-e", script[1], "-e", script[2], words]);
    } else if cfg!(target_os = "linux") {
        run("notify-send", &["--app-name=VecScribe", "VecScribe", words]);
    }
}
