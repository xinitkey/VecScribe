//! The title of each text of a JSON line, for tools/fuzz_store.py.

use std::io::{self, BufRead, Write};

use vecscribe_store::notes::default_title;

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let text: String = serde_json::from_str(&line?)?;
        writeln!(out, "{}", serde_json::to_string(&default_title(&text))?)?;
    }
    out.flush()
}
