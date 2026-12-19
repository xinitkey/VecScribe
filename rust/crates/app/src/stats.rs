//! Voluntary statistics: how many sheets are written and from what, on which systems and in which languages.
//!
//! Without an address given when the program is built nothing is counted, sent or asked about. With one, nothing is
//! either until the person allows it. What is sent is in [`Usage::next`] and nowhere else; the policy in
//! `packaging/legal` describes it, and a change of it needs a new [`crate::legal::STATS`].

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value, json};

use crate::notebook::date_of;
use crate::system::{Place, place};
use crate::update::{VERSION, curl_program, hide_window};

/// Where the statistics go and who answers for them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Address {
    pub url: &'static str,
    /// As the policy names them: in Russian and in English.
    pub operator: (&'static str, &'static str),
}

/// The address the program was built with; `build.rs` sees that all parts are there.
pub const BUILT_IN: Option<Address> = match (
    option_env!("VECSCRIBE_STATS_URL"),
    option_env!("VECSCRIBE_STATS_OPERATOR_RU"),
    option_env!("VECSCRIBE_STATS_OPERATOR_EN"),
) {
    (Some(url), Some(ru), Some(en)) if !url.is_empty() && !ru.is_empty() && !en.is_empty() => {
        Some(Address { url, operator: (ru, en) })
    }
    _ => None,
};

/// What a sheet is written from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    Text,
    Document,
    Photo,
    Drawing,
}

impl From {
    fn name(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Document => "document",
            Self::Photo => "photo",
            Self::Drawing => "drawing",
        }
    }
}

/// The day, counted from 1970-01-01, the same one all over the world.
pub fn today() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs() / 86_400).unwrap_or(0))
}

fn month_of(day: i64) -> String {
    let (year, month, _) = date_of(day);
    format!("{year}-{month:02}")
}

/// A count is not lost between the reading and the writing of another.
fn one_at_a_time() -> MutexGuard<'static, ()> {
    static WRITING: Mutex<()> = Mutex::new(());
    WRITING.lock().expect("nothing that holds it panics")
}

/// What was counted and not sent yet, in `usage.json`.
#[derive(Debug, Clone)]
pub struct Usage {
    path: PathBuf,
}

impl Usage {
    pub fn new(home: &Path) -> Self {
        Self { path: home.join("usage.json") }
    }

    fn read(&self) -> Map<String, Value> {
        let read = std::fs::read(&self.path).ok().and_then(|data| serde_json::from_slice(&data).ok());
        match read {
            Some(Value::Object(kept)) => kept,
            _ => Map::new(),
        }
    }

    /// A count lost is no harm, so nobody is told when it cannot be written.
    fn write(&self, kept: Map<String, Value>) {
        let _ = std::fs::write(&self.path, Value::Object(kept).to_string());
    }

    fn sheets(kept: &Map<String, Value>) -> Map<String, Value> {
        kept.get("sheets").and_then(Value::as_object).cloned().unwrap_or_default()
    }

    /// A sheet was written to its end.
    pub fn count(&self, from: From) {
        let _writing = one_at_a_time();
        let mut kept = self.read();
        let mut sheets = Self::sheets(&kept);
        let so_far = sheets.get(from.name()).and_then(Value::as_u64).unwrap_or(0);
        sheets.insert(from.name().to_owned(), so_far.saturating_add(1).into());
        kept.insert("sheets".to_owned(), sheets.into());
        self.write(kept);
    }

    /// The person has changed their mind.
    pub fn forget(&self) {
        let _ = std::fs::remove_file(&self.path);
    }

    /// Whether nothing was sent on this day yet.
    fn due(&self, day: i64) -> bool {
        self.read().get("day").and_then(Value::as_i64) != Some(day)
    }

    /// All that is sent, word for word.
    pub fn next(&self, day: i64, place: &Place) -> Value {
        let kept = self.read();
        json!({
            "app": "vecscribe",
            "v": 1,
            "version": VERSION,
            "os": std::env::consts::OS,
            "arch": std::env::consts::ARCH,
            "language": place.language,
            "country": place.country,
            "month": kept.get("month").and_then(Value::as_str) != Some(&month_of(day)),
            "sheets": Self::sheets(&kept),
        })
    }

    /// `report` has arrived: what was counted since stays for the next.
    fn sent(&self, day: i64, report: &Value) {
        let _writing = one_at_a_time();
        let mut kept = self.read();
        let mut sheets = Self::sheets(&kept);
        for (from, n) in &mut sheets {
            let told = report["sheets"].get(from).and_then(Value::as_u64).unwrap_or(0);
            *n = n.as_u64().unwrap_or(0).saturating_sub(told).into();
        }
        sheets.retain(|_, n| n.as_u64() != Some(0));
        kept.insert("sheets".to_owned(), sheets.into());
        kept.insert("day".to_owned(), day.into());
        kept.insert("month".to_owned(), month_of(day).into());
        self.write(kept);
    }

    /// Sends what is due while it is `allowed`; false when nothing was, or it did not arrive. It is tried again at the
    /// next start then.
    pub fn send(&self, url: &str, day: i64, allowed: impl Fn() -> bool) -> bool {
        if !allowed() || !self.due(day) {
            return false;
        }
        let report = self.next(day, &place());
        let arrived = post(url, &report.to_string());
        // they may have changed their mind meanwhile, and then nothing is kept
        if arrived && allowed() {
            self.sent(day, &report);
        }
        arrived
    }
}

