//! Note sources made into laid-out sheets.
//!
//! [`NoteOptions::build`] makes the sheet fit the plotter, [`note_from_text`] lays a text out on it. Pictures that are
//! written in the text itself (```qr, ```graph) are drawn here; a photo or a drawing file is a note of its own
//! ([`note_from_photo`], [`note_from_drawing`]).

use std::fmt;
use std::sync::Arc;

use serde_json::{Map, Value};
use vecscribe_drawings::{DrawingOptions, draw_drawing, is_drawing, load_document, page_count, trace_page};
use vecscribe_fonts::{FontError, StrokeFont, Typeface};
use vecscribe_geometry::{Point, Stroke};
use vecscribe_layout::{
    Element, ElementKind, HandStyle, LayoutError, NotePage, Part, Pens, PictureStrokes, Problem, Reach, SheetError, SheetSpec,
    WrittenWord, is_fenced, layout_note,
};
use vecscribe_machine::geometry::{Orientation, OutOfBoundsError};
use vecscribe_machine::pens::{MOST_PENS, SheetPens};
use vecscribe_machine::profile::MachineProfile;
use vecscribe_parts::qr::{Level, QrError, QrText, draw_qr};
use vecscribe_photos::{Mode, PhotoError, PhotoOptions, Setting, chosen_mode, draw_opened_photo, draw_photo, open_photo};
use vecscribe_pictures::DrawError;
use vecscribe_pictures::graph::{LEAST_GRAPH, draw_graph};
use vecscribe_text::error::{DocumentError, ErrorValue};
use vecscribe_text::model::{Align, Block, Figure, Kind, Picture};
use vecscribe_text::{Format, Lines, is_space, parse_text_with_places, repr};

/// Why a note cannot be made.
#[derive(Debug)]
#[non_exhaustive]
pub enum NoteError {
    /// A setting of the sheet or the style.
    Sheet(SheetError),
    /// The sheet does not fit the plotter.
    Reach(OutOfBoundsError),
    /// The fonts.
    Font(FontError),
    /// The text.
    Document(DocumentError),
    /// The note is too long.
    Layout(LayoutError),
    /// A photo that is not drawn.
    Photo(PhotoError),
    /// A drawing that is not drawn.
    Drawing(DrawError),
}

impl fmt::Display for NoteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sheet(e) => e.fmt(f),
            Self::Reach(e) => e.fmt(f),
            Self::Font(e) => e.fmt(f),
            Self::Document(e) => e.fmt(f),
            Self::Layout(e) => e.fmt(f),
            Self::Photo(e) => e.fmt(f),
            Self::Drawing(e) => e.fmt(f),
        }
    }
}

impl std::error::Error for NoteError {}

impl From<PhotoError> for NoteError {
    fn from(e: PhotoError) -> Self {
        Self::Photo(e)
    }
}

impl From<DrawError> for NoteError {
    fn from(e: DrawError) -> Self {
        Self::Drawing(e)
    }
}

impl From<SheetError> for NoteError {
    fn from(e: SheetError) -> Self {
        Self::Sheet(e)
    }
}

impl From<OutOfBoundsError> for NoteError {
    fn from(e: OutOfBoundsError) -> Self {
        Self::Reach(e)
    }
}

impl From<FontError> for NoteError {
    fn from(e: FontError) -> Self {
        Self::Font(e)
    }
}

impl From<DocumentError> for NoteError {
    fn from(e: DocumentError) -> Self {
        Self::Document(e)
    }
}

impl From<LayoutError> for NoteError {
    fn from(e: LayoutError) -> Self {
        Self::Layout(e)
    }
}

/// Where and how a note is written.
#[derive(Debug, Clone)]
pub struct NoteOptions {
    /// Within the reach of the plotter.
    pub sheet: SheetSpec,
    /// The hand.
    pub style: HandStyle,
    /// The chosen font first.
    pub fonts: Vec<Arc<StrokeFont>>,
    /// For drawings in the text.
    pub technical: Vec<Arc<StrokeFont>>,
}

