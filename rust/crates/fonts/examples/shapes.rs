//! Every shape of every font and how near the letters stand, for tools/compare_fonts.py; the letters come from stdin.

use std::io;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use vecscribe_fonts::{FontLibrary, GlyphShape, Typeface, kern};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let letters = io::read_to_string(io::stdin())?;
    let library = FontLibrary::new("no such folder");
    let mut out = Map::new();
    for info in library.list() {
        let mut face = Typeface::new(library.chain(Some(&info.id))?)?;
        let shapes: Vec<(char, Option<Arc<GlyphShape>>)> = letters.chars().map(|ch| (ch, face.glyph(ch))).collect();
        let flat = |g: &GlyphShape| -> Value {
            json!([g.width, g.strokes.iter().map(|s| s.iter().flat_map(|p| [p.x, p.y]).collect()).collect::<Vec<Vec<f64>>>()])
        };
        let found: Map<String, Value> =
            shapes.iter().map(|(ch, g)| (ch.to_string(), g.as_deref().map_or(Value::Null, flat))).collect();
        let drawn: Vec<&GlyphShape> = shapes.iter().filter_map(|(_, g)| g.as_deref()).collect();
        let kerns: Vec<Vec<f64>> = drawn.iter().map(|a| drawn.iter().map(|b| kern(a, b)).collect()).collect();
        out.insert(
            info.id.clone(),
            json!({"shapes": found, "kerns": kerns, "missing": face.missing().iter().collect::<String>(),
            "info": [info.name, info.glyphs, info.russian, info.license, info.source]}),
        );
    }
    println!("{}", Value::Object(out));
    Ok(())
}
