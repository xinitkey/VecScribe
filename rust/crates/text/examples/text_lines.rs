//! Answers questions, one JSON per line, so that a script can hold the answers against those of Python.

#[path = "../tests/support/mod.rs"]
#[expect(dead_code, reason = "the golden files themselves are not read here")]
mod support;

use std::error::Error;
use std::io::{self, BufRead, Write};

use serde_json::{Value, json};
use vecscribe_text::error::{DocumentError, ErrorValue};
use vecscribe_text::formula::{self, Node, Place, Row};
use vecscribe_text::latex::parse_latex;
use vecscribe_text::markdown::{parse_inline, parse_with_places};
use vecscribe_text::model::Block;
use vecscribe_text::plain::parse_plain;
use vecscribe_text::qr::read_qr_with_align;
use vecscribe_text::writer::{inline, to_markdown};
use vecscribe_text::{golden, tables};

fn main() -> Result<(), Box<dyn Error>> {
    let mut out = io::stdout().lock();
    for line in io::stdin().lock().lines() {
        let question: Value = serde_json::from_str(&line?)?;
        writeln!(out, "{}", answer(&question).unwrap_or_else(|| json!("no such question")))?;
    }
    Ok(())
}

fn answer(question: &Value) -> Option<Value> {
    let text = question["text"].as_str().unwrap_or_default();
    Some(match question["ask"].as_str()? {
        "markdown" => match parse_with_places(text) {
            Ok((blocks, places)) => {
                let places: Vec<_> = places.iter().map(|place| json!([place.start, place.end])).collect();
                json!({"blocks": shown(&blocks), "places": places, "again": to_markdown(&blocks)})
            }
            Err(error) => refused(&error),
        },
        "plain" => match parse_plain(text) {
            Ok(blocks) => json!({"blocks": shown(&blocks), "again": to_markdown(&blocks)}),
            Err(error) => refused(&error),
        },
        "inline" => {
            let spans = parse_inline(text);
            json!({"spans": spans.iter().map(golden::span).collect::<Vec<_>>(), "again": inline(&spans)})
        }
        "latex" => {
            let place = if question["display"] == true { Place::Display } else { Place::Line };
            let formula = parse_latex(text, place);
            let again = formula::latex(&Node::Row(formula.tree.clone()));
            json!({"formula": golden::formula(&formula), "text": formula.text(), "again": again})
        }
        "node" => {
            let node = support::node(&question["node"]);
            json!({"text": formula::plain(&node), "latex": formula::latex(&node)})
        }
        "row" => {
            let items = question["items"].as_array()?.iter().map(support::node);
            let row: Row = formula::decimal_commas(items.collect()).into_iter().collect();
            golden::row(&row)
        }
        "write" => {
            let blocks: Vec<Block> = question["blocks"].as_array()?.iter().map(support::block).collect();
            json!(to_markdown(&blocks))
        }
        "qr" => match read_qr_with_align(text.as_bytes()) {
            Ok((code, align)) => {
                let level = code.level.map(|level| level.as_str());
                json!({"text": code.text, "width": code.width, "level": level, "align": align.as_str()})
            }
            Err(error) => refused(&error),
        },
        "texts" => {
            let rows: Vec<Vec<String>> = serde_json::from_value(question["rows"].clone()).ok()?;
            let numbers: Vec<bool> = rows.iter().flatten().map(|text| tables::is_number(text)).collect();
            let table = golden::block(&tables::from_texts(&rows, None));
            json!({"numbers": numbers, "trimmed": tables::trimmed(&rows), "header": tables::header_rows(&rows), "table": table})
        }
        _ => return None,
    })
}

fn shown(blocks: &[Block]) -> Vec<Value> {
    blocks.iter().map(golden::block).collect()
}

fn refused(error: &DocumentError) -> Value {
    let values = error.values().into_iter().map(|(name, value)| match value {
        ErrorValue::Text(text) => (name.to_owned(), json!(text)),
        ErrorValue::Number(number) => (name.to_owned(), json!(number)),
    });
    json!({"refused": error.code(), "values": Value::Object(values.collect()), "message": error.to_string()})
}
