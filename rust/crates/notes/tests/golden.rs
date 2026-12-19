//! Every golden note written as text, laid out again: the strokes must be those of the Python version to the last bit
//! (`tools/dump_strokes.py` wrote them), and so must what is missing, left out and refused.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};
use vecscribe_drawings::{DrawingOptions, Lettering, is_drawing};
use vecscribe_fonts::{FontLibrary, TECHNICAL_FONT};
use vecscribe_geometry::Stroke;
use vecscribe_geometry::python::round_to;
use vecscribe_machine::profile::MachineProfile;
use vecscribe_notes::{
    FileOptions, Note, NoteError, NoteOptions, is_photo, note_from_drawing, note_from_file, note_from_photo, note_from_text,
    parse_page_list,
};
use vecscribe_photos::{PhotoOptions, Setting};
use vecscribe_text::model::{Figure, Kind};
use vecscribe_text::{Format, parse_text};

fn golden() -> PathBuf {
    env::var_os("VECSCRIBE_GOLDEN").map_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden").into(), PathBuf::from)
}

fn dumped() -> PathBuf {
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/strokes");
    env::var_os("VECSCRIBE_STROKES").map_or(here, PathBuf::from)
}

struct Case {
    id: String,
    question: Value,
    answer: Value,
}

fn cases() -> Vec<Case> {
    let expected = golden().join("expected");
    let mut out = Vec::new();
    for group in names(&expected) {
        for name in names(&expected.join(&group)) {
            let Some(case) = name.strip_suffix(".json") else { continue };
            let text = fs::read_to_string(expected.join(&group).join(&name)).expect("a golden file");
            let mut value: Value = serde_json::from_str(&text).expect("golden JSON");
            out.push(Case { id: format!("{group}/{case}"), question: value["case"].take(), answer: value["answer"].take() });
        }
    }
    out
}

fn names(folder: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    let mut out: Vec<String> =
        entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| !n.starts_with('.')).collect();
    out.sort();
    out
}

/// The sheets Python laid out.
fn strokes_of_python(id: &str) -> Vec<Vec<Stroke>> {
    let path = dumped().join(format!("{id}.strokes"));
    let Ok(bytes) = fs::read(&path) else { return Vec::new() };
    let end = bytes.iter().position(|&b| b == b'\n').expect("a head line");
    let head: Value = serde_json::from_slice(&bytes[..end]).expect("a JSON head");
    let mut values = bytes[end + 1..].as_chunks::<8>().0.iter().map(|c| f64::from_le_bytes(*c));
    let mut sheets = Vec::new();
    for sheet in head["sheets"].as_array().expect("sheets") {
        let strokes = sheet["points"].as_array().expect("points").iter().map(|n| {
            let count = n.as_u64().expect("a count");
            (0..count)
                .map(|_| {
                    let (x, y) = (values.next().expect("x"), values.next().expect("y"));
                    vecscribe_geometry::Point::new(x, y)
                })
                .collect()
        });
        sheets.push(strokes.collect());
    }
    sheets
}

