//! Laying a note out, away from the window: a text, a document, a photo or a drawing on the sheets of the plotter.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Map, Value};
use vecscribe_drawings::{DrawingOptions, Keep, Lettering, file_as_text, is_drawing};
use vecscribe_fonts::{FontLibrary, StrokeFont, TECHNICAL_FONT};
use vecscribe_geometry::in_parallel;
use vecscribe_layout::{Element, ElementKind, HandStyle, HandStyleData, Part, Pens, SheetSpec, SheetSpecData};
use vecscribe_machine::geometry::Order;
use vecscribe_machine::pens::SheetPens;
use vecscribe_machine::plotting::{Program, make_program_with_pens};
use vecscribe_machine::profile::{MachineProfile, ProfileStore};
use vecscribe_notes::{
    FileOptions, Note, NoteError, NoteOptions, note_from_drawing, note_from_file, note_from_text, parse_page_list,
};
use vecscribe_paper::{How, Ink, Ruling};
use vecscribe_photos::{Mode, PhotoOptions};
use vecscribe_text::Format;
use vecscribe_text::error::{DocumentError, ErrorValue};
use vecscribe_text::model::{Align, Picture};

use crate::frames::{Frame, Word};
use crate::pictures::PictureStore;

/// A point of a stroke on the sheet, in millimetres from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mm {
    pub x: f32,
    pub y: f32,
}

/// What the pen draws without being lifted.
pub type Stroke = Vec<Mm>;

/// A stroke of the plotter as the window draws it.
pub fn to_mm(stroke: &vecscribe_geometry::Stroke) -> Stroke {
    stroke.iter().map(|p| Mm { x: p.x as f32, y: p.y as f32 }).collect()
}

/// The strokes of every sheet as they go to the plotter, to the last bit.
pub type Sheets = Vec<Vec<vecscribe_geometry::Stroke>>;

/// Whether two notes look the same in the window.
pub fn look_alike(a: &Sheets, b: &Sheets) -> bool {
    let near =
        |p: &vecscribe_geometry::Point, q: &vecscribe_geometry::Point| p.x as f32 == q.x as f32 && p.y as f32 == q.y as f32;
    let stroke = |s: &vecscribe_geometry::Stroke, t: &vecscribe_geometry::Stroke| {
        s.len() == t.len() && s.iter().zip(t).all(|(p, q)| near(p, q))
    };
    let sheet = |(a, b): (&Vec<_>, &Vec<_>)| a.len() == b.len() && a.iter().zip(b).all(|(s, t)| stroke(s, t));
    a.len() == b.len() && a.iter().zip(b).all(sheet)
}

/// What is laid out.
#[derive(Debug, Clone)]
pub enum Source {
    /// The text of the editor.
    Text { text: String, format: Format },
    /// A file that was dropped on the window: a document, a photo or a drawing.
    File {
        name: String,
        data: Arc<Vec<u8>>,
        /// Of a PDF or a book, as "1,3-5"; empty for all.
        pages: String,
        /// Whether the pictures of a document are drawn.
        pictures: bool,
        /// What is done with a PDF.
        mode: PdfMode,
        /// How a photo is drawn.
        photo: PhotoOptions,
        /// How a drawing is drawn.
        drawing: DrawingOptions,
        /// Where a photo or a drawing was moved to: its left edge and its top, mm; else it is in the middle.
        place: Option<(f64, f64)>,
    },
}

/// Everything a layout depends on.
#[derive(Debug, Clone)]
pub struct Asked {
    pub home: PathBuf,
    pub source: Source,
    pub sheet: String,
    pub overrides: Map<String, Value>,
    pub style: Map<String, Value>,
    pub font: Option<String>,
    pub from_zero: bool,
}

/// Why a note was not laid out: the code the page translates, its values, and the English text.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    pub code: String,
    pub values: Map<String, Value>,
    pub message: String,
}

/// A note laid out, as much of it as the window shows.
#[derive(Debug, Clone)]
pub struct Laid {
    pub sheets: Arc<Sheets>,
    /// What every stroke of them belongs to.
    pub parts: Arc<Vec<Vec<Part>>>,
    pub width: f32,
    pub height: f32,
    /// What the carriage gets to: left, top, right, bottom.
    pub reach: [f32; 4],
    /// The grid of the paper: cell, first vertical, first horizontal.
    pub grid: (f32, f32, f32),
    pub missing: Vec<String>,
    pub left_out: Vec<(String, usize)>,
    pub problems: Vec<Refusal>,
    /// Of a drawing.
    pub scale: Option<f64>,
    /// Of a photo drawn "auto": the way that was chosen.
    pub mode: Option<Mode>,
    /// What can be stretched on the sheets: what the text says, and a photo that is the whole note.
    pub frames: Vec<Frame>,
    /// Where every word was written.
    pub words: Vec<Word>,
    /// The lines of the text every block comes from.
    pub places: Vec<std::ops::Range<usize>>,
    /// The left and the right edge of the text on every sheet, mm.
    pub columns: Vec<[f64; 2]>,
    /// The text laid out, if it was the editor's: the frames stand in it.
    pub text: Option<String>,
}

/// A picture a text mentions by name, from the pictures the program keeps.
pub fn picture(home: &Path, name: &str) -> Option<Vec<u8>> {
    PictureStore::new(home).get(name)
}

fn refusal(e: &NoteError) -> Refusal {
    match e {
        NoteError::Drawing(d) => Refusal { code: d.code.clone(), values: d.values.clone(), message: e.to_string() },
        NoteError::Photo(p) => Refusal { code: p.code.clone().unwrap_or_default(), values: Map::new(), message: e.to_string() },
        NoteError::Document(d) => document_refusal(d),
        _ => plain(e.to_string()),
    }
}

/// Why a file was not read: the code of the refusal, else what its name tells; the page has English words only there.
fn file_refusal(name: &str, e: &DocumentError) -> Refusal {
    let mut refusal = document_refusal(e);
    if refusal.code.is_empty() {
        let ext = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let code = match ext.as_str() {
            "heic" | "heif" => "photo_heic",
            _ if refusal.message.starts_with("unsupported file type") => "file_unknown",
            _ => "file_broken",
        };
        code.clone_into(&mut refusal.code);
        let shown = if ext.is_empty() { name.to_owned() } else { ext.to_uppercase() };
        refusal.values.insert("ext".to_owned(), shown.into());
    }
    refusal
}

/// Whether nothing chosen in the window can make the file readable.
pub fn hopeless(refusal: &Refusal) -> bool {
    matches!(refusal.code.as_str(), "photo_heic" | "file_unknown" | "file_broken" | "file_old")
}

