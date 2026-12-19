//! What is read and written is what the golden files keep.

mod support;

use serde_json::{Value, json};
use support::{Case, cases};
use vecscribe_text::docx::parse_docx;
use vecscribe_text::files::decode_text;
use vecscribe_text::formula::{self, Node, Place};
use vecscribe_text::latex::parse_latex;
use vecscribe_text::model::{Block, Figure, Kind};
use vecscribe_text::qr::read_qr;
use vecscribe_text::spreadsheet::{parse_csv, parse_ods, parse_xlsx};
use vecscribe_text::writer::to_markdown;
use vecscribe_text::{Format, golden, parse_text};

/// Cases whose source is a text and whose blocks are kept.
const TEXTS: usize = 282;
/// Cases that were read from a file, whose blocks and whose text are kept.
const FILES: usize = 32;

/// The text of a case and how it is written, if that is known.
fn source(case: &Case) -> Option<(&str, Format)> {
    let source = &case.json["case"]["source"];
    Some((source["text"].as_str()?, source["format"].as_str()?.parse().ok()?))
}

/// The answers differ; tells where.
fn difference(name: &str, got: &[Value], want: &[Value]) -> Option<String> {
    if got == want {
        return None;
    }
    let at = got.iter().zip(want).position(|(got, want)| got != want).unwrap_or(got.len().min(want.len()));
    let shown = |blocks: &[Value]| blocks.get(at).map_or_else(|| "nothing".to_owned(), Value::to_string);
    Some(format!("{name}, block {at}:\n   got {}\n  want {}", shown(got), shown(want)))
}

#[test]
fn texts_are_read_as_they_were() {
    let cases = cases();
    let mut compared = 0;
    let mut wrong = Vec::new();
    for case in &cases {
        let (Some((text, format)), Some(want)) = (source(case), &case.blocks) else { continue };
        let got: Vec<Value> = parse_text(text, format).expect("a text that is read").iter().map(golden::block).collect();
        wrong.extend(difference(&case.name, &got, want));
        compared += 1;
    }
    assert!(wrong.is_empty(), "{} of {compared} differ:\n{}", wrong.len(), wrong.join("\n"));
    assert!(compared >= TEXTS, "only {compared} cases were compared");
    println!("{compared} texts are equal");
}

/// The blocks of other files come from their golden JSON, which also proves that nothing in it is lost.
#[test]
fn files_are_written_as_they_were() {
    let mut compared = 0;
    for case in cases().iter().filter(|case| case.name.starts_with("document/")) {
        let (Some(kept), Some(want)) = (&case.blocks, case.json["answer"]["text"].as_array()) else { continue };
        let file = case.json["case"]["source"]["file"].as_str().unwrap_or_default();
        let blocks: Vec<Block> = kept.iter().map(support::block).collect();
        let written = golden_without_files(&blocks);
        assert_eq!(difference(&case.name, &written, &without_files(kept)), None);
        compared += 1;
        if file.ends_with(".md") || file.ends_with(".txt") {
            continue; // their text is the file
        }
        let want: Vec<&str> = want.iter().filter_map(Value::as_str).collect();
        assert_eq!(to_markdown(&blocks), want.join("\n"), "{}", case.name);
    }
    assert!(compared >= FILES, "only {compared} cases were compared");
}

/// "1,3-5" as `parse_page_list` reads it, for the cases, which are all well formed.
fn page_list(text: &str) -> Option<Vec<i64>> {
    if text.trim().is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for part in text.split(',') {
        let (first, last) = part.trim().split_once('-').unwrap_or((part.trim(), part.trim()));
        out.extend(first.parse::<i64>().expect("a page")..=last.parse::<i64>().expect("a page"));
    }
    Some(out)
}

