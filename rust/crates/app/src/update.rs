//! The version check of `update.py`: GitHub is asked now and then whether a newer release is out, and the window
//! says so with a link to its page. Nothing is downloaded or installed by the program itself.
//!
//! The request goes through the system's `curl` (macOS, Windows 10 and later, and Linux have one), so that no
//! TLS library is built into the program; its own settings file is not read.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// The version of this program, as `vecscribe --version` says it.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// By number: it survives another renaming of the repository.
const FEED: &str = "https://api.github.com/repositories/1477244313/releases/latest";
/// Where the releases are when GitHub has not said yet.
pub const RELEASES: &str = "https://github.com/xinitkey/VecScribe/releases";
const PAGES: &str = "https://github.com/xinitkey/";
/// The letter box of the project, as the policy names it.
pub const MAIL: &str = "thevecscribe@gmail.com";
/// Where a problem is told of in public.
const NEW_ISSUE: &str = "https://github.com/xinitkey/VecScribe/issues/new";
const MAX_FEED: usize = 1024 * 1024;
const TIMEOUT_SECS: u32 = 30;
/// How often a check is made by itself, and again after GitHub could not be reached.
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
pub const RETRY_AFTER: Duration = Duration::from_secs(15 * 60);

/// The latest release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// Its page on GitHub, with what is new and the files to download.
    pub page: String,
}

/// Why there is no answer; `code` is the one the page translates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckError {
    /// `update_offline` or `update_failed`.
    pub code: &'static str,
    /// In English.
    pub message: String,
}

impl CheckError {
    fn offline(message: String) -> Self {
        Self { code: "update_offline", message }
    }
}

/// `1.2.3` or `v1.2.3`, each number at most six digits.
pub fn parse_version(text: &str) -> Option<[u32; 3]> {
    let text = text.trim();
    let text = text.strip_prefix('v').unwrap_or(text);
    let mut numbers = [0; 3];
    let mut parts = text.split('.');
    for n in &mut numbers {
        let part = parts.next()?;
        if part.is_empty() || part.len() > 6 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(numbers)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse_version(candidate), parse_version(current)), (Some(a), Some(b)) if a > b)
}

/// A page of the project's releases, and nothing a browser or a shell could take another way.
fn is_release_page(page: &str) -> bool {
    let Some(rest) = page.strip_prefix(PAGES) else { return false };
    let Some((repository, _)) = rest.split_once("/releases/") else { return false };
    let name = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-');
    !repository.is_empty()
        && repository.bytes().all(name)
        && page.bytes().all(|b| b.is_ascii_alphanumeric() || b"/:._-~%+".contains(&b))
}

/// # Errors
///
/// `update_failed` when the answer is not a release of the project.
pub fn parse_release(data: &Value) -> Result<Release, CheckError> {
    let unexpected =
        |what: &str| CheckError { code: "update_failed", message: format!("GitHub sent something unexpected: {what}") };
    let tag = data.get("tag_name").and_then(Value::as_str).ok_or_else(|| unexpected("no tag_name"))?;
    let page = data.get("html_url").and_then(Value::as_str).ok_or_else(|| unexpected("no html_url"))?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    if parse_version(version).is_none() {
        return Err(unexpected(&format!("the version {tag:?}")));
    }
    if !is_release_page(page) {
        return Err(unexpected(&format!("the page {page:?}")));
    }
    Ok(Release { version: version.to_owned(), page: page.to_owned() })
}

/// The latest release, as GitHub says it.
///
/// # Errors
///
/// `update_offline` when GitHub cannot be reached or its answer cannot be read, `update_failed` when it is not a
/// release.
pub fn fetch() -> Result<Release, CheckError> {
    let mut curl = Command::new(curl_program());
    curl.args([
        "-q", // the person's ~/.curlrc stays out of it; it must come first
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--max-redirs",
        "3",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "10",
        "--max-time",
        &TIMEOUT_SECS.to_string(),
        "--max-filesize",
        &MAX_FEED.to_string(),
        "--header",
        "User-Agent: VecScribe",
        "--header",
        "Accept: application/vnd.github+json",
        FEED,
    ])
    .stdin(Stdio::null());
    hide_window(&mut curl);
    let out = curl.output().map_err(|e| CheckError::offline(format!("cannot run curl: {e}")))?;
    if !out.status.success() {
        let said = String::from_utf8_lossy(&out.stderr);
        let said = said.trim();
        let tail = said.char_indices().rev().nth(299).map_or(said, |(i, _)| &said[i..]);
        return Err(CheckError::offline(format!("cannot reach GitHub: {tail}")));
    }
    if out.stdout.len() > MAX_FEED {
        return Err(CheckError::offline("the answer of GitHub is too long".to_owned()));
    }
    let data: Value =
        serde_json::from_slice(&out.stdout).map_err(|e| CheckError::offline(format!("cannot read the answer of GitHub: {e}")))?;
    parse_release(&data)
}

