//! For `tools/fuzz_photos.py`: JSON lines of questions -> answers.
//!
//! `{"ask": "waves" | "hatch" | "lines" | "shade" | "pen" | "contours" | "line_art", "w", "h", "pixels" (hex, grey), "detail", "dark", "mm_w", "mm_h"}` -> the strokes as
//! counts and the coordinates as hex of little-endian doubles.

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use vecscribe_imaging::Grey;
use vecscribe_photos::{
    Detail, PhotoOptions, Setting, contours, draw_photo, even_drawing, hatch, is_line_art, lines, open_photo, pen_drawing, shade,
    sharp_contours, waves,
};

fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes().chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap_or("00"), 16).unwrap_or(0)).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn refusal(e: &vecscribe_photos::PhotoError) -> Value {
    json!({ "refused": e.code, "message": e.message })
}

/// A YCCK JPEG of CMYK pixels, which Pillow cannot write: `{"ask": "ycck", "w", "h", "cmyk" (hex), "quality",
/// "subsamp" (0, 1, 2)}` -> `{"jpeg": hex}`.
fn ycck(q: &Value) -> Value {
    use turbojpeg::{Colorspace, Compressor, Image, PixelFormat, Subsamp};
    let size = |k: &str| q[k].as_u64().unwrap_or(1) as usize;
    let (width, height, cmyk) = (size("w"), size("h"), unhex(q["cmyk"].as_str().unwrap_or_default()));
    let mut compressor = Compressor::new().expect("a compressor");
    compressor.set_quality(q["quality"].as_i64().unwrap_or(90) as i32).expect("a quality");
    let subsamp = [Subsamp::None, Subsamp::Sub2x1, Subsamp::Sub2x2][q["subsamp"].as_u64().unwrap_or(0) as usize % 3];
    compressor.set_subsamp(subsamp).expect("a subsampling");
    compressor.set_colorspace(Colorspace::YCCK).expect("YCCK");
    let image = Image { pixels: &cmyk[..], width, pitch: width * 4, height, format: PixelFormat::CMYK };
    json!({ "jpeg": hex(&compressor.compress_to_vec(image).expect("compressed")) })
}

fn answer(q: &Value) -> Value {
    if q["ask"] == "ycck" {
        return ycck(q);
    }
    if q["ask"] == "open" || q["ask"] == "draw" {
        let data = unhex(q["data"].as_str().unwrap_or_default());
        if q["ask"] == "open" {
            return match open_photo(&data) {
                Ok(g) => json!({ "w": g.width(), "h": g.height(), "pixels": hex(g.pixels()) }),
                Err(e) => refusal(&e),
            };
        }
        let settings: Vec<(String, Setting)> = q["settings"]
            .as_object()
            .map(|m| {
                m.iter()
                    .map(|(k, v)| {
                        (
                            k.clone(),
                            v.as_f64().map_or_else(|| Setting::Text(v.as_str().unwrap_or_default().to_owned()), Setting::Number),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        let options = match PhotoOptions::build(&settings) {
            Ok(o) => o,
            Err(e) => return refusal(&e),
        };
        return match draw_photo(&data, &options, q["room_w"].as_f64().unwrap_or(1.0), q["room_h"].as_f64().unwrap_or(1.0)) {
            Ok(d) => {
                let counts: Vec<usize> = d.strokes.iter().map(Vec::len).collect();
                let bytes: Vec<u8> =
                    d.strokes.iter().flatten().flat_map(|&(x, y)| [x.to_le_bytes(), y.to_le_bytes()]).flatten().collect();
                json!({ "counts": counts, "points": hex(&bytes), "size": [d.width, d.height] })
            }
            Err(e) => refusal(&e),
        };
    }
    let (w, h) = (q["w"].as_u64().unwrap_or(0) as usize, q["h"].as_u64().unwrap_or(0) as usize);
    let image = Grey::new(w, h, unhex(q["pixels"].as_str().unwrap_or_default()));
    let detail = match q["detail"].as_str() {
        Some("coarse") => Detail::Coarse,
        Some("fine") => Detail::Fine,
        Some("finest") => Detail::Finest,
        _ => Detail::Normal,
    };
    let (dark, mm_w, mm_h) =
        (q["dark"].as_f64().unwrap_or(0.0), q["mm_w"].as_f64().unwrap_or(1.0), q["mm_h"].as_f64().unwrap_or(1.0));
    let strokes = match q["ask"].as_str() {
        Some("waves") => waves(&image, detail, dark, mm_w, mm_h),
        Some("hatch") => hatch(&image, detail, dark, mm_w, mm_h),
        Some("lines") => lines(&image, detail, dark, mm_w, mm_h),
        Some("shade") => shade(&image, detail, dark, mm_w, mm_h),
        Some("pen") => pen_drawing(&image, detail, dark, mm_w, mm_h),
        Some("sharp") => even_drawing(&image, dark, mm_w, mm_h),
        Some("sharp contours") => sharp_contours(&image, dark, mm_w, mm_h),
        Some("contours") => contours(&image, detail, dark, mm_w, mm_h),
        Some("line_art") => return json!({ "line_art": is_line_art(&image) }),
        other => return json!({ "error": format!("unknown question {other:?}") }),
    };
    let counts: Vec<usize> = strokes.iter().map(Vec::len).collect();
    let bytes: Vec<u8> = strokes.iter().flatten().flat_map(|&(x, y)| [x.to_le_bytes(), y.to_le_bytes()]).flatten().collect();
    json!({ "counts": counts, "points": hex(&bytes) })
}

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let q: Value = serde_json::from_str(&line?).unwrap_or_default();
        writeln!(out, "{}", answer(&q))?;
    }
    out.flush()
}
