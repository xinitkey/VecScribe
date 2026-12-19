//! Answers questions about notes, one JSON line each, for `tools/fuzz_notes.py`.
//!
//! A question: `{"text", "format", "sheet", "overrides", "style", "font", "profile"}`, or a drawing file instead of the text:
//! `{"file" (hex), "name", "drawing", "pages"}`. An answer: `{"refused": why}`, or
//! the strokes and points of every sheet, a CRC-32 of all coordinates as little-endian doubles, and what is missing,
//! left out and not drawn.

use std::io::{self, BufRead, Write};

use serde_json::{Map, Value, json};
use vecscribe_drawings::{DrawingOptions, Lettering};
use vecscribe_fonts::{FontLibrary, TECHNICAL_FONT};
use vecscribe_machine::profile::MachineProfile;
use vecscribe_notes::{Note, NoteOptions, note_from_drawing, note_from_text};
use vecscribe_text::Format;

fn crc32(table: &[u32; 256], crc: u32, bytes: &[u8]) -> u32 {
    let mut c = !crc;
    for &b in bytes {
        c = table[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

fn table() -> [u32; 256] {
    std::array::from_fn(|n| {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        c
    })
}

fn map(value: &Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn note(q: &Value, library: &FontLibrary) -> Result<Note, String> {
    let profile = match q.get("profile").filter(|p| !p.is_null()) {
        Some(patch) => MachineProfile::default().patched(patch).map_err(|e| e.to_string())?,
        None => MachineProfile::default(),
    };
    let drawing = match q.get("drawing") {
        Some(settings) => Some(DrawingOptions::build(&map(settings)).map_err(|e| e.to_string())?),
        None => None,
    };
    let font = match drawing {
        Some(d) if d.lettering == Lettering::Technical => Some(TECHNICAL_FONT),
        _ => q["font"].as_str(),
    };
    let fonts = library.chain(font).map_err(|e| e.to_string())?;
    let technical = library.chain(Some(TECHNICAL_FONT)).map_err(|e| e.to_string())?;
    let sheet = q["sheet"].as_str().unwrap_or("notebook");
    let options = NoteOptions::build(sheet, &map(&q["overrides"]), &map(&q["style"]), fonts, &profile, technical)
        .map_err(|e| e.to_string())?;
    if let Some(drawing) = drawing {
        let data: Vec<u8> = q["file"]
            .as_str()
            .unwrap_or_default()
            .as_bytes()
            .chunks(2)
            .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap_or("00"), 16).unwrap_or(0))
            .collect();
        let page = q["page"].as_u64().unwrap_or(1) as usize;
        return note_from_drawing(&data, q["name"].as_str().unwrap_or_default(), &drawing, &options, page)
            .map_err(|e| e.to_string());
    }
    let format: Format =
        q["format"].as_str().unwrap_or("markdown").parse().map_err(|e: vecscribe_text::error::DocumentError| e.to_string())?;
    note_from_text(q["text"].as_str().unwrap_or_default(), format, &options, &|_| None).map_err(|e| e.to_string())
}

fn answer(q: &Value, library: &FontLibrary, table: &[u32; 256]) -> Value {
    let note = match note(q, library) {
        Ok(note) => note,
        Err(why) => return json!({ "refused": why }),
    };
    let mut crc = 0;
    let mut sheets = Vec::new();
    for sheet in &note.sheets {
        let mut points = 0;
        for stroke in sheet {
            points += stroke.len();
            for p in stroke {
                crc = crc32(table, crc, &p.x.to_le_bytes());
                crc = crc32(table, crc, &p.y.to_le_bytes());
            }
        }
        sheets.push(json!([sheet.len(), points]));
    }
    let problems: Vec<Value> =
        note.problems.iter().map(|p| json!({ "code": p.code, "values": p.values, "message": p.message })).collect();
    let left_out: Map<String, Value> = note.left_out.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
    let elements: Vec<Value> = note
        .elements
        .iter()
        .map(|e| {
            json!([
                e.kind.as_str(),
                e.sheet,
                e.block,
                e.x,
                e.y,
                e.width,
                e.height,
                e.align.as_str(),
                e.least,
                e.most,
                e.tallest,
                e.columns,
                e.scale
            ])
        })
        .collect();
    let words: Vec<Value> = note.words.iter().map(|w| json!([w.sheet, w.block, w.x, w.y, w.width, w.text])).collect();
    if q["dump"].as_bool() == Some(true) {
        let all: Vec<Vec<Vec<[f64; 2]>>> =
            note.sheets.iter().map(|sheet| sheet.iter().map(|s| s.iter().map(|p| [p.x, p.y]).collect()).collect()).collect();
        return json!({ "strokes": all });
    }
    json!({ "sheets": sheets, "crc": crc, "missing": note.missing, "left_out": left_out, "problems": problems,
            "elements": elements, "words": words, "scale": note.scale })
}

fn main() -> io::Result<()> {
    let home = std::env::temp_dir().join(format!("vecscribe-note-lines-{}", std::process::id()));
    let library = FontLibrary::new(home.join("fonts"));
    let table = table();
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let line = line?;
        let found = match serde_json::from_str::<Value>(&line) {
            Ok(q) => answer(&q, &library, &table),
            Err(e) => json!({ "refused": e.to_string() }),
        };
        writeln!(out, "{found}")?;
    }
    out.flush()
}
