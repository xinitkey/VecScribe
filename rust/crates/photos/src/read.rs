//! What is written on a photo, as `document/scan.py` reads it: the system reads it, on this computer and without the
//! internet (Vision on macOS, the text recognition of Windows, Tesseract elsewhere if it is installed), and the
//! lines it finds are put together into paragraphs and tables by [`vecscribe_parts::scan_text`].

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use vecscribe_imaging::{Filter, Grey, Turn};
use vecscribe_parts::scan_text::{Line, paragraphs};

use crate::open_photo;

/// Pixels of the longer side: small letters are read better when enlarged, and a large photo takes long.
pub const MAX_SIDE: usize = 3600;
pub const MIN_SIDE: usize = 1600;
/// The longest a reading may take.
const TIMEOUT: Duration = Duration::from_secs(180);

/// Why the text of a photo was not read; `code` is the word the window finds its translation by, `why` fills it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError {
    /// `text_none`, `text_failed`, `text_tesseract`, … or what opening the photo said.
    pub code: String,
    /// In English.
    pub message: String,
    /// What went wrong, for `text_failed`; empty for the others.
    pub why: String,
}

impl ReadError {
    fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.to_owned(), message: message.into(), why: String::new() }
    }

    /// `text_failed`: the reader did not do its work.
    fn failed(why: impl Into<String>) -> Self {
        let why = why.into();
        Self { code: "text_failed".to_owned(), message: format!("the text could not be read: {why}"), why }
    }
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ReadError {}

/// `read_photo`: the text of a photo as plain text, one paragraph per line; turned clockwise by `rotate` degrees
/// first, as the photo is drawn.
///
/// # Errors
/// A photo that cannot be opened, a reader that is missing or fails, and a photo without text.
pub fn read_photo(data: &[u8], rotate: i32) -> Result<String, ReadError> {
    read_with(data, rotate, recognise)
}

/// [`read_photo`] with another reader.
fn read_with(
    data: &[u8],
    rotate: i32,
    recognise: impl FnOnce(&Grey) -> Result<Vec<Line>, ReadError>,
) -> Result<String, ReadError> {
    let image = open_photo(data).map_err(|e| ReadError::new(e.code.as_deref().unwrap_or("photo_unreadable"), e.message))?;
    let image = prepared(&image, rotate);
    let lines: Vec<Line> = recognise(&image)?.into_iter().filter(|line| !line.text.trim().is_empty()).collect();
    if lines.is_empty() {
        return Err(ReadError::new("text_none", "no text was found in the photo"));
    }
    let found = paragraphs(&lines).map_err(|e| match e.why() {
        "" => ReadError::new(e.code(), e.to_string()),
        why => ReadError::failed(why),
    })?;
    Ok(found.join("\n"))
}

/// Turned as it is drawn, and made larger or smaller for reading.
fn prepared(image: &Grey, rotate: i32) -> Grey {
    let turned = match rotate.rem_euclid(360) {
        90 => image.turned(Turn::Right),
        180 => image.turned(Turn::Over),
        270 => image.turned(Turn::Left),
        _ => image.clone(),
    };
    let (w, h) = (turned.width(), turned.height());
    let side = w.max(h) as f64;
    let scale = if side > MAX_SIDE as f64 { MAX_SIDE as f64 / side } else { (MIN_SIDE as f64 / side).clamp(1.0, 3.0) };
    if scale == 1.0 {
        return turned;
    }
    let size = |v: usize| ((v as f64 * scale).round_ties_even() as usize).max(1);
    turned.resized(size(w), size(h), Filter::Bicubic)
}

// ---- readers ---------------------------------------------------------------------------------------------------- //

#[cfg(target_os = "macos")]
fn recognise(image: &Grey) -> Result<Vec<Line>, ReadError> {
    with_vision(image)
}