fn page_list(pages: &str) -> Result<Option<Vec<i64>>, Refusal> {
    parse_page_list(pages).map_err(|e| Refusal { code: "bad_pages".to_owned(), ..document_refusal(&e) })
}

fn document_refusal(e: &DocumentError) -> Refusal {
    let values = e.values().into_iter().map(|(name, value)| {
        let value = match value {
            ErrorValue::Text(text) => Value::from(text),
            ErrorValue::Number(n) => Value::from(n),
        };
        (name.to_owned(), value)
    });
    // a `DocumentError` without a code of its own has none for the page either
    let code = Some(e.code()).filter(|&code| code != "DocumentError").unwrap_or_default();
    Refusal { code: code.to_owned(), values: values.collect(), message: e.to_string() }
}

/// `Studio.photo_text`: what is written on a photo, turned clockwise so many degrees, to be corrected before it is
/// written again.
pub fn photo_text(data: &[u8], rotate: i32) -> Result<String, Refusal> {
    vecscribe_photos::read_photo(data, rotate).map_err(|e| read_refusal(&e))
}

/// `Studio.picture_text`: what is written on a kept picture, as Markdown that may stand in its place.
pub fn picture_text(home: &Path, name: &str, rotate: i32) -> Result<String, Refusal> {
    let data = picture(home, name).ok_or_else(|| Refusal {
        code: "no_picture".to_owned(),
        values: Map::new(),
        message: format!("no such picture: {name}"),
    })?;
    let read = photo_text(&data, rotate)?;
    let blocks = vecscribe_text::parse_text(&read, Format::Plain).map_err(|e| document_refusal(&e))?;
    Ok(vecscribe_text::writer::to_markdown(&blocks))
}

fn read_refusal(e: &vecscribe_photos::ReadError) -> Refusal {
    let mut values = Map::new();
    values.insert("why".to_owned(), Value::from(e.why.clone()));
    Refusal { code: e.code.clone(), values, message: e.message.clone() }
}

/// `Studio.file_text`: a file as a text to be edited, and how that text is written; its pictures are kept with the
/// others when they are wanted.
pub fn file_text(home: &Path, name: &str, data: &[u8], pages: &str, pictures: bool) -> Result<(String, Format), Refusal> {
    let pages = page_list(pages)?;
    let store = PictureStore::new(home);
    let mut add = |picture: &Picture| store.add(&picture.name, &picture.data);
    let keep: Option<Keep<'_>> = if pictures { Some(&mut add) } else { None };
    file_as_text(data, name, pages.as_deref(), keep).map_err(|e| file_refusal(name, &e))
}

fn plain(message: impl Into<String>) -> Refusal {
    Refusal { code: String::new(), values: Map::new(), message: message.into() }
}

/// Lays a note out as `Studio.note_text` and `Studio.note_file` of Python do.
pub fn lay(asked: &Asked) -> Result<Laid, Refusal> {
    let library = FontLibrary::new(asked.home.join("fonts"));
    let profile = ProfileStore::new(asked.home.join("profile.json")).get().unwrap_or_else(|_| MachineProfile::default());
    let mut overrides = asked.overrides.clone();
    overrides.insert("from_zero".to_owned(), asked.from_zero.into());
    let options = |font: Option<&str>| -> Result<NoteOptions, Refusal> {
        let fonts = library.chain(font).map_err(|e| plain(e.to_string()))?;
        let technical = library.chain(Some(TECHNICAL_FONT)).map_err(|e| plain(e.to_string()))?;
        NoteOptions::build(&asked.sheet, &overrides, &asked.style, fonts, &profile, technical).map_err(|e| refusal(&e))
    };
    let mut note = match &asked.source {
        Source::Text { text, format } => {
            let options = options(asked.font.as_deref())?;
            note_from_text(text, *format, &options, &|name| picture(&asked.home, name))
        }
        Source::File { name, data, pages, mode, drawing, .. } if is_drawing(name, *mode == PdfMode::Drawing) => {
            let pages = page_list(pages)?;
            let page = pages.and_then(|pages| pages.first().copied()).unwrap_or(1);
            let font = if drawing.lettering == Lettering::Technical { Some(TECHNICAL_FONT) } else { asked.font.as_deref() };
            note_from_drawing(data, name, drawing, &options(font)?, usize::try_from(page).unwrap_or(1))
        }
        Source::File { name, data, pages, pictures, mode, photo, .. } => {
            let pages = page_list(pages)?;
            let trace = *mode == PdfMode::Trace;
            let asked_file = FileOptions { pages, pictures: *pictures, trace, photo: *photo, drawing: None };
            let options = options(asked.font.as_deref())?;
            note_from_file(data, name, &options, &asked_file, &|name| picture(&asked.home, name))
        }
    }
    .map_err(|e| match (&e, &asked.source) {
        (NoteError::Document(why), Source::File { name, .. }) => file_refusal(name, why),
        _ => refusal(&e),
    })?;
    let text = match &asked.source {
        Source::Text { text, .. } => Some(text.clone()),
        Source::File { name, mode, place, .. } => {
            if is_drawn(name, *mode) {
                frame_drawing(&mut note);
            }
            if let Some(place) = place {
                put_whole(&mut note, *place);
            }
            None
        }
    };
    Ok(laid(note, text))
}

/// A drawing that is the whole note gets a frame around its strokes, to be moved by.
fn frame_drawing(note: &mut Note) {
    let points = || note.sheets.iter().flatten().flatten();
    let least = |of: fn(&vecscribe_geometry::Point) -> f64| points().map(of).reduce(f64::min);
    let most = |of: fn(&vecscribe_geometry::Point) -> f64| points().map(of).reduce(f64::max);
    let (Some(x), Some(y), Some(right), Some(bottom)) = (least(|p| p.x), least(|p| p.y), most(|p| p.x), most(|p| p.y)) else {
        return;
    };
    let (width, height) = (right - x, bottom - y);
    note.elements.push(Element {
        kind: ElementKind::Drawing,
        sheet: 0,
        block: 0,
        x,
        y,
        width,
        height,
        align: Align::Center,
        least: width,
        most: width,
        tallest: height,
        columns: Vec::new(),
        scale: 1.0,
        free: false,
        began: false,
        goes_on: false,
    });
}