impl NoteOptions {
    /// Everything outside the plotter's reach is off limits from the start.
    ///
    /// # Errors
    ///
    /// For a sheet or a style that cannot be, and for a sheet the plotter cannot take.
    pub fn build(
        sheet: &str,
        overrides: &Map<String, Value>,
        style: &Map<String, Value>,
        fonts: Vec<Arc<StrokeFont>>,
        profile: &MachineProfile,
        technical: Vec<Arc<StrokeFont>>,
    ) -> Result<Self, NoteError> {
        let spec = SheetSpec::named(sheet, overrides)?;
        let area = Orientation::new(profile, spec.width, spec.height)?.reach_on_sheet();
        let reach = Reach { left: area.left, top: area.top, right: area.right, bottom: area.bottom };
        Ok(Self { sheet: spec.within(reach)?, style: HandStyle::with(style)?, fonts, technical })
    }
}

/// A note laid out.
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// The strokes of every sheet.
    pub sheets: Vec<Vec<Stroke>>,
    /// What each of these strokes belongs to: as many lists, each as long as its sheet.
    pub parts: Vec<Vec<Part>>,
    /// Letters and signs that could not be drawn.
    pub missing: Vec<String>,
    /// The sheet.
    pub spec: SheetSpec,
    /// What the source has and the sheets have not: "picture", "equation", "file".
    pub left_out: Vec<(String, usize)>,
    /// Why a QR code or a graph is not drawn.
    pub problems: Vec<Problem>,
    /// What can be stretched.
    pub elements: Vec<Element>,
    /// Where every word is.
    pub words: Vec<WrittenWord>,
    /// The lines its blocks come from.
    pub places: Vec<Lines>,
    /// For a photo drawn "auto": the way that was chosen.
    pub mode: Option<Mode>,
    /// Of a drawing: 0.5 is 1:2.
    pub scale: Option<f64>,
}

impl Note {
    /// The part of the sheet the pen gets to: left, top, right, bottom.
    #[must_use]
    pub fn reach(&self) -> [f64; 4] {
        let s = &self.spec;
        [s.min_left, s.min_top, s.width - s.min_right, s.height - s.min_bottom]
    }

    /// A sheet on which there is nothing but a picture.
    fn push_picture(&mut self, strokes: Vec<Stroke>) {
        self.parts.push(vec![Part::Picture; strokes.len()]);
        self.sheets.push(strokes);
    }
}

const _: () = assert!(Pens::COUNT == MOST_PENS as usize, "every pen that can be chosen can be asked for at the plotter");

/// Which pen writes every stroke of a sheet, or of a part of it, from what the strokes belong to ([`Note::parts`]).
#[must_use]
pub fn pens_of(parts: &[Part], pens: &Pens) -> SheetPens {
    SheetPens::new(parts.iter().map(|&part| pens.of(part)).collect(), pens.looks.iter().map(|look| look.name.clone()).collect())
}