#[cfg(windows)]
fn recognise(image: &Grey) -> Result<Vec<Line>, ReadError> {
    with_windows(image)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn recognise(image: &Grey) -> Result<Vec<Line>, ReadError> {
    with_tesseract(image)
}

/// A folder of its own for the files of one reading, taken away after it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Result<Self, ReadError> {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("vecscribe-read-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&path).map_err(|e| ReadError::failed(e.to_string()))?;
        Ok(Self(path))
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The picture as a PNG file, grey or, for a reader that wants it, in colour.
fn save_png(image: &Grey, path: &Path, colour: bool) -> Result<(), ReadError> {
    let failed = |e: &dyn fmt::Display| ReadError::failed(e.to_string());
    let file = std::io::BufWriter::new(std::fs::File::create(path).map_err(|e| failed(&e))?);
    let (width, height) = (u32::try_from(image.width()).unwrap_or(u32::MAX), u32::try_from(image.height()).unwrap_or(u32::MAX));
    let mut png = png::Encoder::new(file, width, height);
    png.set_color(if colour { png::ColorType::Rgb } else { png::ColorType::Grayscale });
    png.set_compression(png::Compression::Fast);
    let mut writer = png.write_header().map_err(|e| failed(&e))?;
    if colour {
        let rgb: Vec<u8> = image.pixels().iter().flat_map(|&v| [v, v, v]).collect();
        writer.write_image_data(&rgb).map_err(|e| failed(&e))?;
    } else {
        writer.write_image_data(image.pixels()).map_err(|e| failed(&e))?;
    }
    writer.finish().map_err(|e| failed(&e))
}

/// `_run`: what a reader prints; it may take [`TIMEOUT`] at most.
fn run(command: &mut Command) -> Result<Vec<u8>, ReadError> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000); // no console window flashes up
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| ReadError::failed(e.to_string()))?;
    // what it says is taken as it comes, so that a full pipe does not hold it up
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let said = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(out) = out.as_mut() {
            let _ = std::io::Read::read_to_end(out, &mut bytes);
        }
        bytes
    });
    let complained = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(err) = err.as_mut() {
            let _ = std::io::Read::read_to_end(err, &mut bytes);
        }
        bytes
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(ReadError::failed(format!("it took longer than {} seconds", TIMEOUT.as_secs())));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(ReadError::failed(e.to_string())),
        }
    };
    let out = said.join().unwrap_or_default();
    let err = complained.join().unwrap_or_default();
    if !status.success() {
        let why = String::from_utf8_lossy(&err);
        let why = why.trim();
        let tail = why.char_indices().rev().nth(299).map_or(why, |(at, _)| &why[at..]);
        return Err(ReadError::failed(tail));
    }
    Ok(out)
}

/// Lines of a reader that tells them as `[[text, a, b, c, d], ...]`; `place` makes a line of a text and the four
/// numbers.
fn json_lines(out: &[u8], place: impl Fn(String, [f64; 4]) -> Line) -> Result<Vec<Line>, ReadError> {
    let found: Vec<(String, f64, f64, f64, f64)> =
        serde_json::from_slice(out).map_err(|e| ReadError::failed(format!("what was read cannot be understood: {e}")))?;
    Ok(found.into_iter().map(|(text, a, b, c, d)| place(text, [a, b, c, d])).collect())
}

/// `_with_vision`: the text recognition of macOS, run by `osascript`; it tells the places in fractions of the
/// picture, from its lower left corner.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn with_vision(image: &Grey) -> Result<Vec<Line>, ReadError> {
    let folder = Folder::new()?;
    let (script, picture) = (folder.file("read.js"), folder.file("photo.png"));
    std::fs::write(&script, include_str!("ocr_macos.js")).map_err(|e| ReadError::failed(e.to_string()))?;
    save_png(image, &picture, false)?;
    let out = run(Command::new("/usr/bin/osascript").arg("-l").arg("JavaScript").arg(&script).arg(&picture))?;
    let (w, h) = (image.width() as f64, image.height() as f64);
    json_lines(&out, |text, [x, y, bw, bh]| Line { text, left: x * w, top: y * h, right: (x + bw) * w, bottom: (y + bh) * h })
}

/// The text recognition of Windows, by Windows PowerShell: what it reads is written to a file as UTF-8, as the
/// console would garble it.
#[cfg(windows)]
const WINDOWS_SCRIPT: &str = r#"param([string]$Photo, [string]$Out)
$ErrorActionPreference = 'Stop'
function Done($value) {
  [IO.File]::WriteAllText($Out, (ConvertTo-Json -InputObject $value -Depth 6 -Compress), [Text.UTF8Encoding]::new($false))
  exit 0
}
try {
  Add-Type -AssemblyName System.Runtime.WindowsRuntime
  $null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]
  $null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType = WindowsRuntime]
  $null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Graphics, ContentType = WindowsRuntime]
  $null = [Windows.Globalization.Language, Windows.Globalization, ContentType = WindowsRuntime]
} catch { Done @{ error = 'windows'; why = "$_" } }
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
  $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
} | Select-Object -First 1
function Wait($operation, [Type]$type) {
  $task = $asTask.MakeGenericMethod($type).Invoke($null, @($operation))
  $null = $task.Wait(-1)
  $task.Result
}
$engine = $null
foreach ($tag in 'ru', 'ru-RU') {
  $language = [Windows.Globalization.Language]::new($tag)
  if ([Windows.Media.Ocr.OcrEngine]::IsLanguageSupported($language)) {
    $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage($language)
    break
  }
}
if (-not $engine) { $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages() }
if (-not $engine) { Done @{ error = 'language' } }
$file = Wait ([Windows.Storage.StorageFile]::GetFileFromPathAsync($Photo)) ([Windows.Storage.StorageFile])
$stream = Wait ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
$decoder = Wait ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
$bitmap = Wait ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
$result = Wait ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
$lines = New-Object System.Collections.ArrayList
foreach ($line in $result.Lines) {
  if ($line.Words.Count -eq 0) { continue }
  $left = [double]::MaxValue; $top = [double]::MaxValue; $right = [double]::MinValue; $bottom = [double]::MinValue
  foreach ($word in $line.Words) {
    $b = $word.BoundingRect
    $left = [Math]::Min($left, $b.X); $top = [Math]::Min($top, $b.Y)
    $right = [Math]::Max($right, $b.X + $b.Width); $bottom = [Math]::Max($bottom, $b.Y + $b.Height)
  }
  $null = $lines.Add(@($line.Text, $left, $top, $right, $bottom))
}
$stream.Dispose()
Done @{ lines = $lines.ToArray() }
"#;