fn map(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn note(case: &Case, library: &FontLibrary) -> Result<Note, String> {
    let q = &case.question;
    let profile = match q.get("profile") {
        Some(patch) => MachineProfile::default().patched(patch).map_err(|e| e.to_string())?,
        None => MachineProfile::default(),
    };
    laid_out(case, library, &profile).map_err(|e| e.to_string())
}

/// A picture of the golden inputs.
fn input(name: &str) -> Option<Vec<u8>> {
    fs::read(golden().join("inputs").join(name)).ok()
}

/// The first page of a list like "2" or "2-3", as `parse_page_list` reads it; 1 for none.
fn first_page(text: &str) -> Result<usize, String> {
    if text.trim().is_empty() {
        return Ok(1);
    }
    let part = text.split(',').next().unwrap_or_default().trim();
    let (first, last) = part.split_once('-').unwrap_or((part, part));
    match (first.trim().parse::<usize>(), last.trim().parse::<usize>()) {
        (Ok(lo), Ok(hi)) if 1 <= lo && lo <= hi && hi <= 10000 => Ok(lo),
        _ => Err(format!("bad page list: {text:?}")),
    }
}

fn laid_out(case: &Case, library: &FontLibrary, profile: &MachineProfile) -> Result<Note, NoteError> {
    let q = &case.question;
    let file = q["source"]["file"].as_str().or_else(|| q["source"]["name"].as_str()).unwrap_or_default();
    if is_drawing(file, q.get("drawing").is_some()) {
        let data = match q["source"]["bytes"].as_str() {
            Some(text) => text.as_bytes().to_vec(),
            None => input(file).unwrap_or_default(),
        };
        // as `Studio.note_file`: the technical font writes the letters unless the font of the notes is chosen
        let drawing = DrawingOptions::build(&map(&q["drawing"]))?;
        let font = if drawing.lettering == Lettering::Technical { Some(TECHNICAL_FONT) } else { q["font"].as_str() };
        let fonts = library.chain(font)?;
        let technical = library.chain(Some(TECHNICAL_FONT))?;
        let sheet = q["sheet"].as_str().unwrap_or("notebook");
        let options = NoteOptions::build(sheet, &map(&q["overrides"]), &map(&q["style"]), fonts, profile, technical)?;
        let page = first_page(q["pages"].as_str().unwrap_or_default())
            .map_err(|e| NoteError::Drawing(vecscribe_drawings::DrawError::new("DocumentError", Map::new(), e)))?;
        return note_from_drawing(&data, file, &drawing, &options, page);
    }
    let fonts = library.chain(q["font"].as_str())?;
    let technical = library.chain(Some(TECHNICAL_FONT))?;
    let sheet = q["sheet"].as_str().unwrap_or("notebook");
    let options = NoteOptions::build(sheet, &map(&q["overrides"]), &map(&q["style"]), fonts, profile, technical)?;
    if let Some(file) = q["source"]["file"].as_str().filter(|file| !is_photo(file)) {
        // a document, as `Studio.note_file` lays it out
        let asked = FileOptions {
            pages: parse_page_list(q["pages"].as_str().unwrap_or_default())?,
            pictures: q["draw_pictures"].as_bool().unwrap_or(true),
            trace: q["trace"].as_bool().unwrap_or(false),
            ..FileOptions::default()
        };
        return note_from_file(&input(file).unwrap_or_default(), file, &options, &asked, &input);
    }
    if let Some(file) = q["source"]["file"].as_str() {
        let settings: Vec<(String, Setting)> = map(&q["photo"])
            .into_iter()
            .map(|(k, v)| {
                (k, v.as_f64().map_or_else(|| Setting::Text(v.as_str().unwrap_or_default().to_owned()), Setting::Number))
            })
            .collect();
        let photo = PhotoOptions::build(&settings)?;
        return note_from_photo(&input(file).unwrap_or_default(), &photo, &options);
    }
    let format: Format = q["source"]["format"].as_str().unwrap_or("markdown").parse()?;
    note_from_text(q["source"]["text"].as_str().unwrap_or_default(), format, &options, &input)
}

/// Where two sets of sheets first differ.
/// To the last bit where the golden files were made. Elsewhere Python and its numpy take sines and products from other
/// libraries than Rust does, and the last digit of a double may differ: a millionth of a micrometre is let pass.
fn same(a: f64, b: f64) -> bool {
    let exact = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    a.to_bits() == b.to_bits() || (!exact && (a - b).abs() < 1e-9)
}

fn difference(ours: &[Vec<Stroke>], theirs: &[Vec<Stroke>]) -> Option<String> {
    if ours.len() != theirs.len() {
        return Some(format!("{} sheets, Python {}", ours.len(), theirs.len()));
    }
    for (n, (a, b)) in ours.iter().zip(theirs).enumerate() {
        for (k, (s, t)) in a.iter().zip(b).enumerate() {
            if s.len() != t.len() {
                return Some(format!("sheet {n} stroke {k}: {} points, Python {}", s.len(), t.len()));
            }
            for (i, (p, q)) in s.iter().zip(t).enumerate() {
                if !same(p.x, q.x) || !same(p.y, q.y) {
                    return Some(format!("sheet {n} stroke {k} point {i}: ({}, {}), Python ({}, {})", p.x, p.y, q.x, q.y));
                }
            }
        }
        if a.len() != b.len() {
            return Some(format!("sheet {n}: {} strokes, Python {}", a.len(), b.len()));
        }
    }
    None
}

fn problems(note: &Note) -> Value {
    let found = note.problems.iter().map(|p| {
        let mut out = Map::new();
        out.insert("code".into(), p.code.clone().into());
        out.insert("message".into(), p.message.clone().into());
        out.insert("values".into(), Value::Object(p.values.clone()));
        Value::Object(out)
    });
    Value::Array(found.collect())
}

/// So far Rust draws QR codes, graphs, photos, DXF and SVG drawings; a photo file is a note of its own, a document is laid
/// out unless its pages are to be traced.
fn drawn_by_rust(case: &Case) -> bool {
    let q = &case.question;
    if let Some(file) = q["source"]["file"].as_str().or_else(|| q["source"]["name"].as_str()) {
        if is_drawing(file, q.get("drawing").is_some()) {
            // the strokes are those before the machine: what becomes of them later does not matter here
            return q.get("trace").is_none();
        }
        if !is_photo(file) {
            return true;
        }
        let plain = ["drawing", "trace", "pages", "rest", "draw_pictures", "optimize"].iter().all(|k| q.get(*k).is_none());
        return plain;
    }
    let Some(text) = q["source"]["text"].as_str() else { return false };
    let format: Format = q["source"]["format"].as_str().unwrap_or("markdown").parse().unwrap_or_default();
    let Ok(blocks) = parse_text(text, format) else { return true };
    let drawn = |name: &str| {
        name.ends_with(".qr")
            || name.ends_with(".graph")
            || is_photo(name)
            || [".svg", ".dxf"].iter().any(|e| name.to_lowercase().ends_with(e))
    };
    !blocks.iter().any(|b| matches!(&b.kind, Kind::Picture(Figure::Picture(p)) if !drawn(&p.name)))
}

/// Whether the source is a file or a text Rust reads.
fn is_note(case: &Case) -> bool {
    let source = &case.question["source"];
    let drawing = case.question.get("drawing").is_some();
    let named_drawing = source["bytes"].is_string() && source["name"].as_str().is_some_and(|f| is_drawing(f, drawing));
    source["text"].is_string() || named_drawing || source["file"].is_string()
}

#[test]
fn notes_are_laid_out_as_python_does() {
    let home = env::temp_dir().join(format!("vecscribe-notes-{}", std::process::id()));
    let library = FontLibrary::new(home.join("fonts"));
    let (mut same, mut skipped, mut wrong) = (0, 0, Vec::new());
    let mut slowest: Vec<(std::time::Duration, String)> = Vec::new();
    for case in cases() {
        if !is_note(&case) {
            continue;
        }
        if !drawn_by_rust(&case) {
            skipped += 1;
            continue;
        }
        let began = std::time::Instant::now();
        let found = note(&case, &library);
        slowest.push((began.elapsed(), case.id.clone()));
        let refused = case.answer.get("refused");
        let why = match (&found, refused) {
            (Err(e), Some(r))
                if !case.question["source"]["text"].is_string() && r["message"].as_str() != Some(&e.to_string()) =>
            {
                Some(format!("refused: {e}, Python: {r}"))
            }
            (Err(_), Some(_)) => None,
            (Err(e), None) => Some(format!("refused: {e}")),
            (Ok(_), Some(r)) => Some(format!("not refused, Python: {r}")),
            (Ok(note), None) => {
                let a = &case.answer;
                let missing: Vec<Value> = note.missing.iter().map(|m| Value::from(m.as_str())).collect();
                let left_out: Map<String, Value> = note.left_out.iter().map(|(k, v)| (k.clone(), (*v).into())).collect();
                if Value::Array(missing) != a["missing"] {
                    Some(format!("missing {:?}, Python {}", note.missing, a["missing"]))
                } else if Value::Object(left_out) != a["left_out"] {
                    Some(format!("left out {:?}, Python {}", note.left_out, a["left_out"]))
                } else if case.question["source"]["file"].is_string() && Value::from(note.mode.map(|m| m.as_str())) != a["mode"] {
                    Some(format!("mode {:?}, Python {}", note.mode, a["mode"]))
                } else if a.get("scale").is_some() && Value::from(note.scale.map(|k| round_to(k, 6))) != a["scale"] {
                    Some(format!("scale {:?}, Python {}", note.scale, a["scale"]))
                } else if problems(note) != a["problems"] {
                    Some(format!("problems {}, Python {}", problems(note), a["problems"]))
                } else {
                    difference(&note.sheets, &strokes_of_python(&case.id))
                }
            }
        };
        match why {
            None => same += 1,
            Some(why) => wrong.push(format!("{}: {why}", case.id)),
        }
    }
    let _ = fs::remove_dir_all(&home);
    slowest.sort_by_key(|s| std::cmp::Reverse(s.0));
    let shown: Vec<String> = slowest.iter().take(8).map(|(t, id)| format!("{id} {:.0} ms", t.as_secs_f64() * 1000.0)).collect();
    println!("slowest: {}", shown.join(", "));
    println!("{same} notes as in Python, {skipped} with pictures or files Rust does not draw yet");
    assert!(wrong.is_empty(), "{} differ:\n{}", wrong.len(), wrong.join("\n"));
    assert!(same > 300, "only {same} notes were compared");
}