#[test]
fn files_are_read_as_they_were() {
    let inputs = support::expected().parent().expect("the golden folder").join("inputs");
    let mut compared = 0;
    for case in cases().iter().filter(|case| case.name.starts_with("document/")) {
        let file = case.json["case"]["source"]["file"].as_str().unwrap_or_default();
        let ext = file.rsplit_once('.').map_or("", |(_, ext)| ext);
        if !matches!(ext, "xlsx" | "xlsm" | "ods" | "csv" | "tsv" | "docx") {
            continue;
        }
        let data = std::fs::read(inputs.join(file)).expect("an input");
        let pages = page_list(case.json["case"]["pages"].as_str().unwrap_or(""));
        let pages = pages.as_deref();
        let read = match ext {
            "ods" => parse_ods(&data, pages),
            "csv" | "tsv" => parse_csv(&decode_text(&data), ext == "tsv"),
            "docx" => parse_docx(&data),
            _ => parse_xlsx(&data, pages),
        };
        match (read, &case.blocks) {
            (Ok(blocks), Some(want)) => {
                let got: Vec<Value> = blocks.iter().map(golden::block).collect();
                let got = pictures_seen(&case.name, got, want);
                assert_eq!(difference(&case.name, &without_files(&got), &without_files(want)), None);
            }
            (Err(e), None) => {
                assert_eq!(
                    json!({"code": e.code(), "message": e.to_string(), "values": {}}),
                    case.json["answer"]["refused"],
                    "{}",
                    case.name
                );
            }
            (got, _) => panic!("{}: {got:?}", case.name),
        }
        compared += 1;
    }
    assert!(compared >= 16, "only {compared} files were compared");
    println!("{compared} files are equal");
}

/// Files the tests of the Python version read, recorded with what Python answered by tools/record_documents.py into
/// the folder `VECSCRIBE_RECORDED` names; nothing to do without it.
#[test]
fn recorded_files_are_read_as_python_read_them() {
    let Some(folder) = std::env::var_os("VECSCRIBE_RECORDED") else { return };
    let mut names: Vec<_> = std::fs::read_dir(&folder).expect("the folder").map(|e| e.expect("an entry").path()).collect();
    names.retain(|path| path.extension().is_some_and(|e| e == "json"));
    names.sort();
    let mut wrong = Vec::new();
    for path in &names {
        let case: Value = serde_json::from_str(&std::fs::read_to_string(path).expect("a case")).expect("JSON");
        // it lowers the limits of Python while it runs; crates/text/src/docx/tests.rs does the same with Rust's
        if case["test"].as_str().is_some_and(|test| test.starts_with("test_broken_relations_and_limits")) {
            continue;
        }
        if case["parser"] == "pdf" {
            continue; // crates/drawings/tests/documents.rs
        }
        let data = std::fs::read(path.with_extension("bin")).expect("its file");
        let pages: Option<Vec<i64>> = case["pages"].as_array().map(|p| p.iter().filter_map(Value::as_i64).collect());
        let read = match case["parser"].as_str() {
            Some("docx") => parse_docx(&data),
            Some("xlsx") => parse_xlsx(&data, pages.as_deref()),
            Some("ods") => parse_ods(&data, pages.as_deref()),
            _ => parse_csv(&String::from_utf8(data).expect("a text"), case["tabs"].as_bool().unwrap_or(false)),
        };
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let answer = &case["answer"];
        match (read, answer["blocks"].as_array()) {
            (Ok(blocks), Some(want)) => {
                let got: Vec<Value> = blocks.iter().map(golden::block).collect();
                let got = pictures_seen(&name, got, want);
                wrong.extend(difference(&name, &without_files(&got), &without_files(want)));
            }
            (Err(e), None) => {
                let refused = &answer["refused"];
                if refused["code"] != e.code() || refused["message"] != e.to_string().as_str() {
                    wrong.push(format!("{name}: refused as {} {:?}, Python: {refused}", e.code(), e.to_string()));
                }
            }
            (got, _) => wrong.push(format!("{name}: {:?}, Python: {answer}", got.map(|b| b.len()))),
        }
    }
    assert!(wrong.is_empty(), "{} of {} differ:\n{}", wrong.len(), names.len(), wrong.join("\n"));
    println!("{} recorded files are read as Python read them", names.len());
}