/// `_with_windows`.
#[cfg(windows)]
fn with_windows(image: &Grey) -> Result<Vec<Line>, ReadError> {
    let folder = Folder::new()?;
    let (script, picture, said) = (folder.file("read.ps1"), folder.file("photo.png"), folder.file("read.json"));
    // a script file is read in the code page of the system unless it says it is UTF-8
    let mut bytes = b"\xef\xbb\xbf".to_vec();
    bytes.extend_from_slice(WINDOWS_SCRIPT.as_bytes());
    std::fs::write(&script, bytes).map_err(|e| ReadError::failed(e.to_string()))?;
    save_png(image, &picture, true)?;
    let shell = std::env::var_os("SystemRoot")
        .map(|root| PathBuf::from(root).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("powershell.exe"));
    run(Command::new(shell)
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .arg("-Photo")
        .arg(&picture)
        .arg("-Out")
        .arg(&said))?;
    let text = std::fs::read(&said).map_err(|e| ReadError::failed(e.to_string()))?;
    let said: serde_json::Value = serde_json::from_slice(&text).map_err(|e| ReadError::failed(e.to_string()))?;
    match said.get("error").and_then(serde_json::Value::as_str) {
        Some("language") => Err(ReadError::new(
            "text_language",
            "Windows has no text recognition for your language: add it in Settings, Time & language, Language",
        )),
        Some(_) => Err(ReadError {
            why: said.get("why").and_then(serde_json::Value::as_str).unwrap_or_default().to_owned(),
            ..ReadError::new("text_windows", "the text recognition of Windows is not available")
        }),
        None => {
            let lines = serde_json::to_vec(&said["lines"]).map_err(|e| ReadError::failed(e.to_string()))?;
            json_lines(&lines, |text, [left, top, right, bottom]| Line { text, left, top, right, bottom })
        }
    }
}

/// `_with_tesseract`: Tesseract if it is installed, in Russian and English.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
fn with_tesseract(image: &Grey) -> Result<Vec<Line>, ReadError> {
    let found = std::env::var_os("PATH")
        .and_then(|paths| std::env::split_paths(&paths).map(|folder| folder.join("tesseract")).find(|program| program.is_file()));
    let Some(program) = found else {
        return Err(ReadError::new(
            "text_tesseract",
            "reading text needs Tesseract: install tesseract-ocr and tesseract-ocr-rus",
        ));
    };
    let folder = Folder::new()?;
    let picture = folder.file("photo.png");
    save_png(image, &picture, false)?;
    let out = run(Command::new(program).arg(&picture).args(["stdout", "-l", "rus+eng", "tsv"]))?;
    Ok(tesseract_lines(&String::from_utf8_lossy(&out)))
}

/// `_tesseract_lines`: the words of a line of Tesseract's table joined, in the order the lines come.
pub fn tesseract_lines(tsv: &str) -> Vec<Line> {
    let mut rows: Vec<(Vec<&str>, Vec<Line>)> = Vec::new();
    for row in tsv.lines().skip(1) {
        let cells: Vec<&str> = row.split('\t').collect();
        if cells.len() != 12 || cells[0] != "5" || cells[11].trim().is_empty() {
            continue;
        }
        let number = |i: usize| cells[i].trim().parse::<f64>().ok();
        let (Some(x), Some(y), Some(w), Some(h)) = (number(6), number(7), number(8), number(9)) else { continue };
        let word = Line { text: cells[11].to_owned(), left: x, top: y, right: x + w, bottom: y + h };
        let key = cells[1..5].to_vec();
        match rows.iter_mut().find(|(k, _)| *k == key) {
            Some((_, words)) => words.push(word),
            None => rows.push((key, vec![word])),
        }
    }
    rows.into_iter().map(|(_, words)| joined(words)).collect()
}

