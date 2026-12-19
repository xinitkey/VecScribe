//! The computer does not fall asleep by itself while a sheet is written: the plotter would stop (`keep_awake` of
//! `bridge.py`).
//!
//! A closed lid and the Sleep button still win, and where the system offers nothing for this the drawing goes on
//! without it. A helper program holds it: on a Mac `caffeinate`, on Linux `systemd-inhibit`, on Windows a Windows
//! PowerShell that asks `SetThreadExecutionState` for its own thread (the program itself makes no calls into the
//! system); each ends with this program at the latest.

use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Held while a job runs, in its thread.
#[derive(Debug)]
pub struct KeepAwake {
    helper: Option<Child>,
}

impl KeepAwake {
    /// From now until it is dropped.
    #[must_use]
    pub fn begin() -> Self {
        let me = std::process::id().to_string();
        let command: Option<Vec<&str>> = if cfg!(target_os = "macos") {
            Some(vec!["/usr/bin/caffeinate", "-i", "-w", &me])
        } else if cfg!(target_os = "linux") {
            Some(vec![
                "systemd-inhibit",
                "--what=sleep:idle",
                "--who=VecScribe",
                "--why=The plotter is writing",
                "tail",
                "--pid",
                &me,
                "-f",
                "/dev/null",
            ])
        } else {
            None
        };
        if cfg!(windows) {
            return Self { helper: windows(&me) };
        }
        Self { helper: command.and_then(|c| spawn(&c)) }
    }

    /// Whether something holds the computer awake.
    #[must_use]
    pub fn holding(&self) -> bool {
        self.helper.is_some()
    }
}

#[cfg(unix)]
fn spawn(command: &[&str]) -> Option<Child> {
    use std::os::unix::process::CommandExt;
    let (program, args) = command.split_first()?;
    // a group of its own: it and what it starts end together, and a Ctrl+C in a terminal is not for it
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()
}

#[cfg(not(unix))]
fn spawn(_command: &[&str]) -> Option<Child> {
    None
}

/// `ES_CONTINUOUS | ES_SYSTEM_REQUIRED` held by a PowerShell that waits for this program to end.
fn windows(me: &str) -> Option<Child> {
    let script = format!(
        "$k = Add-Type -Name Awake -Namespace VecScribe -PassThru -MemberDefinition \
         '[DllImport(\"kernel32.dll\")] public static extern uint SetThreadExecutionState(uint f);'\n\
         [void]$k::SetThreadExecutionState([uint32]2147483649)\n\
         Wait-Process -Id {me}\n"
    );
    crate::system::powershell(&script).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        let Some(mut helper) = self.helper.take() else { return };
        // the whole group, as `os.killpg`: `systemd-inhibit` leaves its `tail` behind otherwise; Windows has no
        // groups and no `kill`, and its PowerShell starts nothing
        let group = format!("-{}", helper.id());
        let ended = cfg!(unix)
            && Command::new("kill")
                .args(["-TERM", "--", &group])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
        if !ended {
            let _ = helper.kill();
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while matches!(helper.try_wait(), Ok(None)) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Only macOS can be watched holding the computer awake without a person: `caffeinate` is always there.
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn the_helper_runs_while_held_and_ends_with_it() {
        let alive = |pid: u32| {
            Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
        };
        let awake = KeepAwake::begin();
        assert!(awake.holding());
        let pid = awake.helper.as_ref().expect("a helper").id();
        assert!(alive(pid));
        drop(awake);
        assert!(!alive(pid), "caffeinate ended");
    }
}
