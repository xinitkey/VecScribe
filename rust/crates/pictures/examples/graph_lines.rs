//! For comparing with Python: a graph as JSON lines of `{"data", "width", "height", "comma", "font"}` -> its lines.

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use vecscribe_fonts::FontLibrary;
use vecscribe_pictures::graph::graph_lines;

fn main() -> io::Result<()> {
    let library = FontLibrary::new(std::env::temp_dir().join("vecscribe-graph-lines"));
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let q: Value = serde_json::from_str(&line?).unwrap_or_default();
        let fonts = library.chain(q["font"].as_str()).unwrap_or_default();
        let data = q["data"].as_str().unwrap_or_default().as_bytes();
        let (w, h) = (q["width"].as_f64().unwrap_or(100.0), q["height"].as_f64().unwrap_or(70.0));
        let found = match graph_lines(data, &fonts, w, h, q["comma"].as_bool().unwrap_or(false)) {
            Ok(lines) => {
                let lines: Vec<Value> = lines
                    .iter()
                    .map(|(points, dashes)| json!([points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>(), dashes]))
                    .collect();
                json!({ "lines": lines })
            }
            Err(e) => json!({ "refused": e.code }),
        };
        writeln!(out, "{found}")?;
    }
    out.flush()
}
