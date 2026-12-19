//! For `tools/fuzz_imaging.py`: JSON lines of questions -> answers.
//!
//! A question has `"ask"`, the picture as `"w"`, `"h"` and `"pixels"` (hex, grey; red, green, blue; or with opacity)
//! and what the operation needs; the answer is the new picture the same way.

use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use vecscribe_imaging::{Filter, Grey, Mask, Tracing, Turn, grey_of_rgb, grey_of_rgba_on_white, wide_lines};

fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes().chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap_or("00"), 16).unwrap_or(0)).collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn number(q: &Value, key: &str) -> f64 {
    q[key].as_f64().unwrap_or(0.0)
}

fn whole(q: &Value, key: &str) -> usize {
    q[key].as_u64().unwrap_or(0) as usize
}

fn answer(q: &Value) -> Value {
    let (w, h) = (whole(q, "w"), whole(q, "h"));
    let pixels = unhex(q["pixels"].as_str().unwrap_or_default());
    let grey = || Grey::new(w, h, pixels.clone());
    let filter = if q["filter"] == "bicubic" { Filter::Bicubic } else { Filter::Lanczos };
    let out = match q["ask"].as_str().unwrap_or_default() {
        "resize" => grey().resized(whole(q, "W"), whole(q, "H"), filter),
        "resize_box" => {
            let b: Vec<f32> =
                q["box"].as_array().map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0) as f32).collect()).unwrap_or_default();
            grey().resized_from(whole(q, "W"), whole(q, "H"), filter, [b[0], b[1], b[2], b[3]])
        }
        "reduce" => grey().reduced(whole(q, "fx"), whole(q, "fy")),
        "thumbnail" => grey().thumbnail(whole(q, "W"), whole(q, "H")),
        "gauss" => grey().gaussian_blur(number(q, "radius") as f32),
        "box" => grey().box_blur(number(q, "radius") as f32),
        "max" => grey().max_filter(whole(q, "size")),
        "min" => grey().min_filter(whole(q, "size")),
        "autocontrast" => grey().autocontrast(whole(q, "cutoff") as u32),
        "turn" => grey().turned(match whole(q, "degrees") {
            90 => Turn::Right,
            180 => Turn::Over,
            _ => Turn::Left,
        }),
        "crop" => grey().cropped(whole(q, "x"), whole(q, "y"), whole(q, "W"), whole(q, "H")),
        "thin" | "minimal" | "half_width" => {
            let mask = Mask::new(w, h, pixels.iter().map(|&v| v > 0).collect());
            let out: Vec<u8> = match q["ask"].as_str() {
                Some("thin") => mask.thinned().ink().iter().map(|&v| u8::from(v)).collect(),
                Some("minimal") => mask.minimal_skeleton().ink().iter().map(|&v| u8::from(v)).collect(),
                _ => mask.half_width().iter().flat_map(|v| v.to_le_bytes()).collect(),
            };
            return json!({ "w": w, "h": h, "pixels": hex(&out) });
        }
        "trace" => {
            let mask = Mask::new(w, h, pixels.iter().map(|&v| v > 0).collect());
            let strokes = mask.centerlines(Tracing::smoothed(number(q, "sigma"), number(q, "eps")));
            let counts: Vec<usize> = strokes.iter().map(Vec::len).collect();
            let bytes: Vec<u8> =
                strokes.iter().flatten().flat_map(|&(x, y)| [x.to_le_bytes(), y.to_le_bytes()]).flatten().collect();
            return json!({ "counts": counts, "points": hex(&bytes) });
        }
        "draw" => {
            let strokes: Vec<Vec<(f64, f64)>> = q["strokes"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .map(|s| {
                            s.as_array()
                                .map(|p| {
                                    p.iter().map(|xy| (xy[0].as_f64().unwrap_or(0.0), xy[1].as_f64().unwrap_or(0.0))).collect()
                                })
                                .unwrap_or_default()
                        })
                        .collect()
                })
                .unwrap_or_default();
            let ink = wide_lines(w, h, &strokes, whole(q, "pen") as u32);
            return json!({ "w": w, "h": h, "pixels": hex(&ink.iter().map(|&v| u8::from(v)).collect::<Vec<_>>()) });
        }
        "rgb" => Grey::new(w, h, grey_of_rgb(&pixels)),
        "rgba" => Grey::new(w, h, grey_of_rgba_on_white(&pixels)),
        other => return json!({ "error": format!("unknown question {other}") }),
    };
    json!({ "w": out.width(), "h": out.height(), "pixels": hex(out.pixels()) })
}

fn main() -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stdout().lock());
    for line in io::stdin().lock().lines() {
        let q: Value = serde_json::from_str(&line?).unwrap_or_default();
        writeln!(out, "{}", answer(&q))?;
    }
    out.flush()
}
