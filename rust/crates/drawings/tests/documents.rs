//! PDF files read as the Python version read them: the golden cases `document/*` of a `.pdf` that is not traced.
//!
//! pdfium has to be found (`VECSCRIBE_PDFIUM`); without it nothing is compared.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use vecscribe_drawings::{DrawingOptions, draw_drawing, parse_pdf};
use vecscribe_text::golden;
use vecscribe_text::model::{Block, Figure, Kind};

fn golden_folder() -> PathBuf {
    env::var_os("VECSCRIBE_GOLDEN").map_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden").into(), PathBuf::from)
}

/// "1,3-5" as `parse_page_list` reads it, for the cases, which are all well formed.
fn page_list(text: &str) -> Option<Vec<i64>> {
    if text.trim().is_empty() {
        return None;
    }
    let mut out = Vec::new();
    for part in text.split(',') {
        match part.split_once('-') {
            Some((a, b)) => out.extend(a.trim().parse::<i64>().ok()?..=b.trim().parse::<i64>().ok()?),
            None => out.push(part.trim().parse().ok()?),
        }
    }
    Some(out)
}

/// What Python's golden file keeps of a picture of a PDF: its grey pixels, as Pillow makes them of red, green and blue.
fn seen(png_file: &[u8]) -> Value {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png_file));
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().expect("a PNG");
    let mut pixels = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut pixels).expect("its pixels");
    assert_eq!((info.color_type, info.bit_depth), (png::ColorType::Rgb, png::BitDepth::Eight));
    let grey: Vec<u8> = pixels[..info.buffer_size()]
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| ((u32::from(p[0]) * 19595 + u32::from(p[1]) * 38470 + u32::from(p[2]) * 7471 + 0x8000) >> 16) as u8)
        .collect();
    json!({"grey_sha256": golden::sha256(&grey), "height": info.height, "width": info.width})
}

/// A block as the golden files keep it: a picture by its grey pixels.
fn kept(name: &str, block: &Block) -> Value {
    let mut value = golden::block(block);
    if let Some(picture) = value.get_mut("picture").and_then(Value::as_object_mut)
        && let Some(data) = picture.remove("data")
    {
        let Kind::Picture(Figure::Picture(picture)) = &block.kind else { unreachable!("a picture") };
        assert!(data.is_object(), "{name}: a file of a picture");
        value["seen"] = seen(&picture.data);
    }
    value
}

fn difference(name: &str, got: &[Value], want: &[Value]) -> Option<String> {
    if got == want {
        return None;
    }
    let at = got.iter().zip(want).position(|(a, b)| a != b).unwrap_or(got.len().min(want.len()));
    let shown = |blocks: &[Value]| blocks.get(at).map_or_else(|| "nothing".to_owned(), Value::to_string);
    Some(format!("{name}, block {at} of {}/{}:\n   got {}\n  want {}", got.len(), want.len(), shown(got), shown(want)))
}

#[test]
fn pdf_files_are_read_as_they_were() {
    if let Err(e) = vecscribe_pdfium::pdfium() {
        eprintln!("not compared: {e}");
        return;
    }
    let expected = golden_folder().join("expected").join("document");
    let inputs = golden_folder().join("inputs");
    let mut names: Vec<PathBuf> =
        fs::read_dir(&expected).expect("the golden documents").map(|e| e.expect("an entry").path()).collect();
    names.sort();
    let mut compared = 0;
    let mut wrong = Vec::new();
    for path in names.iter().filter(|path| path.extension().is_some_and(|e| e == "json")) {
        let case: Value = serde_json::from_str(&fs::read_to_string(path).expect("a case")).expect("JSON");
        let file = case["case"]["source"]["file"].as_str().unwrap_or_default();
        if !file.ends_with(".pdf") || case["case"]["trace"].as_bool() == Some(true) {
            continue;
        }
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let data = fs::read(Path::new(&inputs).join(file)).expect("an input");
        let pages = page_list(case["case"]["pages"].as_str().unwrap_or(""));
        let read = parse_pdf(&data, pages.as_deref());
        let saved = fs::read_to_string(path.with_extension("blocks.jsonl")).ok();
        match (read, saved) {
            (Ok(blocks), Some(saved)) => {
                let want: Vec<Value> = saved.lines().map(|line| serde_json::from_str(line).expect("a block")).collect();
                let got: Vec<Value> = blocks.iter().map(|block| kept(&name, block)).collect();
                wrong.extend(difference(&name, &got, &want));
            }
            (Err(e), None) => {
                let got = json!({"code": e.code(), "message": e.to_string(), "values": {}});
                if got != case["answer"]["refused"] {
                    wrong.push(format!("{name}: got {got}, want {}", case["answer"]["refused"]));
                }
            }
            (got, saved) => wrong.push(format!("{name}: got {got:?}, kept {}", saved.is_some())),
        }
        compared += 1;
    }
    assert!(wrong.is_empty(), "{} of {compared} differ:\n{}", wrong.len(), wrong.join("\n"));
    assert!(compared >= 8, "only {compared} files were compared");
    println!("{compared} PDF files are read as Python read them");
}