/// A program of Windows itself, not one of its name that happens to lie in the working folder.
pub fn of_windows(name: &str) -> PathBuf {
    let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    let program = system.join("System32").join(name);
    if program.is_file() { program } else { PathBuf::from(name) }
}

pub fn curl_program() -> PathBuf {
    if cfg!(windows) {
        return of_windows("curl.exe");
    }
    if cfg!(target_os = "macos") {
        return PathBuf::from("/usr/bin/curl");
    }
    PathBuf::from("curl")
}

/// No console window flashes up.
#[cfg(windows)]
pub fn hide_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// No console window flashes up: only Windows has them.
#[cfg(not(windows))]
pub fn hide_window(_command: &mut Command) {}

/// A release page opened in the person's browser.
///
/// # Errors
///
/// When the page is not one of the project's, or nothing opens it.
pub fn open_page(page: &str) -> Result<(), String> {
    if !is_release_page(page) && page != RELEASES {
        return Err(format!("not a page of the project: {page}"));
    }
    open_with_system(page.as_ref())
}

/// The ways a problem is told of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    /// To [`MAIL`].
    Letter,
    /// A public page, which needs an account.
    GitHub,
}

/// A new letter or the page where a problem is told of, opened in the person's own program. Nothing of the report is in
/// the address.
///
/// # Errors
///
/// When nothing opens it.
pub fn open_way(way: Way) -> Result<(), String> {
    match way {
        Way::Letter => open_with_system(format!("mailto:{MAIL}?subject=VecScribe%20{VERSION}").as_ref()),
        Way::GitHub => open_with_system(NEW_ISSUE.as_ref()),
    }
}

/// The licences of the program and of all that is in it, opened as a text file, which is written anew into `folder`.
///
/// # Errors
///
/// When the file cannot be written, or nothing opens it.
pub fn open_licences(folder: &Path) -> Result<(), String> {
    let file = folder.join("THIRD-PARTY-LICENSES.txt");
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&file, vecscribe_cli::LICENCES))
        .map_err(|e| format!("{}: {e}", file.display()))?;
    open_with_system(file.as_os_str())
}

/// Opens an address or a file with what the system has for it.
///
/// # Errors
///
/// When nothing could be started.
pub fn open_with_system(what: &OsStr) -> Result<(), String> {
    let mut command = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open")
    } else if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        Command::new(system.join("explorer.exe"))
    } else {
        Command::new("xdg-open")
    };
    command.arg(what).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    hide_window(&mut command);
    // explorer.exe reports 1 even when the page opens
    command.status().map(drop).map_err(|e| e.to_string())
}

/// What is known of the releases while the window is open, as `Updater` keeps it.
#[derive(Debug, Default)]
pub struct Checker {
    latest: Option<Release>,
    checked: Option<Instant>,
    unreachable: bool,
    checking: bool,
    /// The notice is put aside until the next start.
    hidden: bool,
}

impl Checker {
    /// A check made by itself is due: never one at a time, at most every few hours, and sooner again after
    /// GitHub could not be reached.
    pub fn due(&self, now: Instant) -> bool {
        let pause = if self.unreachable { RETRY_AFTER } else { CHECK_EVERY };
        !self.checking && self.checked.is_none_or(|at| now.duration_since(at) >= pause)
    }

    /// False when a check is already under way.
    pub fn begin(&mut self) -> bool {
        !std::mem::replace(&mut self.checking, true)
    }

    pub fn checking(&self) -> bool {
        self.checking
    }

