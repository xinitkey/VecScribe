//! Answers the golden case `parts/latex`: `text-answers GOLDEN_FOLDER OUT_FOLDER`.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use vecscribe_text::formula::{self, Node, Place};
use vecscribe_text::golden;
use vecscribe_text::latex::parse_latex;

const CASE: &str = "parts/latex.json";

fn main() -> Result<(), Box<dyn Error>> {
    let folders: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let [golden, out] = &*folders else {
        return Err("text-answers GOLDEN_FOLDER OUT_FOLDER".into());
    };
    answer(golden, out)
}

fn answer(golden: &Path, out: &Path) -> Result<(), Box<dyn Error>> {
    let kept: Value = serde_json::from_str(&fs::read_to_string(golden.join("expected").join(CASE))?)?;
    let sources = kept["case"]["sources"].as_array().ok_or("the case has no sources")?;
    let read = sources.iter().map(|source| {
        let formula = parse_latex(source.as_str()?, Place::Line);
        let (text, tree) = (formula.text(), golden::row(&formula.tree));
        Some(json!({"text": text, "again": formula::latex(&Node::Row(formula.tree)), "tree": tree}))
    });
    let read: Option<Vec<Value>> = read.collect();
    let answer = json!({"case": kept["case"], "answer": {"read": read.ok_or("a source is no text")?}});
    let path = out.join(CASE);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, serde_json::to_string_pretty(&answer)? + "\n")?;
    Ok(())
}
