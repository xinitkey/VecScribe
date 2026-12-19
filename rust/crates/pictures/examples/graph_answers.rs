//! For `tools/fuzz_graphs.py`: JSON lines of questions -> answers.
//!
//! `{"ask": "graph", "data", "width", "height", "comma", "asked", "font"}` -> the strokes (counts and a CRC-32 of the
//! coordinates as little-endian doubles), width, height, missing letters, or the refusal; `{"ask": "interp", "x", "xp",
//! "fp"}` -> `np.interp`.

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use vecscribe_fonts::FontLibrary;
use vecscribe_pictures::graph::draw_graph;
use vecscribe_pictures::numpy::interp;

fn crc32(crc: u32, bytes: &[u8]) -> u32 {
    let mut c = !crc;
    for &b in bytes {
        c ^= u32::from(b);
        for _ in 0..8 {
            c = if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().map(|a| a.iter().map(|x| x.as_f64().unwrap_or(f64::NAN)).collect()).unwrap_or_default()
}

fn main() -> io::Result<()> {
    let library = FontLibrary::new(std::env::temp_dir().join("vecscribe-graph-answers"));
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let q: Value = serde_json::from_str(&line?).unwrap_or_default();
        let found = if q["ask"] == "interp" {
            let values = interp(&floats(&q["x"]), &floats(&q["xp"]), &floats(&q["fp"]));
            json!({ "bits": values.iter().map(|v| v.to_bits().to_string()).collect::<Vec<_>>() })
        } else {
            let fonts = library.chain(q["font"].as_str()).unwrap_or_default();
            let data = q["data"].as_str().unwrap_or_default().as_bytes();
            let (w, h) = (q["width"].as_f64().unwrap_or(100.0), q["height"].as_f64().unwrap_or(70.0));
            match draw_graph(data, &fonts, w, h, q["comma"].as_bool().unwrap_or(false), q["asked"].as_f64()) {
                Ok(drawn) => {
                    let mut crc = 0;
                    for p in drawn.strokes.iter().flatten() {
                        crc = crc32(crc, &p.x.to_le_bytes());
                        crc = crc32(crc, &p.y.to_le_bytes());
                    }
                    let counts: Vec<usize> = drawn.strokes.iter().map(Vec::len).collect();
                    json!({ "counts": counts, "crc": crc, "width": drawn.width, "height": drawn.height,
                            "missing": drawn.missing })
                }
                Err(e) => json!({ "refused": e.code, "values": e.values, "message": e.message }),
            }
        };
        writeln!(out, "{found}")?;
    }
    out.flush()
}