/// Lays blocks out; `pictures` finds those a text only mentions by name.
///
/// # Errors
///
/// Without fonts, and for a note that is too long.
pub fn note_from_blocks(
    blocks: Vec<Block>,
    options: &NoteOptions,
    pictures: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<Note, NoteError> {
    let blocks: Vec<Block> = blocks.into_iter().map(|b| with_data(b, pictures)).collect();
    let typeface = Typeface::new(options.fonts.iter().cloned())?;
    let mut draw = |picture: &Picture, width: f64, height: f64| {
        let fonts = if is_fenced(&picture.name) || options.technical.is_empty() { &options.fonts } else { &options.technical };
        draw_picture(picture, fonts, width, height)
    };
    let result = layout_note(&blocks, &options.sheet, typeface, &options.style, Some(&mut draw))?;
    let (sheets, parts) = result.pages.into_iter().map(NotePage::into_strokes_and_parts).unzip();
    Ok(Note {
        sheets,
        parts,
        missing: result.missing,
        spec: options.sheet.clone(),
        left_out: result.left_out.into_iter().collect(),
        problems: result.problems,
        elements: result.elements,
        words: result.words,
        places: Vec::new(),
        mode: None,
        scale: None,
    })
}

/// Lays a text out.
///
/// # Errors
///
/// As [`note_from_blocks`], and for a text that cannot be read.
pub fn note_from_text(
    text: &str,
    format: Format,
    options: &NoteOptions,
    pictures: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<Note, NoteError> {
    let (blocks, places) = parse_text_with_places(text, format)?;
    let mut note = note_from_blocks(blocks, options, pictures)?;
    note.places = places;
    Ok(note)
}

/// How a file is drawn, besides where.
#[derive(Debug, Clone)]
pub struct FileOptions {
    /// Of a PDF or a book, from 1; all of them when there are none.
    pub pages: Option<Vec<i64>>,
    /// For a photo.
    pub photo: PhotoOptions,
    /// For a drawing; a PDF with these is taken as one.
    pub drawing: Option<DrawingOptions>,
    /// Whether the pictures of a document are drawn too.
    pub pictures: bool,
    /// Whether the pages of a PDF are copied as they look, instead of their text being written again.
    pub trace: bool,
}

impl Default for FileOptions {
    fn default() -> Self {
        Self { pages: None, photo: PhotoOptions::default(), drawing: None, pictures: true, trace: false }
    }
}

/// A file as a note: a drawing or a photo on a sheet of its own, a document laid out as a text is; `pictures` finds
/// those a text only mentions by name.
///
/// # Errors
///
/// What the file is refused for, and as [`note_from_blocks`].
pub fn note_from_file(
    data: &[u8],
    filename: &str,
    options: &NoteOptions,
    asked: &FileOptions,
    pictures: &dyn Fn(&str) -> Option<Vec<u8>>,
) -> Result<Note, NoteError> {
    let first = asked.pages.as_ref().and_then(|pages| pages.first()).copied().unwrap_or(1);
    if is_drawing(filename, asked.drawing.is_some()) {
        let drawing = asked.drawing.unwrap_or_default();
        return note_from_drawing(data, filename, &drawing, options, usize::try_from(first).unwrap_or(1));
    }
    if is_photo(filename) {
        return note_from_photo(data, &asked.photo, options);
    }
    if !asked.trace {
        let blocks = load_document(data, filename, asked.pages.as_deref())?;
        return note_from_blocks(with_pictures(blocks, asked.pictures), options, pictures);
    }
    if !filename.to_lowercase().ends_with(".pdf") {
        return Err(DocumentError::file("only PDF pages can be traced", "DocumentError").into());
    }
    let mut note = empty_note(options);
    let [x0, y0, x1, y1] = note.reach();
    let pages = match &asked.pages {
        Some(pages) => pages.clone(),
        None => (1..=i64::try_from(page_count(data)?).unwrap_or(i64::MAX)).collect(),
    };
    for number in pages {
        let (strokes, _) = trace_page(data, number, x1 - x0, y1 - y0)?;
        note.push_picture(strokes.into_iter().map(|s| s.into_iter().map(|p| Point::new(p.x + x0, p.y + y0)).collect()).collect());
    }
    Ok(note)
}

/// A note without sheets yet.
fn empty_note(options: &NoteOptions) -> Note {
    Note {
        sheets: Vec::new(),
        parts: Vec::new(),
        missing: Vec::new(),
        spec: options.sheet.clone(),
        left_out: Vec::new(),
        problems: Vec::new(),
        elements: Vec::new(),
        words: Vec::new(),
        places: Vec::new(),
        mode: None,
        scale: None,
    }
}

/// The blocks, without the pictures of the document when they are not wanted (its formulas and fenced pictures
/// stay).
#[must_use]
pub fn with_pictures(blocks: Vec<Block>, wanted: bool) -> Vec<Block> {
    if wanted {
        return blocks;
    }
    let kept = |b: &Block| match &b.kind {
        Kind::Picture(Figure::Picture(picture)) => is_fenced(&picture.name),
        Kind::Picture(Figure::LostPicture) => false,
        _ => true,
    };
    blocks.into_iter().filter(kept).collect()
}

/// `parse_page_list`: "1,3-5" gives 1, 3, 4, 5; an empty text none, which means all pages.
///
/// # Errors
///
/// For what is no such list, or pages beyond 1 to 10000.
pub fn parse_page_list(text: &str) -> Result<Option<Vec<i64>>, DocumentError> {
    if text.chars().all(is_space) {
        return Ok(None);
    }
    let bad = || DocumentError::file(format!("bad page list: {}", repr(text)), "DocumentError");
    let mut out = Vec::new();
    for part in text.split(',') {
        let part = part.trim_matches(is_space);
        let (first, last) = part.split_once('-').map_or((part, None), |(a, b)| (a, Some(b)));
        let lo = vecscribe_text::int(first).map_err(|_| bad())?;
        let hi = match last {
            Some(last) => vecscribe_text::int(last).map_err(|_| bad())?,
            None => lo,
        };
        if !(1 <= lo && lo <= hi && hi <= 10_000) {
            return Err(bad());
        }
        out.extend(lo..=hi);
    }
    Ok(Some(out))
}

/// The picture a text only mentions.
fn with_data(mut block: Block, pictures: &dyn Fn(&str) -> Option<Vec<u8>>) -> Block {
    if let Kind::Picture(Figure::Picture(picture)) = &mut block.kind
        && picture.data.is_empty()
        && !is_fenced(&picture.name)
        && let Some(data) = pictures(&picture.name).filter(|data| !data.is_empty())
    {
        picture.data = data;
    }
    block
}

/// As wide as asked, within the room.
fn draw_picture(picture: &Picture, fonts: &[Arc<StrokeFont>], width: f64, height: f64) -> Result<PictureStrokes, Problem> {
    if picture.name.ends_with(".graph") {
        let comma = picture.options.iter().any(|(k, v)| k == "comma" && v == "true");
        let drawn = draw_graph(&picture.data, fonts, width, height, comma, picture.width).map_err(|e| Problem {
            code: e.code,
            values: e.values,
            message: e.message,
        })?;
        return Ok(PictureStrokes {
            strokes: drawn.strokes,
            width: drawn.width,
            height: drawn.height,
            missing: drawn.missing,
            least: LEAST_GRAPH,
        });
    }
    if picture.name.ends_with(".qr") {
        let written = vecscribe_text::qr::read_qr(&picture.data).map_err(|e| document_problem(&e))?;
        let level = written.level.and_then(|level| level.as_str().chars().next().and_then(Level::from_letter));
        let wanted = QrText { text: written.text, width: written.width, level };
        let drawn = draw_qr(&wanted, width, height, None).map_err(|e| qr_problem(&e))?;
        let strokes = drawn.strokes.into_iter().map(|s| s.into_iter().map(Into::into).collect()).collect();
        return Ok(PictureStrokes { strokes, width: drawn.side, height: drawn.side, missing: Vec::new(), least: drawn.least });
    }
    if is_drawing(&picture.name, false) {
        return draw_picture_drawing(picture, fonts, width, height).map_err(|e| Problem {
            code: e.code,
            values: e.values,
            message: e.message,
        });
    }
    if is_photo(&picture.name) {
        return draw_picture_photo(picture, width, height).map_err(|e| Problem {
            code: e.code.clone().unwrap_or_default(),
            values: Map::new(),
            message: e.message,
        });
    }
    Err(Problem { code: String::new(), values: Map::new(), message: format!("not a picture: {}", picture.name) })
}

/// A drawing in a text: no wider than it says, its settings `rotate` and `thick`.
fn draw_picture_drawing(
    picture: &Picture,
    fonts: &[Arc<StrokeFont>],
    width: f64,
    height: f64,
) -> Result<PictureStrokes, DrawError> {
    let settings: Map<String, Value> = picture
        .options
        .iter()
        .filter(|(k, _)| k == "rotate" || k == "thick")
        .map(|(k, v)| (k.clone(), if k == "thick" { Value::Bool(v == "true") } else { Value::from(v.as_str()) }))
        .collect();
    let options = DrawingOptions::build(&settings)?;
    let wanted = picture.width.filter(|&w| w != 0.0).unwrap_or(width);
    let drawn = draw_drawing(
        &picture.data,
        &picture.name,
        &options,
        fonts.iter().cloned(),
        (vecscribe_geometry::python::min(width, wanted), height),
        1,
    )?;
    Ok(PictureStrokes {
        strokes: drawn.strokes,
        width: drawn.width,
        height: drawn.height,
        missing: drawn.missing,
        least: LEAST_ASKED,
    })
}

/// Pixels per mm of a photo that does not say how large it is.
const DOTS: f64 = 150.0 / 25.4;
/// mm; no photo is drawn narrower unless asked.
const LEAST_PHOTO: f64 = 15.0;
/// mm; nor stretched narrower.
const LEAST_ASKED: f64 = 10.0;

/// `is_photo`: by the ending of its name.
#[must_use]
pub fn is_photo(name: &str) -> bool {
    let name = name.to_lowercase();
    [".jpg", ".jpeg", ".png", ".webp", ".bmp", ".gif", ".tif", ".tiff"].iter().any(|e| name.ends_with(e))
}

/// A photo in a text: as wide as it says, else as its pixels at 150 per inch, within the room.
fn draw_picture_photo(picture: &Picture, width: f64, height: f64) -> Result<PictureStrokes, PhotoError> {
    const SETTINGS: [&str; 4] = ["mode", "detail", "dark", "rotate"];
    let settings: Vec<(String, Setting)> = picture
        .options
        .iter()
        .filter(|(k, _)| SETTINGS.contains(&k.as_str()))
        .map(|(k, v)| (k.clone(), Setting::Text(v.clone())))
        .collect();
    let photo = PhotoOptions::build(&settings)?;
    let image = open_photo(&picture.data)?;
    let across = if matches!(photo.rotate, 90 | 270) { image.height() } else { image.width() };
    let wanted = match picture.width {
        Some(w) if w != 0.0 => w,
        _ => {
            let natural = across as f64 / DOTS;
            if natural > LEAST_PHOTO { natural } else { LEAST_PHOTO }
        }
    };
    let drawn = draw_opened_photo(&picture.data, image, &photo, if wanted < width { wanted } else { width }, height)?;
    let strokes = drawn.strokes.into_iter().map(|s| s.into_iter().map(|(x, y)| Point::new(x, y)).collect()).collect();
    Ok(PictureStrokes { strokes, width: drawn.width, height: drawn.height, missing: Vec::new(), least: LEAST_ASKED })
}

/// A photo on a sheet of its own: in the middle of the plotter's reach, or in its corner when writing starts at
/// the zero.
///
/// # Errors
/// What the photo is refused for.
pub fn note_from_photo(data: &[u8], photo: &PhotoOptions, options: &NoteOptions) -> Result<Note, NoteError> {
    let mut note = empty_note(options);
    let [x0, y0, x1, y1] = note.reach();
    let drawn = draw_photo(data, photo, x1 - x0, y1 - y0)?;
    let (w, h) = (drawn.width, drawn.height);
    let from_zero = note.spec.from_zero;
    let (x, y) = if from_zero { (x0, y0) } else { ((x0 + x1 - w) / 2.0, (y0 + y1 - h) / 2.0) };
    note.push_picture(
        drawn.strokes.into_iter().map(|s| s.into_iter().map(|(px, py)| Point::new(px + x, py + y)).collect()).collect(),
    );
    let grown = 100.0 / photo.size;
    note.elements.push(Element {
        kind: ElementKind::Photo,
        sheet: 0,
        block: 0,
        x,
        y,
        width: w,
        height: h,
        align: if from_zero { Align::Left } else { Align::Center },
        least: w * grown / 10.0,
        most: w * grown,
        tallest: h * grown,
        columns: Vec::new(),
        scale: 1.0,
        free: false,
        began: false,
        goes_on: false,
    });
    if photo.mode == Mode::Auto {
        note.mode = Some(chosen_mode(&open_photo(data)?, photo));
    }
    Ok(note)
}

/// A drawing on a sheet of its own, placed as a photo is; `page` of a PDF from 1.
///
/// # Errors
/// What the drawing is refused for.
pub fn note_from_drawing(
    data: &[u8],
    filename: &str,
    drawing: &DrawingOptions,
    options: &NoteOptions,
    page: usize,
) -> Result<Note, NoteError> {
    let mut note = empty_note(options);
    let [x0, y0, x1, y1] = note.reach();
    let drawn = draw_drawing(data, filename, drawing, options.fonts.iter().cloned(), (x1 - x0, y1 - y0), page)?;
    (note.scale, note.missing) = (Some(drawn.scale), drawn.missing);
    let (w, h) = (drawn.width, drawn.height);
    let (x, y) = if note.spec.from_zero { (x0, y0) } else { ((x0 + x1 - w) / 2.0, (y0 + y1 - h) / 2.0) };
    note.push_picture(drawn.strokes.into_iter().map(|s| s.into_iter().map(|p| Point::new(p.x + x, p.y + y)).collect()).collect());
    Ok(note)
}

fn document_problem(e: &DocumentError) -> Problem {
    let values = e.values().into_iter().map(|(name, value)| {
        let value = match value {
            ErrorValue::Text(text) => Value::from(text),
            ErrorValue::Number(n) => Value::from(n),
        };
        (name.to_owned(), value)
    });
    Problem { code: e.code().to_owned(), values: values.collect(), message: e.to_string() }
}

fn qr_problem(e: &QrError) -> Problem {
    let values: Vec<(&str, Value)> = match *e {
        QrError::TooLong { size, most } => vec![("size", size.into()), ("most", most.into())],
        QrError::TooSmall { least } => vec![("least", least.into())],
        _ => Vec::new(),
    };
    Problem {
        code: e.code().to_owned(),
        values: values.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
        message: e.to_string(),
    }
}