/// Moves the photo or the drawing that is the whole note, as far as the pen gets.
fn put_whole(note: &mut Note, (x, y): (f64, f64)) {
    let [left, top, right, bottom] = note.reach();
    let whole = |e: &&mut Element| matches!(e.kind, ElementKind::Photo | ElementKind::Drawing);
    let Some(e) = note.elements.iter_mut().find(whole) else { return };
    let (x, y) = (x.min(right - e.width).max(left), y.min(bottom - e.height).max(top));
    let (dx, dy) = (x - e.x, y - e.y);
    (e.x, e.y, e.free) = (x, y, true);
    for p in note.sheets.iter_mut().flatten().flatten() {
        // what stood at the very edge stays on it
        (p.x, p.y) = ((p.x + dx).clamp(left, right), (p.y + dy).clamp(top, bottom));
    }
}

/// The strip a font sample is written on, mm: as wide as a line of a notebook, two lines high.
pub const SAMPLE: (f32, f32) = (150.0, 26.0);

/// A text in one font, for choosing a font by its look.
#[derive(Debug, Clone)]
pub struct Sample {
    /// The font.
    pub id: String,
    /// On a strip of [`SAMPLE`].
    pub strokes: Vec<Stroke>,
}

/// `Studio.font_samples`: `text` in each of the fonts `ids`, small, on a strip of blank paper; a font that cannot be
/// read is left out. Ten fonts take a few milliseconds.
pub fn font_samples(home: &Path, ids: &[String], text: &str) -> Vec<Sample> {
    let library = FontLibrary::new(home.join("fonts"));
    let one = |id: &String| -> Option<Sample> {
        Some(Sample { id: id.clone(), strokes: written_on_strip(library.chain(Some(id)).ok()?, text)? })
    };
    ids.iter().filter_map(one).collect()
}

/// `text` in a font that is not kept yet, on the same strip.
pub fn sample_of(font: StrokeFont, text: &str) -> Option<Vec<Stroke>> {
    // the letters it has not come from the program's own fonts, as they will when it is kept
    let rest = FontLibrary::new(PathBuf::new()).chain(None).ok()?;
    written_on_strip(std::iter::once(Arc::new(font)).chain(rest).collect(), text)
}

/// Lays a text out on a strip of [`SAMPLE`].
fn written_on_strip(fonts: Vec<Arc<StrokeFont>>, text: &str) -> Option<Vec<Stroke>> {
    let text: String = text.chars().take(200).collect();
    let (width, height) = SAMPLE;
    let sheet = SheetSpecData {
        name: "sample".to_owned(),
        width: f64::from(width),
        height: f64::from(height),
        cell: 0.0,
        line_step: 10.0,
        left: 3.0,
        right: 3.0,
        top: 2.0,
        bottom: 2.0,
        ..SheetSpecData::default()
    };
    let style = HandStyleData { x_height: 3.0, indent: 0.0, hyphenate: false, ..HandStyleData::default() };
    let (sheet, style) = (SheetSpec::new(sheet).ok()?, HandStyle::new(style).ok()?);
    let options = NoteOptions { sheet, style, fonts, technical: Vec::new() };
    let note = note_from_text(&text, Format::Plain, &options, &|_| None).ok()?;
    Some(note.sheets.first().map(|sheet| sheet.iter().map(to_mm).collect()).unwrap_or_default())
}

/// What a sheet takes, as the page's facts under the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Facts {
    /// How often the pen goes down.
    pub strokes: usize,
    /// How long it takes, s.
    pub seconds: f64,
    /// How often another pen is asked for.
    pub changes: usize,
}

/// The program of strokes as the plotter would get it, with the profile kept in `home`; none when they cannot be
/// written (beyond the reach, no size).
fn program(
    home: &Path,
    strokes: &[vecscribe_geometry::Stroke],
    pens: &SheetPens,
    (width, height): (f64, f64),
) -> Result<Program, String> {
    make_program_with_pens(strokes, pens, None, width, height, &profile_of(home), Order::Best).map_err(|e| e.to_string())
}

/// The profile kept in `home`, else the usual one.
fn profile_of(home: &Path) -> MachineProfile {
    ProfileStore::new(home.join("profile.json")).get().unwrap_or_default()
}

/// What writing the strokes takes; none when they cannot be written.
pub fn facts(home: &Path, strokes: &[vecscribe_geometry::Stroke], pens: &SheetPens, size: (f64, f64)) -> Option<Facts> {
    if strokes.is_empty() {
        return None;
    }
    let program = program(home, strokes, pens, size).ok()?;
    let report = program.report();
    Some(Facts { strokes: report.strokes, seconds: report.seconds, changes: report.stops })
}

/// What every sheet of a note takes, and what it was found for.
#[derive(Debug)]
pub struct Timed {
    sheets: Arc<Sheets>,
    parts: Arc<Vec<Vec<Part>>>,
    size: (f64, f64),
    profile: MachineProfile,
    pens: Pens,
    /// s; none: the sheet cannot be written.
    seconds: Vec<Option<f64>>,
}

impl Timed {
    /// All the sheets together, s; none when one of them cannot be written.
    pub fn total(&self) -> Option<f64> {
        self.seconds.iter().copied().sum()
    }

    /// What was found for a sheet, if it is still that sheet.
    fn known(&self, n: usize, strokes: &[vecscribe_geometry::Stroke], parts: Option<&Vec<Part>>) -> Option<Option<f64>> {
        let same = self.parts.get(n) == parts && self.sheets.get(n).is_some_and(|of| *of == strokes);
        same.then(|| self.seconds[n])
    }
}

/// What all the sheets take; none when they are no longer `wanted`: a note is laid out anew as it is written, and the
/// sheets of before are not worth the processors' time. Nor are those that were timed `before` and have not changed.
pub fn total(
    home: &Path,
    (sheets, parts): (&Arc<Sheets>, &Arc<Vec<Vec<Part>>>),
    pens: &Pens,
    size: (f64, f64),
    before: Option<&Timed>,
    wanted: impl Fn() -> bool + Sync,
) -> Option<Timed> {
    let profile = profile_of(home);
    let before = before.filter(|t| t.size == size && t.profile == profile && t.pens == *pens);
    let seconds = in_parallel(sheets.len(), |i| {
        if let Some(known) = before.and_then(|t| t.known(i, &sheets[i], parts.get(i))) {
            return known;
        }
        if sheets[i].is_empty() {
            return Some(0.0);
        }
        if !wanted() {
            return None;
        }
        let pens = vecscribe_notes::pens_of(parts.get(i).map_or(&[][..], Vec::as_slice), pens);
        let made = make_program_with_pens(&sheets[i], &pens, None, size.0, size.1, &profile, Order::Best);
        made.ok().map(|p| p.report().seconds)
    });
    wanted().then(|| Timed { sheets: Arc::clone(sheets), parts: Arc::clone(parts), size, profile, pens: pens.clone(), seconds })
}