    pub fn end(&mut self, answer: &Result<Release, CheckError>, now: Instant) {
        self.checking = false;
        self.checked = Some(now);
        self.unreachable = answer.is_err();
        if let Ok(release) = answer {
            self.latest = Some(release.clone());
        }
    }

    /// A release newer than this program.
    pub fn newer(&self) -> Option<&Release> {
        self.latest.as_ref().filter(|r| is_newer(&r.version, VERSION))
    }

    /// The notice at the top of the window.
    pub fn news(&self) -> Option<&Release> {
        self.newer().filter(|_| !self.hidden)
    }

    pub fn hide(&mut self) {
        self.hidden = true;
    }

    /// `newVersion`, `upToDate` or `neverChecked`, and the version for the first.
    pub fn said(&self) -> (&'static str, Option<&str>) {
        match (&self.latest, self.newer()) {
            (_, Some(r)) => ("newVersion", Some(r.version.as_str())),
            (Some(_), None) => ("upToDate", None),
            (None, None) => ("neverChecked", None),
        }
    }

    /// The page of the newest release known, or of all of them.
    pub fn page(&self) -> &str {
        self.latest.as_ref().map_or(RELEASES, |r| r.page.as_str())
    }
}

/// Takes away what the updates of the Python program leave beside this one, which they have put in its place: the old
/// program, which on Windows cannot be deleted while it runs, and the folder of the download.
pub fn tidy_in_background() {
    let Some(program) = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok()) else { return };
    std::thread::spawn(move || {
        // the old program may still be closing
        for _ in 0..30 {
            if tidy(&program) {
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// `tidy`: false when something is still in use.
fn tidy(program: &Path) -> bool {
    let (Some(folder), Some(name)) = (program.parent(), program.file_name().and_then(|n| n.to_str())) else { return true };
    let Ok(files) = std::fs::read_dir(folder) else { return true };
    let mut clean = true;
    for file in files.flatten() {
        let found = file.file_name().to_string_lossy().into_owned();
        // `VecScribe.exe.1765432100123456789.old`: the time of the update between
        let old = found
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('.')?.strip_suffix(".old"))
            .is_some_and(|time| !time.is_empty() && time.bytes().all(|b| b.is_ascii_digit()));
        let gone = if old {
            std::fs::remove_file(file.path())
        } else if found.starts_with(".vecscribe-update-") && file.file_type().is_ok_and(|t| t.is_dir()) {
            std::fs::remove_dir_all(file.path())
        } else {
            continue;
        };
        clean &= gone.is_ok();
    }
    clean
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_what_an_update_left_is_taken_away() {
        let folder = std::env::temp_dir().join(format!("vecscribe-tidy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join(".vecscribe-update-ab12")).expect("a folder");
        let kept = [
            "VecScribe.exe",
            "VecScribe.exe.old",
            "VecScribe.exe.copy.old",
            "Other.exe.123.old",
            "notes.old",
            "VecScribe.exe.12.txt",
        ];
        for name in kept.iter().copied().chain(["VecScribe.exe.1765432100123456789.old", ".vecscribe-update-ab12/new"]) {
            std::fs::write(folder.join(name), name).expect("a file");
        }
        assert!(tidy(&folder.join("VecScribe.exe")));
        let mut left: Vec<String> = std::fs::read_dir(&folder)
            .expect("the folder")
            .flatten()
            .map(|f| f.file_name().into_string().expect("a name"))
            .collect();
        left.sort();
        let mut kept = kept.map(str::to_owned);
        kept.sort();
        assert_eq!(left, kept);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn versions_are_three_numbers_compared_as_numbers() {
        assert_eq!(parse_version("0.3.12"), Some([0, 3, 12]));
        assert_eq!(parse_version(" v1.2.3 "), Some([1, 2, 3]));
        for wrong in ["", "1.2", "1.2.3.4", "1.2.x", "1..3", "1.2.3-rc1", "1234567.0.0", "+1.2.3", "v", "V1.2.3"] {
            assert_eq!(parse_version(wrong), None, "{wrong}");
        }
        assert!(is_newer("0.3.10", "0.3.9"));
        assert!(is_newer("v1.0.0", "0.99.99"));
        assert!(!is_newer("0.3.12", "0.3.12"));
        assert!(!is_newer("0.3.11", "0.3.12"));
        assert!(!is_newer("nonsense", "0.3.12"));
        assert!(!is_newer("0.3.13", "dev"));
        assert!(parse_version(VERSION).is_some(), "the program's own version is one");
    }

    #[test]
    fn a_release_is_taken_only_from_the_project_s_own_pages() {
        let page = "https://github.com/xinitkey/VecScribe/releases/tag/v0.4.0";
        let release = parse_release(&json!({"tag_name": "v0.4.0", "html_url": page, "assets": []})).expect("a release");
        assert_eq!(release, Release { version: "0.4.0".to_owned(), page: page.to_owned() });
        // renamed, the repository is still the project's
        assert!(
            parse_release(
                &json!({"tag_name": "0.4.0", "html_url": "https://github.com/xinitkey/Plot.Scribe-2/releases/tag/0.4.0"})
            )
            .is_ok()
        );
        for (tag, page) in [
            ("v0.4.0", "https://github.com/someone/VecScribe/releases/tag/v0.4.0"),
            ("v0.4.0", "http://github.com/xinitkey/VecScribe/releases/tag/v0.4.0"),
            ("v0.4.0", "https://github.com/xinitkey/releases/"),
            ("v0.4.0", "https://github.com/xinitkey/VecScribe/releases/tag/v0.4.0\" & calc"),
            ("v0.4.0", "https://github.com/xinitkey/Vec Scribe/releases/tag/v0.4.0"),
            ("v0.4.0", "https://github.com/xinitkey/VecScribe/tags/v0.4.0"),
            ("nightly", "https://github.com/xinitkey/VecScribe/releases/tag/nightly"),
        ] {
            let refused = parse_release(&json!({"tag_name": tag, "html_url": page})).expect_err(page);
            assert_eq!(refused.code, "update_failed");
        }
        assert!(parse_release(&json!({"message": "Not Found"})).is_err());
        assert!(parse_release(&json!({"tag_name": 4, "html_url": page})).is_err());
        assert!(open_page("https://example.com/").is_err(), "nothing else is opened");
    }

    #[test]
    fn checks_are_spaced_and_a_newer_release_is_told_until_it_is_put_aside() {
        let start = Instant::now();
        let mut c = Checker::default();
        assert_eq!(c.said(), ("neverChecked", None));
        assert!(c.due(start) && c.begin());
        assert!(!c.begin() && !c.due(start), "one at a time");
        c.end(&Err(CheckError::offline("no network".to_owned())), start);
        assert!(!c.due(start + RETRY_AFTER - Duration::from_secs(1)));
        assert!(c.due(start + RETRY_AFTER), "sooner again after GitHub was not reached");
        assert_eq!(c.page(), RELEASES);
        let same =
            Release { version: VERSION.to_owned(), page: "https://github.com/xinitkey/VecScribe/releases/tag/v1".to_owned() };
        assert!(c.begin());
        c.end(&Ok(same), start);
        assert_eq!((c.said(), c.news()), (("upToDate", None), None));
        assert!(!c.due(start + RETRY_AFTER) && c.due(start + CHECK_EVERY));
        let [major, minor, patch] = parse_version(VERSION).expect("a version");
        let next = format!("{major}.{minor}.{}", patch + 1);
        let page = format!("https://github.com/xinitkey/VecScribe/releases/tag/v{next}");
        c.end(&Ok(Release { version: next.clone(), page: page.clone() }), start);
        assert_eq!(c.said(), ("newVersion", Some(next.as_str())));
        assert_eq!((c.news().map(|r| r.page.as_str()), c.page()), (Some(page.as_str()), page.as_str()));
        // a failed check later forgets nothing
        c.end(&Err(CheckError::offline("no network".to_owned())), start);
        assert!(c.newer().is_some());
        c.hide();
        assert!(c.news().is_none() && c.newer().is_some(), "put aside, it is still in the settings");
    }

    /// Asks GitHub itself: `cargo test -p vecscribe-app -- --ignored github`.
    #[test]
    #[ignore = "asks GitHub over the network"]
    fn github_answers_with_the_latest_release() {
        let release = fetch().expect("an answer");
        assert!(parse_version(&release.version).is_some() && is_release_page(&release.page), "{release:?}");
        eprintln!("latest: {release:?}");
    }
}
