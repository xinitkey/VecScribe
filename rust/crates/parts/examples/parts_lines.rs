//! Answers questions for comparing with the Python version: `parts_lines QUESTIONS ANSWERS`, a line of JSON each.
//!
//! Floats are written as the hexadecimal figures of their bits, so that nothing is lost.

use std::error::Error;
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Write};

use serde_json::{Value, json};
use vecscribe_parts::expression::{DecimalSign, Expression, Place, constant, is_russian, written};
use vecscribe_parts::hyphenation::break_points;
use vecscribe_parts::numbers::{DateSystem, format_number};
use vecscribe_parts::qr::{Code, Level, LevelChoice, QrError, QrText, Stroke, draw_qr, encode, fill_modules};
use vecscribe_parts::random::{NumpyRandom, PythonRandom};
use vecscribe_parts::scan_text::{Line, paragraphs};

type Outcome<T> = Result<T, Box<dyn Error>>;

fn main() -> Outcome<()> {
    let mut arguments = std::env::args_os().skip(1);
    let (Some(questions), Some(answers)) = (arguments.next(), arguments.next()) else {
        return Err("parts_lines QUESTIONS ANSWERS".into());
    };
    let mut out = BufWriter::new(File::create(answers)?);
    for line in BufReader::new(File::open(questions)?).lines() {
        let question: Value = serde_json::from_str(&line?)?;
        let answer = answer(&question).map_err(|e| format!("{question}: {e}"))?;
        writeln!(out, "{answer}")?;
    }
    Ok(out.flush()?)
}

fn answer(q: &Value) -> Outcome<Value> {
    Ok(match text(&q["part"])? {
        "random" => {
            let words: Vec<u32> =
                list(&q["seed"])?.iter().map(|w| Ok(u32::try_from(w.as_u64().ok_or("no word")?)?)).collect::<Outcome<_>>()?;
            let mut random = match q["short"].as_u64() {
                Some(seed) => PythonRandom::new(seed),
                None => PythonRandom::from_words(&words),
            };
            let (a, b) = (float(&q["a"])?, float(&q["b"])?);
            json!(
                (0..count(q)?).map(|i| bits(if i % 3 == 0 { random.uniform(a, b) } else { random.random() })).collect::<Vec<_>>()
            )
        }
        "numpy_random" => {
            let mut random = NumpyRandom::new(q["seed"].as_u64().ok_or("no seed")?);
            let (a, b, n) = (float(&q["a"])?, float(&q["b"])?, count(q)?);
            let mut values = random.random_many(n);
            values.extend(random.uniform_many(a, b, n));
            values.extend(random.random_many(n));
            json!(values.into_iter().map(bits).collect::<Vec<_>>())
        }
        "hyphens" => json!(list(&q["words"])?.iter().map(|word| Ok(break_points(text(word)?))).collect::<Outcome<Vec<_>>>()?),
        "qr" => match encode(text(&q["text"])?, choice(q)?) {
            Ok(code) => json!(rows(&code)),
            Err(error) => refused(error),
        },
        "fill" => {
            let code = encode(text(&q["text"])?, choice(q)?)?;
            match fill_modules(&code, float(&q["module"])?) {
                Ok(strokes) => json!(all(&strokes)),
                Err(error) => refused(error),
            }
        }
        "draw_qr" => {
            let level = q["level"].as_str().and_then(|s| s.chars().next()).and_then(Level::from_letter);
            let wanted = QrText { text: text(&q["text"])?.to_owned(), width: maybe(&q["asked"])?, level };
            match draw_qr(&wanted, float(&q["width"])?, float(&q["height"])?, maybe(&q["side"])?) {
                Ok(drawn) => json!({"strokes": all(&drawn.strokes), "side": bits(drawn.side), "least": bits(drawn.least)}),
                Err(error) => refused(error),
            }
        }
        "expression" => {
            let at: Vec<f64> = list(&q["at"])?.iter().map(float).collect::<Outcome<_>>()?;
            match Expression::new(text(&q["text"])?, letter(&q["variable"])) {
                Ok(found) => {
                    json!({"varies": found.varies(), "values": found.values(&at).into_iter().map(bits).collect::<Vec<_>>()})
                }
                Err(error) => json!({"refused": error.code(), "what": error.what(), "message": error.to_string()}),
            }
        }
        "constant" => match constant(text(&q["text"])?) {
            Ok(value) => json!(bits(value)),
            Err(error) => json!({"refused": error.code(), "what": error.what(), "message": error.to_string()}),
        },
        "written" => {
            let decimal = if q["comma"] == json!(true) { DecimalSign::Comma } else { DecimalSign::Point };
            match written(text(&q["text"])?, letter(&q["variable"]), decimal) {
                Ok(pieces) => json!(pieces.iter().map(|p| json!([p.text, p.place == Place::Raised])).collect::<Vec<_>>()),
                Err(error) => json!({"refused": error.code(), "what": error.what(), "message": error.to_string()}),
            }
        }
        "russian" => json!(list(&q["texts"])?.iter().map(|t| Ok(is_russian(text(t)?))).collect::<Outcome<Vec<_>>>()?),
        "number" => {
            let system = if q["since_1904"] == json!(true) { DateSystem::From1904 } else { DateSystem::From1900 };
            match format_number(text(&q["text"])?, text(&q["format"])?, system) {
                Ok(shown) => json!(shown),
                Err(error) => json!({"refused": error.code(), "message": error.to_string()}),
            }
        }
        "scan" => {
            let line = |v: &Value| {
                let [left, top, right, bottom] = [float(&v[1])?, float(&v[2])?, float(&v[3])?, float(&v[4])?];
                Ok(Line { text: text(&v[0])?.to_owned(), left, top, right, bottom })
            };
            let lines: Vec<Line> = list(&q["lines"])?.iter().map(line).collect::<Outcome<_>>()?;
            match paragraphs(&lines) {
                Ok(found) => json!(found),
                Err(error) => json!({"refused": error.code(), "message": error.to_string()}),
            }
        }
        other => return Err(format!("no such part: {other}").into()),
    })
}

