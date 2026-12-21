//! A sheet done for somebody who walked away (`web/notify.js`): a soft chime, and a notice of the system when the window
//! is not in front. The system's own helpers do both; where there is none, nothing happens, as a page stays silent
//! where the browser cannot.

use std::process::{Command, Stdio};

use vecscribe_device::system;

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

/// Words in a box of the system, waited for: the program has no window to say them in. Without a box they go to the
/// terminal.
pub fn alert(words: &str) {
    let mut boxes = if cfg!(target_os = "macos") {
        let script = ["on run argv", "activate", "display alert \"VecScribe\" message (item 1 of argv)", "end run"];
        let mut osascript = Command::new("/usr/bin/osascript");
        osascript.args(script.iter().flat_map(|line| ["-e", line])).arg(words);
        vec![osascript]
    } else if cfg!(windows) {
        vec![system::powershell(&format!(
            "Add-Type -AssemblyName System.Windows.Forms\n\
             $owner = New-Object System.Windows.Forms.Form\n\
             $owner.TopMost = $true\n\
             [void][System.Windows.Forms.MessageBox]::Show($owner, {}, 'VecScribe')\n",
            system::quoted(words)
        ))]
    } else {
        let (mut zenity, mut kdialog) = (Command::new("zenity"), Command::new("kdialog"));
        zenity.args(["--info", "--no-markup", "--title=VecScribe", &format!("--text={words}")]);
        kdialog.args(["--title", "VecScribe", "--msgbox", words]);
        vec![zenity, kdialog]
    };
    let shown = boxes.iter_mut().any(|shown| {
        // a box that was closed in some way was seen; only a missing helper was not
        shown.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok()
    });
    if !shown {
        eprintln!("{words}");
    }
}