/// Puts the program of the strokes in `folder` as `sheet-N.gcode`, beside the files that are there already as a
/// browser keeps its downloads: `sheet-1 (2).gcode` and so on.
pub fn save_gcode(
    home: &Path,
    folder: &Path,
    strokes: &[vecscribe_geometry::Stroke],
    pens: &SheetPens,
    size: (f64, f64),
    page: usize,
) -> Result<PathBuf, String> {
    let program = program(home, strokes, pens, size)?;
    put_new(folder, &format!("sheet-{}", page + 1), "gcode", program.gcode().as_bytes())
}

/// Puts all the sheets of the note as one PDF in `folder`, named as the note, in the colours of the pens.
pub fn save_pdf(folder: &Path, title: &str, laid: &Laid, pens: &Pens) -> Result<PathBuf, String> {
    let (cell, x, y) = laid.grid;
    let ruling = (cell > 0.0).then(|| Ruling::Squares { cell: cell.into(), x: x.into(), y: y.into() });
    let used = pens.used();
    // the strokes of every pen by themselves, when there are several
    let apart = |sheet: usize| -> Vec<Vec<vecscribe_geometry::Stroke>> {
        let (strokes, parts) = (&laid.sheets[sheet], &laid.parts[sheet]);
        let of = |pen| strokes.iter().zip(parts).filter(move |(_, part)| pens.of(**part) == pen).map(|(s, _)| s.clone());
        used.iter().map(|&pen| of(pen).collect()).collect()
    };
    let several: Vec<_> = if used.len() > 1 { (0..laid.sheets.len()).map(apart).collect() } else { Vec::new() };
    let written = |sheet: usize| match several.get(sheet) {
        Some(apart) => used.iter().zip(apart).map(|(&pen, strokes)| (pen, strokes.as_slice())).collect(),
        None => vec![(used[0], laid.sheets[sheet].as_slice())],
    };
    let ink = |(pen, strokes)| Ink { strokes, colour: Some(pens.look(pen).colour) };
    let on_paper = |sheet| vecscribe_paper::Sheet {
        width: laid.width.into(),
        height: laid.height.into(),
        ink: written(sheet).into_iter().map(ink).collect(),
        ruling,
        margin: None,
    };
    let sheets: Vec<_> = (0..laid.sheets.len()).map(on_paper).collect();
    put_new(folder, &file_stem(title), "pdf", &vecscribe_paper::pdf(&sheets, &How { title, ..How::default() }))
}

/// A name for a file made out of the title of a note, on every system; `sheets` when nothing is left of it.
fn file_stem(title: &str) -> String {
    let kept: String = title.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { ' ' } else { c }).collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    let stem: String = words.join(" ").chars().take(80).collect();
    let stem = stem.trim_matches(['.', ' ']);
    // names of devices, which Windows does not give to files
    let first = stem.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&first.as_str())
        || ["COM", "LPT"].iter().any(|d| first.strip_prefix(d).is_some_and(|n| n.chars().count() == 1));
    if stem.is_empty() || device { "sheets".to_owned() } else { stem.to_owned() }
}

/// Writes a new file into the folder; one of that name is left, and the new one is numbered.
pub fn put_new(folder: &Path, stem: &str, ext: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    for n in 1..10_000 {
        let path = folder.join(if n == 1 { format!("{stem}.{ext}") } else { format!("{stem} ({n}).{ext}") });
        let mut file = match std::fs::File::create_new(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        };
        if let Err(e) = file.write_all(bytes) {
            drop(file);
            let _ = std::fs::remove_file(&path); // half a file is no use
            return Err(e.to_string());
        }
        return Ok(path);
    }
    Err("too many files".to_owned())
}

/// The folder of downloads, where a browser would have put the G-code of the page.
pub fn downloads() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    match home {
        Some(home) if home.join("Downloads").is_dir() => home.join("Downloads"),
        Some(home) => home,
        None => std::env::temp_dir(),
    }
}

/// What becomes of a file dropped on the window: a text goes to the editor, any other is laid out as it is (and
/// refused there when nobody reads it).
pub fn kind_of(name: &str) -> Dropped {
    let lower = name.to_lowercase();
    if lower.ends_with(".md") || lower.ends_with(".markdown") {
        Dropped::Text(Format::Markdown)
    } else if lower.ends_with(".txt") || lower.ends_with(".text") {
        Dropped::Text(Format::Plain)
    } else if [".ttf", ".otf", ".ttc", ".otc"].iter().any(|end| lower.ends_with(end)) {
        Dropped::Font
    } else if lower.ends_with(".zip") {
        Dropped::Backup
    } else {
        Dropped::Drawn
    }
}

/// Whether a file is a photo, drawn on a sheet of its own.
pub fn is_photo(name: &str) -> bool {
    vecscribe_notes::is_photo(name)
}

/// Whether a file is taken as a drawing.
pub fn is_drawn(name: &str, mode: PdfMode) -> bool {
    is_drawing(name, mode == PdfMode::Drawing)
}

/// Whether a file is a document whose text can be edited: not a photo, nor a drawing.
pub fn has_text(name: &str, mode: PdfMode) -> bool {
    !vecscribe_notes::is_photo(name) && !is_drawing(name, mode == PdfMode::Drawing)
}

/// Whether pages or sheets of a file can be chosen: a PDF, or a book.
pub fn has_pages(name: &str) -> Option<Pages> {
    let lower = name.to_lowercase();
    if lower.ends_with(".pdf") {
        Some(Pages::Pdf)
    } else if [".xlsx", ".xlsm", ".ods"].iter().any(|e| lower.ends_with(e)) {
        Some(Pages::Book)
    } else {
        None
    }
}

/// What is done with a PDF, as the page's `pdfMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PdfMode {
    /// Its text is written again by hand.
    #[default]
    Text,
    /// Its pages are copied as they look.
    Trace,
    /// Its lines are taken as a drawing.
    Drawing,
}

impl PdfMode {
    pub const ALL: [Self; 3] = [Self::Text, Self::Trace, Self::Drawing];

    /// The word of the page for it.
    pub fn key(self) -> &'static str {
        match self {
            Self::Text => "pdfRewrite",
            Self::Trace => "pdfTrace",
            Self::Drawing => "pdfDrawing",
        }
    }
}

/// What the pages of a file are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pages {
    /// Of a PDF.
    Pdf,
    /// The sheets of a book.
    Book,
}