/// `_joined`: pieces of a line, left to right.
fn joined(mut parts: Vec<Line>) -> Line {
    parts.sort_by(|a, b| a.left.total_cmp(&b.left));
    let text = parts.iter().map(|p| p.text.trim()).collect::<Vec<_>>().join(" ");
    let top = parts.iter().map(|p| p.top).fold(f64::INFINITY, f64::min);
    let right = parts.iter().map(|p| p.right).fold(f64::NEG_INFINITY, f64::max);
    let bottom = parts.iter().map(|p| p.bottom).fold(f64::NEG_INFINITY, f64::max);
    Line { text, left: parts[0].left, top, right, bottom }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A light picture `width` × `height`, as a PNG.
    fn blank(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut png = png::Encoder::new(&mut out, width, height);
            png.set_color(png::ColorType::Grayscale);
            let pixels = vec![240u8; (width * height) as usize];
            png.write_header().expect("a header").write_image_data(&pixels).expect("pixels");
        }
        out
    }

    #[test]
    fn tesseract_words_become_lines() {
        let head = "level page_num block_num par_num line_num word_num left top width height conf text".replace(' ', "\t");
        let rows = [
            head.as_str(),
            "1\t1\t0\t0\t0\t0\t0\t0\t100\t100\t-1\t",
            "5\t1\t1\t1\t1\t2\t50\t20\t40\t12\t91\tслова",
            "5\t1\t1\t1\t1\t1\t10\t20\t30\t12\t96\tДва",
            "5\t1\t1\t1\t2\t1\t10\t50\t30\t12\t90\t ",
        ];
        let found = tesseract_lines(&rows.join("\n"));
        assert_eq!(found, [Line { text: "Два слова".to_owned(), left: 10.0, top: 20.0, right: 90.0, bottom: 32.0 }]);
    }

    #[test]
    fn a_photo_is_turned_and_sized_before_it_is_read() {
        let mut seen = None;
        let read = read_with(&blank(1200, 190), 90, |image| {
            seen = Some((image.width(), image.height()));
            Ok(vec![Line { text: "a".to_owned(), left: 0.0, top: 0.0, right: 9.0, bottom: 9.0 }])
        });
        assert_eq!(read, Ok("a".to_owned()));
        let (w, h) = seen.expect("read");
        assert!(w < h && h == MIN_SIDE, "{w} × {h}");
        // a large one is made smaller, one about right stays as it is
        assert_eq!(prepared(&Grey::filled(7200, 100, 0), 0).width(), MAX_SIDE);
        assert_eq!(prepared(&Grey::filled(2000, 100, 0), 180).width(), 2000);
        // a tiny one is enlarged three times at most
        assert_eq!(prepared(&Grey::filled(100, 50, 0), 0).width(), 300);
    }

    #[test]
    fn a_photo_without_text_and_no_photo_at_all() {
        let blank_only = |_: &Grey| Ok(vec![Line { text: "  ".to_owned(), left: 0.0, top: 0.0, right: 1.0, bottom: 1.0 }]);
        let none = read_with(&blank(40, 30), 0, blank_only).expect_err("no text");
        assert_eq!(none.code, "text_none");
        let broken = read_with(b"no photo", 0, |_| Ok(Vec::new())).expect_err("no photo");
        assert_eq!(broken.code, "photo_unreadable");
    }

    #[test]
    fn a_reader_that_fails_or_takes_too_long_says_why() {
        let failed = run(Command::new("sh").args(["-c", "echo it broke >&2; exit 3"])).expect_err("failed");
        assert_eq!((failed.code.as_str(), failed.why.as_str()), ("text_failed", "it broke"));
        let said = run(Command::new("sh").args(["-c", "printf '[[\"Да\", 0.1, 0.2, 0.5, 0.1]]'"])).expect("said");
        let lines =
            json_lines(&said, |text, [x, y, w, h]| Line { text, left: x, top: y, right: x + w, bottom: y + h }).expect("lines");
        assert_eq!(lines[0].text, "Да");
        assert!(json_lines(b"nonsense", |text, _| Line { text, left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 }).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_reads_a_photo() {
        let photo = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/printed.png")).expect("the photo");
        let text = read_photo(&photo, 0).expect("read");
        assert_eq!(text, "The current is proportional to the voltage and does not depend on the weather.");
    }
}
