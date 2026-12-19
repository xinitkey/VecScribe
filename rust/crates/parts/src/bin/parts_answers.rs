//! Answers the golden cases of this crate: `parts-answers GOLDEN_FOLDER OUT_FOLDER`.
//!
//! The answers are written as `golden.py` writes them, so that `golden.py check --from OUT_FOLDER` can judge them.

use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs};

use serde::Serialize;
use serde_json::ser::{PrettyFormatter, Serializer};
use serde_json::{Map, Value, json};
use vecscribe_parts::expression::Expression;
use vecscribe_parts::hyphenation::break_points;
use vecscribe_parts::numbers::{DateSystem, format_number};
use vecscribe_parts::qr::{Level, LevelChoice, encode};
use vecscribe_parts::random::{NumpyRandom, PythonRandom};
use vecscribe_parts::scan_text::{Line, paragraphs};

type Outcome<T> = Result<T, Box<dyn Error>>;

fn main() -> Outcome<()> {
    let mut arguments = env::args_os().skip(1).map(PathBuf::from);
    let (Some(golden), Some(out), None) = (arguments.next(), arguments.next(), arguments.next()) else {
        return Err("parts-answers GOLDEN_FOLDER OUT_FOLDER".into());
    };
    let out = out.join("parts");
    fs::create_dir_all(&out)?;
    let mut answered = 0;
    for path in cases(&golden.join("expected").join("parts"))? {
        let file: Value = serde_json::from_slice(&fs::read(&path)?)?;
        let case = &file["case"];
        let Some(answer) = answer(case).map_err(|e| format!("{}: {e}", path.display()))? else { continue };
        let name = path.file_name().ok_or("a case without a name")?;
        fs::write(out.join(name), dumped(&json!({"answer": answer, "case": case}))?)?;
        answered += 1;
    }
    println!("{answered} cases answered");
    Ok(())
}

/// The files of the cases, by name.
fn cases(folder: &Path) -> Outcome<Vec<PathBuf>> {
    let entries: Result<Vec<_>, _> = fs::read_dir(folder)?.collect();
    let mut paths: Vec<PathBuf> = entries?.into_iter().map(|entry| entry.path()).collect();
    paths.retain(|path| path.extension().is_some_and(|extension| extension == "json"));
    paths.sort();
    Ok(paths)
}

/// The answer of a case, if it is about this crate.
fn answer(case: &Value) -> Outcome<Option<Value>> {
    Ok(Some(match case["part"].as_str().ok_or("a case without a part")? {
        "random" => {
            let mut random = PythonRandom::new(seed(case)?);
            let plain: Vec<String> = (0..8).map(|_| repr(random.random())).collect();
            let uniform: Vec<String> = (0..8).map(|_| repr(random.uniform(-0.25, 0.5))).collect();
            json!({"random": plain, "uniform_-0.25_0.5": uniform})
        }
        "numpy_random" => {
            let mut random = NumpyRandom::new(seed(case)?);
            let shown = |values: Vec<f64>| values.into_iter().map(|v| general(v, 12)).collect::<Vec<_>>();
            json!({"random": shown(random.random_many(8)), "uniform_-0.2_0.2": shown(random.uniform_many(-0.2, 0.2, 8))})
        }
        "hyphens" => {
            let words = list(&case["words"])?.iter().map(text);
            let points = words.map(|word| word.map(|word| (word.to_owned(), json!(break_points(word)))));
            Value::Object(points.collect::<Outcome<Map<_, _>>>()?)
        }
        "qr" => json!({"rows": answers(&case["texts"], code)?}),
        "expressions" => {
            let at: Vec<f64> = list(&case["at"])?.iter().map(number).collect::<Outcome<_>>()?;
            json!({"read": answers(&case["sources"], |source| Ok(expression(text(source)?, &at)))?})
        }
        "numbers" => {
            let shown = |value: &Value| Ok(json!(format_number(text(&value[0])?, text(&value[1])?, DateSystem::From1900)?));
            json!({"shown": answers(&case["values"], shown)?})
        }
        "read_text" => json!({"paragraphs": answers(&case["pages"], page)?}),
        _ => return Ok(None),
    }))
}

fn answers(of: &Value, answer: impl Fn(&Value) -> Outcome<Value>) -> Outcome<Vec<Value>> {
    list(of)?.iter().map(answer).collect()
}

fn code(question: &Value) -> Outcome<Value> {
    let letter = text(&question[1])?.chars().next().ok_or("no level")?;
    let level = Level::from_letter(letter).ok_or("no such level")?;
    let code = encode(text(&question[0])?, LevelChoice::Exactly(level))?;
    let row = |row: &[bool]| row.iter().map(|&dark| if dark { '#' } else { '.' }).collect::<String>();
    Ok(json!(code.rows().map(row).collect::<Vec<_>>()))
}

fn expression(source: &str, at: &[f64]) -> Value {
    match Expression::new(source, Some('x')) {
        Ok(found) => {
            let values: Vec<String> = found.values(at).into_iter().map(|v| general(v, 10)).collect();
            json!({"varies": found.varies(), "values": values})
        }
        Err(error) => json!({"refused": error.code(), "what": error.what()}),
    }
}

fn page(lines: &Value) -> Outcome<Value> {
    let line = |line: &Value| {
        Ok(Line {
            text: text(&line[0])?.to_owned(),
            left: number(&line[1])?,
            top: number(&line[2])?,
            right: number(&line[3])?,
            bottom: number(&line[4])?,
        })
    };
    let lines: Vec<Line> = list(lines)?.iter().map(line).collect::<Outcome<_>>()?;
    Ok(json!(paragraphs(&lines)?))
}

fn seed(case: &Value) -> Outcome<u64> {
    case["seed"].as_u64().ok_or_else(|| "no seed".into())
}

fn list(value: &Value) -> Outcome<&Vec<Value>> {
    value.as_array().ok_or_else(|| "no list".into())
}

fn text(value: &Value) -> Outcome<&str> {
    value.as_str().ok_or_else(|| "no text".into())
}

fn number(value: &Value) -> Outcome<f64> {
    value.as_f64().ok_or_else(|| "no number".into())
}

/// As `json.dumps(value, ensure_ascii=False, indent=1, sort_keys=True)` and a line feed.
fn dumped(value: &Value) -> Outcome<Vec<u8>> {
    let mut sorted = value.clone();
    sorted.sort_all_objects();
    let mut out = Vec::new();
    sorted.serialize(&mut Serializer::with_formatter(&mut out, PrettyFormatter::with_indent(b" ")))?;
    out.push(b'\n');
    Ok(out)
}

/// `repr` of a float.
fn repr(value: f64) -> String {
    (1..=17).map(|figures| general(value, figures)).find(|text| text.parse() == Ok(value)).unwrap_or_default()
}

/// `%.12g` of Python with so many figures.
fn general(value: f64, figures: usize) -> String {
    if value.is_nan() {
        return "nan".to_owned();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf".to_owned() } else { "-inf".to_owned() };
    }
    let scientific = format!("{value:.*e}", figures - 1);
    let (digits, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let short = |text: &str| {
        if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_owned() } else { text.to_owned() }
    };
    match usize::try_from(i32::try_from(figures).unwrap_or(i32::MAX) - 1 - exponent) {
        Ok(decimals) if exponent >= -4 => short(&format!("{value:.decimals$}")),
        _ => format!("{}e{}{:02}", short(digits), if exponent < 0 { '-' } else { '+' }, exponent.abs()),
    }
}