fn choice(q: &Value) -> Outcome<LevelChoice> {
    let level = text(&q["level"])?.chars().next().and_then(Level::from_letter).ok_or("no such level")?;
    Ok(if q["better"] == json!(true) { LevelChoice::AtLeast(level) } else { LevelChoice::Exactly(level) })
}

fn refused(error: QrError) -> Value {
    let values = match error {
        QrError::TooLong { size, most } => json!({"size": size, "most": most}),
        QrError::TooSmall { least } => json!({"least": least}),
        _ => json!({}),
    };
    json!({"refused": error.code(), "values": values, "message": error.to_string()})
}

fn rows(code: &Code) -> Vec<String> {
    code.rows().map(|row| row.iter().map(|&dark| if dark { '#' } else { '.' }).collect()).collect()
}

fn all(strokes: &[Stroke]) -> Vec<Vec<String>> {
    strokes.iter().map(|stroke| stroke.iter().flat_map(|&(x, y)| [bits(x), bits(y)]).collect()).collect()
}

fn count(q: &Value) -> Outcome<usize> {
    Ok(usize::try_from(q["count"].as_u64().ok_or("no count")?)?)
}

fn letter(value: &Value) -> Option<char> {
    value.as_str().and_then(|text| text.chars().next())
}

fn list(value: &Value) -> Outcome<&Vec<Value>> {
    value.as_array().ok_or_else(|| "no list".into())
}

fn text(value: &Value) -> Outcome<&str> {
    value.as_str().ok_or_else(|| "no text".into())
}

fn bits(value: f64) -> String {
    format!("{:016x}", value.to_bits())
}

fn float(value: &Value) -> Outcome<f64> {
    Ok(f64::from_bits(u64::from_str_radix(text(value)?, 16)?))
}

fn maybe(value: &Value) -> Outcome<Option<f64>> {
    if value.is_null() { Ok(None) } else { float(value).map(Some) }
}