/// Python keeps a picture by what is seen on it, not by its file: the file of one that is no photo is held against
/// what it kept, a photo is left to those who decode it.
fn pictures_seen(name: &str, mut got: Vec<Value>, want: &[Value]) -> Vec<Value> {
    for (block, want) in got.iter_mut().zip(want) {
        let seen = &want["seen"];
        let Some(picture) = block.get_mut("picture").and_then(|picture| picture.as_object_mut()) else { continue };
        if seen.get("sha256").is_some() {
            let data = picture.remove("data");
            assert_eq!(data.as_ref(), Some(seen), "{name}: the file of a picture");
        } else if seen.get("grey_sha256").is_some() {
            picture.remove("data");
        }
    }
    got
}

fn golden_without_files(blocks: &[Block]) -> Vec<Value> {
    without_files(&blocks.iter().map(golden::block).collect::<Vec<_>>())
}

/// Without what only a decoder of pictures knows.
fn without_files(blocks: &[Value]) -> Vec<Value> {
    let mut blocks = blocks.to_vec();
    for block in &mut blocks {
        if let Value::Object(fields) = block {
            fields.remove("seen");
        }
    }
    blocks
}

#[test]
fn formulas_are_read_and_written_as_they_were() {
    let cases = cases();
    let case = cases.iter().find(|case| case.name == "parts/latex").expect("the case of formulas");
    let sources = case.json["case"]["sources"].as_array().expect("sources");
    let read = case.json["answer"]["read"].as_array().expect("answers");
    assert_eq!(sources.len(), read.len());
    for (source, want) in sources.iter().zip(read) {
        let formula = parse_latex(source.as_str().expect("a source"), Place::Line);
        let (text, tree) = (formula.text(), golden::row(&formula.tree));
        let got = json!({"text": text, "again": formula::latex(&Node::Row(formula.tree)), "tree": tree});
        assert_eq!(&got, want, "{source}");
        assert_eq!(golden::node(&support::node(&want["tree"])), want["tree"]);
    }
}

#[test]
fn another_format_is_refused_as_it_was() {
    let cases = cases();
    let formats = cases.iter().filter_map(|case| {
        let error = case.json["case"]["source"]["format"].as_str()?.parse::<Format>().err()?;
        Some((error, &case.json["answer"]["refused"]))
    });
    let refused: Vec<_> = formats.collect();
    assert!(!refused.is_empty());
    for (error, want) in refused {
        assert_eq!(json!({"code": error.code(), "message": error.to_string(), "values": {}}), *want);
    }
}

/// A block that is a QR code is refused when it is drawn; what its settings are refused for is known here.
#[test]
fn settings_of_codes_are_refused_as_they_were() {
    let mut refused = Vec::new();
    for case in cases() {
        let want = &case.json["answer"]["problems"];
        let Some((text, format)) = source(&case) else { continue };
        let blocks = parse_text(text, format).expect("a text that is read");
        let pictures = blocks.iter().filter_map(|block| match &block.kind {
            Kind::Picture(Figure::Picture(picture)) if picture.name.ends_with(".qr") => Some(picture),
            _ => None,
        });
        for error in pictures.filter_map(|picture| read_qr(&picture.data).err()) {
            let told = want.to_string() + &case.json["answer"]["refused"].to_string();
            assert!(told.contains(error.code()), "{}: {error:?} is not in {told}", case.name);
            let shown = Value::from(error.to_string()).to_string();
            assert!(told.contains(shown.trim_matches('"')), "{}: {error} is not in {told}", case.name);
            refused.push(error.code());
        }
    }
    println!("refused: {refused:?}");
    assert!(refused.contains(&"qr_setting"), "{refused:?}");
}