/// Whether a file has pictures of its own that may be left out: Word, and a PDF whose text is written again.
pub fn has_pictures(name: &str, mode: PdfMode) -> bool {
    let lower = name.to_lowercase();
    lower.ends_with(".docx") || (lower.ends_with(".pdf") && mode == PdfMode::Text)
}

/// What becomes of a file dropped on the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dropped {
    /// A document, a photo or a drawing: laid out as it is.
    Drawn,
    /// A text: put in the editor.
    Text(Format),
    /// A TTF or OTF font: traced into the user's fonts.
    Font,
    /// Perhaps a backup: looked into, and nothing more without a word of the person.
    Backup,
}

fn laid(mut note: Note, text: Option<String>) -> Laid {
    let sheets = Arc::new(std::mem::take(&mut note.sheets));
    let parts = Arc::new(std::mem::take(&mut note.parts));
    let count = sheets.len();
    let places = text.as_ref().map(|_| note.places.as_slice());
    // a document opened on its own has blocks too, but no text to change: only what is the whole note is moved there
    let whole = |f: &Frame| matches!(f.kind, ElementKind::Photo | ElementKind::Drawing);
    let frames = note.elements.iter().map(|e| Frame::of(e, places)).filter(|f| f.lines.is_some() || whole(f));
    let words =
        note.words.iter().map(|w| Word { sheet: w.sheet, block: w.block, x: w.x, y: w.y, width: w.width, text: w.text.clone() });
    let s = &note.spec;
    let [x0, y0, x1, y1] = note.reach();
    Laid {
        sheets,
        parts,
        width: s.width as f32,
        height: s.height as f32,
        reach: [x0 as f32, y0 as f32, x1 as f32, y1 as f32],
        grid: (s.cell as f32, s.grid_x as f32, s.grid_y as f32),
        missing: note.missing.clone(),
        left_out: note.left_out.clone(),
        problems: note
            .problems
            .iter()
            .map(|p| Refusal { code: p.code.clone(), values: p.values.clone(), message: p.message.clone() })
            .collect(),
        scale: note.scale,
        mode: note.mode,
        frames: frames.collect(),
        words: words.collect(),
        places: note.places.clone(),
        columns: (0..count)
            .map(|sheet| {
                let (from, to) = s.margins(sheet);
                [from, s.width - to]
            })
            .collect(),
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(text: &str) -> Asked {
        let home = std::env::temp_dir().join(format!("vecscribe-app-test-{}", std::process::id()));
        Asked {
            home,
            source: Source::Text { text: text.to_owned(), format: Format::Markdown },
            sheet: "notebook".to_owned(),
            overrides: Map::new(),
            style: Map::new(),
            font: None,
            from_zero: true,
        }
    }

    #[test]
    fn a_sheet_has_facts_and_its_gcode_is_kept_beside_the_others() {
        let asked = asked("Закон Ома");
        let laid = lay(&asked).expect("laid out");
        let size = (f64::from(laid.width), f64::from(laid.height));
        let one = SheetPens::default();
        let first_sheet = facts(&asked.home, &laid.sheets[0], &one, size).expect("a sheet that can be written");
        assert!(first_sheet.strokes > 3 && first_sheet.seconds > 1.0, "{first_sheet:?}");
        assert_eq!(facts(&asked.home, &[], &one, size), None);
        let mut pens = Pens::default();
        let of = (&laid.sheets, &laid.parts);
        let all = total(&asked.home, of, &pens, size, None, || true).expect("all sheets");
        assert!(total(&asked.home, of, &pens, size, None, || false).is_none(), "no longer wanted");
        assert!((all.total().expect("written") - first_sheet.seconds).abs() < 1e-9);
        // another pen for the text is one more thing to do on the sheet, but only when there is something to write before
        pens.give(Part::Text, 2);
        let last = |of: &[Part]| vecscribe_notes::pens_of(of, &pens);
        let mut parts = vec![Part::Heading; laid.sheets[0].len()];
        parts[3..].fill(Part::Text);
        let two = facts(&asked.home, &laid.sheets[0], &last(&parts), size).expect("two pens");
        assert_eq!((first_sheet.changes, two.changes, two.strokes), (0, 1, first_sheet.strokes));
        let folder = asked.home.join("downloads");
        let _ = std::fs::remove_dir_all(&folder);
        let first = save_gcode(&asked.home, &folder, &laid.sheets[0], &one, size, 0).expect("saved");
        let second = save_gcode(&asked.home, &folder, &laid.sheets[0], &one, size, 0).expect("saved again");
        assert_eq!(first.file_name().and_then(|n| n.to_str()), Some("sheet-1.gcode"));
        assert_eq!(second.file_name().and_then(|n| n.to_str()), Some("sheet-1 (2).gcode"));
        let gcode = std::fs::read_to_string(&first).expect("read");
        assert!(gcode.contains("G1") && gcode == std::fs::read_to_string(&second).expect("read"));
        let far = vec![vec![vecscribe_geometry::Point { x: 5000.0, y: 5.0 }, vecscribe_geometry::Point { x: 5010.0, y: 5.0 }]];
        assert!(save_gcode(&asked.home, &folder, &far, &one, size, 0).is_err(), "beyond the sheet");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn only_the_sheets_that_changed_are_timed_again() {
        let asked = asked("Закон Ома");
        let laid = lay(&asked).expect("laid out");
        let size = (f64::from(laid.width), f64::from(laid.height));
        let sheet = laid.sheets[0].clone();
        let pens = Pens::default();
        let timed = |sheets: Sheets, size, before| {
            let parts = sheets.iter().map(|s| vec![Part::Text; s.len()]).collect();
            total(&asked.home, (&Arc::new(sheets), &Arc::new(parts)), &pens, size, before, || true).expect("timed")
        };
        let mut before = timed(vec![sheet.clone(), sheet.clone()], size, None);
        assert_eq!(before.seconds[0], before.seconds[1]);
        before.seconds[0] = Some(1.0); // a mark: what is known is not asked again
        let shorter = sheet[1..].to_vec();
        let after = timed(vec![sheet.clone(), shorter.clone(), sheet.clone()], size, Some(&before));
        assert_eq!(after.seconds, [Some(1.0), timed(vec![shorter], size, None).seconds[0], before.seconds[1]]);
        assert_eq!(after.total(), after.seconds.iter().copied().sum());
        let wider = timed(vec![sheet.clone()], (size.0 + 10.0, size.1), Some(&before));
        assert_ne!(wider.seconds, [Some(1.0)], "a sheet of another size is another sheet");
        let far = vec![vec![vecscribe_geometry::Point { x: 5000.0, y: 5.0 }, vecscribe_geometry::Point { x: 5010.0, y: 5.0 }]];
        assert_eq!(timed(vec![sheet, far], size, Some(&before)).total(), None, "one that cannot be written");
    }

    #[test]
    fn notes_look_alike_by_what_is_seen_of_them() {
        let point = |x: f64| vecscribe_geometry::Point { x, y: 2.0 };
        let note = vec![vec![vec![point(1.0), point(3.0)]], vec![]];
        let nearly = vec![vec![vec![point(1.0 + 1e-12), point(3.0)]], vec![]];
        assert!(look_alike(&note, &nearly) && note != nearly);
        for other in
            [vec![note[0].clone()], vec![vec![vec![point(1.0)]], vec![]], vec![vec![vec![point(1.0), point(3.1)]], vec![]]]
        {
            assert!(!look_alike(&note, &other));
        }
    }

    #[test]
    fn a_text_is_laid_out_on_its_sheet() {
        let laid = lay(&asked("Закон Ома\n\n$U = IR$")).expect("laid out");
        assert_eq!(laid.sheets.len(), 1);
        assert!(laid.sheets[0].len() > 10);
        assert!(laid.width > 100.0 && laid.height > 100.0);
        assert!(laid.missing.is_empty());
    }

    #[test]
    fn every_font_writes_its_sample() {
        let a = asked("");
        let ids: Vec<String> = FontLibrary::new(a.home.join("fonts")).list().into_iter().map(|f| f.id).collect();
        assert!(ids.len() >= 5, "{ids:?}");
        let started = std::time::Instant::now();
        let samples = font_samples(&a.home, &ids, "Съешь ещё этих мягких булок 0123456789");
        let took = started.elapsed();
        assert_eq!(samples.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), ids, "every font, in order");
        let (width, height) = SAMPLE;
        for sample in &samples {
            let points = sample.strokes.iter().flatten();
            assert!(sample.strokes.len() > 20, "{}: {} strokes", sample.id, sample.strokes.len());
            assert!(points.clone().all(|p| (0.0..=width).contains(&p.x) && (0.0..=height).contains(&p.y)), "{}", sample.id);
        }
        let first: Vec<f32> = samples[0].strokes.iter().flatten().map(|p| p.x).collect();
        let second: Vec<f32> = samples[1].strokes.iter().flatten().map(|p| p.x).collect();
        assert_ne!(first, second, "each in its own font");
        assert!(font_samples(&a.home, &["no such font".to_owned()], "a").is_empty());
        eprintln!("{} samples in {took:?}", samples.len());
    }

    #[test]
    fn a_photo_is_drawn() {
        let golden = std::env::var_os("VECSCRIBE_GOLDEN")
            .map_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden").into(), PathBuf::from);
        let face = golden.join("inputs/face.png");
        let Ok(data) = std::fs::read(&face) else { return };
        let mut a = asked("");
        a.source = Source::File {
            name: "face.png".to_owned(),
            data: Arc::new(data),
            pages: String::new(),
            pictures: true,
            mode: PdfMode::Text,
            photo: PhotoOptions::default(),
            drawing: DrawingOptions::default(),
            place: None,
        };
        let laid = lay(&a).expect("drawn");
        assert_eq!(laid.sheets.len(), 1);
        assert!(laid.sheets[0].len() > 100, "{} strokes", laid.sheets[0].len());
    }

    /// How far the strokes of the first sheet go: left, top, right, bottom.
    fn extent(laid: &Laid) -> [f32; 4] {
        laid.sheets[0]
            .iter()
            .flat_map(to_mm)
            .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |[l, t, r, b], p| [l.min(p.x), t.min(p.y), r.max(p.x), b.max(p.y)])
    }

    #[test]
    fn a_photo_or_a_drawing_that_is_the_whole_note_stands_where_it_was_put() {
        let drawing = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
            <path d="M1 1H39V19H1Z" fill="none" stroke="black"/></svg>"#;
        let mut photo = Vec::new();
        {
            let mut png = png::Encoder::new(&mut photo, 60, 40);
            png.set_color(png::ColorType::Grayscale);
            let pixels: Vec<u8> = (0..2400).map(|i| if (i % 60) / 10 % 2 == 0 { 0 } else { 255 }).collect();
            png.write_header().expect("a header").write_image_data(&pixels).expect("pixels");
        }
        let small = [("size".to_owned(), vecscribe_photos::Setting::Number(40.0))];
        let scaled = Map::from_iter([("scale".to_owned(), Value::from("1"))]);
        for (name, data) in [("a.svg", drawing.to_vec()), ("a.png", photo)] {
            let at = |place: Option<(f64, f64)>| {
                let mut a = asked("");
                a.source = Source::File {
                    name: name.to_owned(),
                    data: Arc::new(data.clone()),
                    pages: String::new(),
                    pictures: true,
                    mode: PdfMode::Text,
                    photo: PhotoOptions::build(&small).expect("a size"),
                    drawing: DrawingOptions::build(&scaled).expect("a scale"),
                    place,
                };
                lay(&a).expect("laid out")
            };
            let middle = at(None);
            let [f] = &middle.frames[..] else { panic!("{name}: one frame") };
            assert!(!f.free && f.moves_freely() && f.lines.is_none());
            let moved = at(Some((21.0, 33.0)));
            let g = &moved.frames[0];
            assert!(g.free && (g.x, g.y) == (21.0, 33.0) && (g.width, g.height) == (f.width, f.height), "{name}: {g:?}");
            for (a, b) in middle.sheets[0].iter().flatten().zip(moved.sheets[0].iter().flatten()) {
                assert!((b.x - a.x - 21.0 + f.x).abs() < 1e-9 && (b.y - a.y - 33.0 + f.y).abs() < 1e-9, "{name}");
            }
            // never beyond what the pen gets to
            let far = at(Some((9000.0, 9000.0)));
            let [_, _, right, bottom] = far.reach.map(f64::from);
            let g = &far.frames[0];
            assert!((g.x + g.width - right).abs() < 1e-3 && (g.y + g.height - bottom).abs() < 1e-3, "{name}: {g:?}");
        }
    }

    #[test]
    fn an_opened_photo_and_drawing_follow_their_settings() {
        let golden = std::env::var_os("VECSCRIBE_GOLDEN")
            .map_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden").into(), PathBuf::from);
        let (Ok(face), Ok(plan)) = (std::fs::read(golden.join("inputs/face.png")), std::fs::read(golden.join("inputs/inch.dxf")))
        else {
            return;
        };
        let mut a = asked("");
        let mut laid = |name: &str, data: &[u8], photo: PhotoOptions, drawing: DrawingOptions| {
            let (name, data, pages) = (name.to_owned(), Arc::new(data.to_vec()), String::new());
            a.source = Source::File { name, data, pages, pictures: true, mode: PdfMode::Text, photo, drawing, place: None };
            lay(&a).expect("laid out")
        };
        let whole = laid("face.png", &face, PhotoOptions::default(), DrawingOptions::default());
        assert!(whole.mode.is_some(), "the way an auto photo was drawn is told");
        let waves = PhotoOptions { mode: Mode::Waves, size: 50.0, ..PhotoOptions::default() };
        let small = laid("face.png", &face, waves, DrawingOptions::default());
        assert_eq!(small.mode, None, "a way that was asked for is not told");
        let ([l, t, r, b], [sl, st, sr, sb]) = (extent(&whole), extent(&small));
        assert!(((sr - sl) / (r - l) - 0.5).abs() < 0.05, "half as wide: {} of {}", sr - sl, r - l);
        assert!(((sb - st) / (b - t) - 0.5).abs() < 0.05, "half as high: {} of {}", sb - st, b - t);
        let fitted = laid("inch.dxf", &plan, PhotoOptions::default(), DrawingOptions::default());
        let half = DrawingOptions { scale: fitted.scale.expect("a scale") / 2.0, ..DrawingOptions::default() };
        let halved = laid("inch.dxf", &plan, PhotoOptions::default(), half);
        assert_eq!(halved.scale, Some(half.scale));
        let ([l, t, r, b], [hl, ht, hr, hb]) = (extent(&fitted), extent(&halved));
        assert!(((hr - hl) / (r - l) - 0.5).abs() < 0.05 && ((hb - ht) / (b - t) - 0.5).abs() < 0.05);
        let turned = laid("inch.dxf", &plan, PhotoOptions::default(), DrawingOptions { rotate: 90, ..half });
        let [tl, tt, tr, tb] = extent(&turned);
        assert!(((tr - tl) - (hb - ht)).abs() < 0.5 && ((tb - tt) - (hr - hl)).abs() < 0.5, "turned a quarter");
    }

    #[test]
    fn a_word_file_is_laid_out_and_becomes_a_text_with_its_pictures_kept() {
        let golden = std::env::var_os("VECSCRIBE_GOLDEN")
            .map_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden").into(), PathBuf::from);
        let Ok(data) = std::fs::read(golden.join("inputs/pictures.docx")) else { return };
        let mut a = asked("");
        a.home = a.home.with_extension("word");
        a.source = Source::File {
            name: "pictures.docx".to_owned(),
            data: Arc::new(data.clone()),
            pages: String::new(),
            pictures: true,
            mode: PdfMode::Text,
            photo: PhotoOptions::default(),
            drawing: DrawingOptions::default(),
            place: None,
        };
        let laid = lay(&a).expect("laid out");
        assert_eq!(laid.sheets.len(), 1);
        assert!(laid.left_out.is_empty(), "{:?}", laid.left_out);
        let (text, format) = file_text(&a.home, "pictures.docx", &data, "", true).expect("its text");
        assert_eq!(format, Format::Markdown);
        assert!(text.starts_with("Снимок прибора:\n\n![](scale.png){width=50}\n"), "{text}");
        assert!(picture(&a.home, "scale.png").is_some_and(|kept| !kept.is_empty()));
        let (without, _) = file_text(&a.home, "pictures.docx", &data, "", false).expect("its text");
        assert!(!without.contains("scale.png"), "{without}");
        a.source = Source::File {
            name: "pictures.docx".to_owned(),
            data: Arc::new(data),
            pages: "x".to_owned(),
            pictures: true,
            mode: PdfMode::Text,
            photo: PhotoOptions::default(),
            drawing: DrawingOptions::default(),
            place: None,
        };
        assert_eq!(lay(&a).err().map(|r| r.message), Some("bad page list: 'x'".to_owned()));
        let _ = std::fs::remove_dir_all(&a.home);
    }

    #[test]
    fn a_pdf_is_written_again_traced_or_taken_as_a_drawing() {
        if vecscribe_pdfium::pdfium().is_err() {
            return;
        }
        let golden = std::env::var_os("VECSCRIBE_GOLDEN")
            .map_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/../../../golden").into(), PathBuf::from);
        let Ok(data) = std::fs::read(golden.join("inputs/pages.pdf")) else { return };
        let data = Arc::new(data);
        let mut a = asked("");
        let mut laid = |mode: PdfMode, pages: &str| {
            a.source = Source::File {
                name: "pages.pdf".to_owned(),
                data: Arc::clone(&data),
                pages: pages.to_owned(),
                pictures: true,
                mode,
                photo: PhotoOptions::default(),
                drawing: DrawingOptions::default(),
                place: None,
            };
            lay(&a)
        };
        let text = laid(PdfMode::Text, "").expect("its text");
        let traced = laid(PdfMode::Trace, "2-3").expect("its pages traced");
        let drawn = laid(PdfMode::Drawing, "2").expect("a page as a drawing");
        assert_eq!(traced.sheets.len(), 2);
        assert!(traced.sheets.iter().all(|sheet| !sheet.is_empty()) && text.scale.is_none() && drawn.scale.is_some());
        assert_eq!(laid(PdfMode::Trace, "9").err().map(|r| r.message), Some("the PDF has 3 pages; no page 9".to_owned()));
    }

    #[test]
    fn files_are_told_apart() {
        assert_eq!(kind_of("a.PNG"), Dropped::Drawn);
        assert_eq!(kind_of("plan.svg"), Dropped::Drawn);
        assert_eq!(kind_of("notes.md"), Dropped::Text(Format::Markdown));
        assert_eq!(kind_of("book.docx"), Dropped::Drawn);
        assert_eq!(kind_of("plan.dxf"), Dropped::Drawn);
        assert_eq!(kind_of("a.TEXT"), Dropped::Text(Format::Plain));
        assert_eq!(kind_of("VecScribe 2026-12-22.ZIP"), Dropped::Backup);
        let text = PdfMode::Text;
        assert_eq!((has_text("a.pdf", text), has_text("a.svg", text), has_text("a.jpg", text)), (true, false, false));
        assert!(!has_text("a.pdf", PdfMode::Drawing) && has_text("a.pdf", PdfMode::Trace));
        assert!(has_pictures("a.pdf", text) && !has_pictures("a.pdf", PdfMode::Trace) && has_pictures("a.DOCX", PdfMode::Trace));
        assert_eq!((has_pages("a.ODS"), has_pages("a.pdf"), has_pages("a.docx")), (Some(Pages::Book), Some(Pages::Pdf), None));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_text_of_a_kept_picture_is_read_as_markdown() {
        let home = std::env::temp_dir().join(format!("vecscribe-read-picture-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let photo = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../photos/tests/data/printed.png")).expect("a photo");
        let name = PictureStore::new(&home).add("printed.png", &photo).expect("kept");
        let read = picture_text(&home, &name, 0).expect("read");
        assert_eq!(read.trim(), "The current is proportional to the voltage and does not depend on the weather.");
        assert_eq!(picture_text(&home, "none.png", 0).map_err(|r| r.code), Err("no_picture".to_owned()));
        let _ = std::fs::remove_dir_all(&home);
    }

    /// `cargo test -p vecscribe-app --release -- --ignored timing --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn timing_of_a_long_note() {
        let mut text = String::new();
        for n in 0..60 {
            text.push_str(&format!("## Раздел {n}\n\nЗакон Ома: сила тока $I = U/R$ прямо пропорциональна напряжению и обратно пропорциональна сопротивлению участка цепи. Это **важно** для расчёта.\n\n- первый пункт списка\n- второй пункт, подлиннее, чтобы перенестись на другую строку тетради\n\n"));
        }
        let mut asked = asked(&text);
        if let Ok(ttf) = std::env::var("TTF") {
            let data = std::fs::read(&ttf).expect("a font file");
            let t = std::time::Instant::now();
            let info = FontLibrary::new(asked.home.join("fonts")).add_ttf(&data, "mine.ttf", "Mine", "").expect("traced");
            eprintln!("traced in {:?}", t.elapsed());
            asked.font = Some(info.id);
        }
        for round in 0..3 {
            let t = std::time::Instant::now();
            let laid = lay(&asked).expect("laid");
            let strokes: usize = laid.sheets.iter().map(Vec::len).sum();
            eprintln!(
                "round {round}: {:?}, {} sheets, {strokes} strokes, {} words",
                t.elapsed(),
                laid.sheets.len(),
                laid.words.len()
            );
        }
    }

    /// `PHOTO=file cargo test -p vecscribe-app --release -- --ignored timing_of_a_photo --nocapture`
    #[test]
    #[ignore = "a measurement, not a check"]
    fn timing_of_moving_a_photo() {
        let Ok(path) = std::env::var("PHOTO") else { return };
        let home = std::env::temp_dir().join(format!("vecscribe-app-moving-{}", std::process::id()));
        std::fs::create_dir_all(home.join("pictures")).expect("a folder");
        std::fs::copy(&path, home.join("pictures/photo.jpg")).expect("copied");
        for x in [20, 30, 40] {
            let mut a = asked(&format!("Опыт\n\n![Фото](photo.jpg){{width=110 detail=finest x={x} y=60 sheet=1}}\n\nВывод"));
            a.home.clone_from(&home);
            let t = std::time::Instant::now();
            let laid = lay(&a).expect("laid out");
            println!("at {x} mm: {:?}, {} strokes", t.elapsed(), laid.sheets[0].len());
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    #[ignore = "a measurement, not a check"]
    fn timing_of_a_photo() {
        let Ok(path) = std::env::var("PHOTO") else { return };
        let data = Arc::new(std::fs::read(&path).expect("a photo"));
        let t = std::time::Instant::now();
        let grey = vecscribe_photos::open_photo(&data).expect("opened");
        eprintln!("opened in {:?}: {}x{}", t.elapsed(), grey.width(), grey.height());
        for mode in ["lines", "contours", "pen", "waves", "hatch", "shade", "auto"] {
            let values = vec![("mode".to_owned(), vecscribe_photos::Setting::Text(mode.to_owned()))];
            let photo = PhotoOptions::build(&values).expect("options");
            let mut asked = asked("");
            asked.source = Source::File {
                name: "big.jpg".to_owned(),
                data: Arc::clone(&data),
                pages: String::new(),
                pictures: true,
                mode: PdfMode::Text,
                photo,
                drawing: DrawingOptions::default(),
                place: None,
            };
            let t = std::time::Instant::now();
            let laid = lay(&asked).expect("laid");
            let strokes: usize = laid.sheets.iter().map(Vec::len).sum();
            eprintln!("{mode}: {:?}, {strokes} strokes", t.elapsed());
        }
    }

    #[test]
    fn a_file_is_named_as_the_note_whatever_the_system_allows() {
        for (title, stem) in [
            ("Закон Ома: U = IR?", "Закон Ома U = IR"),
            ("..  ../../etc", "etc"),
            ("con", "sheets"),
            ("COM1.txt", "sheets"),
            ("Комета", "Комета"),
            ("", "sheets"),
            ("  \n ", "sheets"),
        ] {
            assert_eq!(file_stem(title), stem, "{title:?}");
        }
        assert_eq!(file_stem(&"ы".repeat(500)).chars().count(), 80);
    }

    #[test]
    fn all_the_sheets_go_into_one_pdf_that_never_replaces_another() {
        let folder = std::env::temp_dir().join(format!("vecscribe-save-pdf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let line = |y| vec![vecscribe_geometry::Point::new(10.0, y), vecscribe_geometry::Point::new(60.0, y)];
        let laid = Laid {
            sheets: Arc::new(vec![vec![line(10.0)], Vec::new(), vec![line(20.0), line(30.0)]]),
            parts: Arc::new(vec![vec![Part::Text], Vec::new(), vec![Part::Heading, Part::Text]]),
            width: 165.0,
            height: 205.0,
            reach: [0.0, 0.0, 165.0, 205.0],
            grid: (5.0, 0.0, 0.0),
            missing: Vec::new(),
            left_out: Vec::new(),
            problems: Vec::new(),
            scale: None,
            mode: None,
            frames: Vec::new(),
            words: Vec::new(),
            places: Vec::new(),
            columns: Vec::new(),
            text: None,
        };
        let mut pens = Pens::default();
        let first = save_pdf(&folder, "Лекция 3", &laid, &pens).expect("saved");
        pens.give(Part::Heading, 2);
        let second = save_pdf(&folder, "Лекция 3", &laid, &pens).expect("saved");
        assert_eq!((first, second), (folder.join("Лекция 3.pdf"), folder.join("Лекция 3 (2).pdf")));
        let bytes = std::fs::read(folder.join("Лекция 3.pdf")).expect("read");
        let pages = bytes.windows(11).filter(|w| w == b"/Type /Page").count() - 1;
        assert!(bytes.starts_with(b"%PDF-") && pages == 3, "{pages}");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