/// A POST by the system's `curl`, without redirects: it goes where the policy says and nowhere else.
fn post(url: &str, body: &str) -> bool {
    let mut curl = Command::new(curl_program());
    curl.args(["-q", "--silent", "--fail", "--max-redirs", "0"])
        // plain http only to this very computer, to try it out
        .args(["--proto", if url.starts_with("http://127.0.0.1:") { "=http" } else { "=https" }])
        .args(["--connect-timeout", "10", "--max-time", "20", "--max-filesize", "65536"])
        .args(["--header", "User-Agent: VecScribe", "--header", "Content-Type: application/json"])
        .args(["--data-binary", "@-", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_window(&mut curl);
    let Ok(mut child) = curl.spawn() else { return false };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(body.as_bytes());
    }
    child.wait().is_ok_and(|done| done.success())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Read as _};

    fn usage(name: &str) -> (Usage, PathBuf) {
        let home = std::env::temp_dir().join(format!("vecscribe-stats-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a folder");
        (Usage::new(&home), home)
    }

    /// What the policy says is sent: nothing may be added here without a new edition of it.
    #[test]
    fn only_what_the_policy_names_is_sent() {
        let (usage, home) = usage("policy");
        usage.count(From::Text);
        let report = usage.next(20_000, &Place { language: Some("ru".to_owned()), country: None });
        let mut names: Vec<&str> = report.as_object().expect("an object").keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["app", "arch", "country", "language", "month", "os", "sheets", "v", "version"]);
        assert_eq!(report["sheets"], json!({"text": 1}));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_day_is_told_once_and_what_comes_after_stays() {
        let (usage, home) = usage("days");
        assert!(usage.due(20_000));
        usage.count(From::Text);
        usage.count(From::Text);
        usage.count(From::Photo);
        let report = usage.next(20_000, &Place::default());
        assert_eq!((&report["month"], &report["sheets"]), (&json!(true), &json!({"text": 2, "photo": 1})));
        // one more is written while the report is on its way
        usage.count(From::Text);
        usage.sent(20_000, &report);
        assert!(!usage.due(20_000) && usage.due(20_001));
        let report = usage.next(20_001, &Place::default());
        assert_eq!((&report["month"], &report["sheets"]), (&json!(false), &json!({"text": 1})));
        assert_eq!(usage.next(20_040, &Place::default())["month"], json!(true), "another month");
        usage.forget();
        assert!(!home.join("usage.json").exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// `VECSCRIBE_STATS_TRY=http://127.0.0.1:8787/v1` with `server/vecscribe_stats.py serve` running.
    #[test]
    #[ignore = "needs the server of `server/`"]
    fn the_server_of_the_project_takes_a_report() {
        let url = std::env::var("VECSCRIBE_STATS_TRY").expect("the address");
        let (usage, home) = usage("server");
        usage.count(From::Text);
        usage.count(From::Photo);
        assert!(usage.send(&url, today(), || true));
        assert!(!usage.due(today()));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A server for one request: its head and its body.
    fn server(answer: &'static str) -> (String, std::thread::JoinHandle<(String, String)>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://127.0.0.1:{}/v1", listener.local_addr().expect("an address").port());
        let heard = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("a request");
            let mut reader = BufReader::new(stream.try_clone().expect("a stream"));
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert_ne!(reader.read_line(&mut head).expect("a line"), 0);
            }
            let length = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ").map(str::to_owned));
            let mut body = vec![0; length.expect("a length").parse().expect("a number")];
            reader.read_exact(&mut body).expect("the body");
            stream
                .write_all(format!("HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").as_bytes())
                .expect("sent");
            (head, String::from_utf8(body).expect("text"))
        });
        (url, heard)
    }

    #[test]
    fn it_is_sent_with_nothing_beside_it() {
        let (usage, home) = usage("send");
        usage.count(From::Drawing);
        let (url, heard) = server("204 No Content");
        let expected = usage.next(20_000, &place());
        assert!(!usage.send(&url, 20_000, || false), "not without a yes");
        assert!(usage.send(&url, 20_000, || true));
        let (head, body) = heard.join().expect("heard");
        assert_eq!(serde_json::from_str::<Value>(&body).expect("JSON"), expected);
        let mut names: Vec<String> = head.lines().skip(1).filter_map(|l| Some(l.split_once(':')?.0.to_lowercase())).collect();
        names.sort();
        assert_eq!(names, ["accept", "content-length", "content-type", "host", "user-agent"]);
        assert!(head.contains("User-Agent: VecScribe\r\n"), "{head}");
        assert!(!usage.send(&url, 20_000, || true), "not twice a day");
        assert!(usage.next(20_001, &Place::default())["sheets"].as_object().is_some_and(Map::is_empty));

        // a server that refuses: all of it is kept for the next start
        usage.count(From::Text);
        let (url, heard) = server("500 Internal Server Error");
        assert!(!usage.send(&url, 20_001, || true));
        heard.join().expect("heard");
        assert!(usage.due(20_001));
        assert_eq!(usage.next(20_001, &Place::default())["sheets"], json!({"text": 1}));
        let _ = std::fs::remove_dir_all(&home);
    }
}