/// PDF files the tests of the Python version read, recorded with what Python answered by tools/record_documents.py into
/// the folder `VECSCRIBE_RECORDED` names; nothing to do without it.
#[test]
fn recorded_pdf_files_are_read_as_python_read_them() {
    let Some(folder) = env::var_os("VECSCRIBE_RECORDED") else { return };
    if let Err(e) = vecscribe_pdfium::pdfium() {
        eprintln!("not compared: {e}");
        return;
    }
    let mut names: Vec<PathBuf> = fs::read_dir(&folder).expect("the folder").map(|e| e.expect("an entry").path()).collect();
    names.retain(|path| path.extension().is_some_and(|e| e == "json"));
    names.sort();
    let (mut compared, mut wrong) = (0, Vec::new());
    for path in &names {
        let case: Value = serde_json::from_str(&fs::read_to_string(path).expect("a case")).expect("JSON");
        if case["parser"] != "pdf" {
            continue;
        }
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let data = fs::read(path.with_extension("bin")).expect("its file");
        let pages: Option<Vec<i64>> = case["pages"].as_array().map(|p| p.iter().filter_map(Value::as_i64).collect());
        match (parse_pdf(&data, pages.as_deref()), case["answer"]["blocks"].as_array()) {
            (Ok(blocks), Some(want)) => {
                let got: Vec<Value> = blocks.iter().map(|block| kept(&name, block)).collect();
                wrong.extend(difference(&name, &got, want));
            }
            (Err(e), None) => {
                let want = &case["answer"]["refused"];
                if (json!(e.code()), json!(e.to_string())) != (want["code"].clone(), want["message"].clone()) {
                    wrong.push(format!("{name}: refused with {:?} {e}, want {want}", e.code()));
                }
            }
            (got, _) => wrong.push(format!("{name}: {got:?}, want {}", case["answer"])),
        }
        compared += 1;
    }
    assert!(wrong.is_empty(), "{} of {compared} differ:\n{}", wrong.len(), wrong.join("\n"));
    println!("{compared} recorded PDF files are read as Python read them");
}

/// The tags of a DXF file of R12: a line in a block, the block in itself or not, and an INSERT of it.
fn dxf(nested: bool) -> Vec<u8> {
    let insert = "0\nINSERT\n8\n0\n2\nA\n10\n5\n20\n0\n";
    let again = if nested { insert } else { "" };
    format!(
        "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n8\n0\n2\nA\n70\n0\n10\n0\n20\n0\n0\nLINE\n8\n0\n10\n0\n20\n0\n11\n10\n21\n10\n{again}\
         0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{insert}0\nENDSEC\n0\nEOF\n"
    )
    .into_bytes()
}

#[test]
fn a_dxf_block_in_itself_is_refused() {
    let library = vecscribe_fonts::FontLibrary::new(env::temp_dir().join("vecscribe-drawings-test-fonts"));
    let fonts = library.chain(Some(vecscribe_fonts::TECHNICAL_FONT)).expect("fonts");
    let options = DrawingOptions::build(&serde_json::Map::new()).expect("options");
    let read = |data: &[u8]| draw_drawing(data, "part.dxf", &options, fonts.iter().cloned(), (200.0, 200.0), 1);
    let drawn = read(&dxf(false)).map(|d| d.strokes.len()).map_err(|e| e.to_string());
    assert_eq!(drawn, Ok(1));
    let refused = read(&dxf(true)).map(|d| d.strokes.len()).map_err(|e| e.to_string());
    assert_eq!(refused, Err("cannot draw the DXF: RecursionError: maximum recursion depth exceeded".to_owned()));
}
