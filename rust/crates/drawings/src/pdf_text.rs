//! `document/pdf.py`: the text of a PDF as paragraphs to be written again by hand, with the tables ruled on its pages
//! and its pictures between them.

use vecscribe_geometry::Point;
use vecscribe_geometry::python::{largest, max, min, smallest};
use vecscribe_imaging::{Grey, Mask, Tracing, Turn};
use vecscribe_pdfium::{Bitmap, Object, PAGEOBJ_FORM, PAGEOBJ_IMAGE, Page, PdfError, pdfium};
use vecscribe_text::error::DocumentError;
use vecscribe_text::model::{Align, Block, Figure, Kind, Picture, Span};
use vecscribe_text::{is_decimal, is_space};

use crate::pdf::{Place, pdf_paths};
use crate::ruling::{Grid, Lines, grids};

/// Mm in a point.
const K: f64 = 25.4 / 72.0;
/// Mm: smaller pictures are left out (lines, dots, bits of a frame).
pub const LEAST_PICTURE: f64 = 12.0;
/// Of a page.
pub const MAX_PICTURES: usize = 30;
/// pdfium's hyphenated line break, the soft hyphen, and what some files have for it.
const HYPHEN_MARKS: [char; 3] = ['\u{fffe}', '\u{ad}', '\u{2}'];
/// Dots per inch a page is traced at.
const TRACE_DPI: f64 = 200.0;
/// Pixels a picture is made smaller to, at most, either way.
const LARGEST: usize = 2400;
const NO_CODE: &str = "DocumentError";
const BULLETS: &str = "•▪◦‣●○■–—*-";

/// Left, bottom, right, top, in points, y up.
type Box4 = (f64, f64, f64, f64);

/// A line of text where it stands, in points, y up.
#[derive(Debug, Clone, PartialEq)]
struct Line {
    text: String,
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

impl Line {
    fn height(&self) -> f64 {
        self.top - self.bottom
    }
}

fn failed(e: &PdfError) -> DocumentError {
    DocumentError::file(e.to_string(), NO_CODE)
}

fn refused(message: impl Into<String>) -> DocumentError {
    DocumentError::file(message, NO_CODE)
}

/// Pages of a PDF.
///
/// # Errors
///
/// When pdfium is missing or cannot read the file.
pub fn page_count(data: &[u8]) -> Result<usize, DocumentError> {
    let pdfium = pdfium().map_err(|e| failed(&e))?;
    let doc = pdfium.open(data).map_err(|e| refused(format!("cannot read the PDF: {e}")))?;
    Ok(doc.len())
}

/// The pages asked for, from nought; all of them when none are.
///
/// # Errors
///
/// For a page the file does not have.
pub fn select_pages(total: usize, pages: Option<&[i64]>) -> Result<Vec<usize>, DocumentError> {
    let Some(pages) = pages.filter(|pages| !pages.is_empty()) else { return Ok((0..total).collect()) };
    let last = i64::try_from(total).unwrap_or(i64::MAX);
    if let Some(bad) = pages.iter().find(|&&p| !(1..=last).contains(&p)) {
        return Err(refused(format!("the PDF has {total} pages; no page {bad}")));
    }
    Ok(pages.iter().map(|&p| usize::try_from(p - 1).unwrap_or(0)).collect())
}

/// `trace_page`: one page (from 1) as strokes along the middle of its ink, made smaller to fit `width` × `height` mm
/// if it is larger; also how much smaller it was made.
///
/// # Errors
///
/// When pdfium is missing or cannot read the file, for a page it does not have, and for an empty one.
pub fn trace_page(data: &[u8], page: i64, width: f64, height: f64) -> Result<(Vec<Vec<Point>>, f64), DocumentError> {
    let (bitmap, w_pt, h_pt) = {
        let pdfium = pdfium().map_err(|e| failed(&e))?;
        let doc = pdfium.open(data).map_err(|e| refused(format!("cannot read the PDF: {e}")))?;
        let index = select_pages(doc.len(), Some(&[page]))?[0];
        let shown = doc.page(index).map_err(|e| failed(&e))?;
        let bitmap = shown.render_grey(TRACE_DPI / 72.0).map_err(|e| failed(&e))?;
        (bitmap, f64::from(shown.width()), f64::from(shown.height()))
    };
    let ink: Vec<bool> = bitmap.pixels.iter().map(|&grey| grey < 140).collect();
    if !ink.contains(&true) {
        return Err(refused("the PDF page is empty"));
    }
    let mm_per_px = 25.4 / TRACE_DPI;
    let scale = min(min(width / (w_pt * 25.4 / 72.0), height / (h_pt * 25.4 / 72.0)), 1.0);
    let k = mm_per_px * scale;
    let traced = Mask::new(bitmap.width, bitmap.height, ink).centerlines(Tracing::default());
    let strokes =
        traced.into_iter().filter(|s| !s.is_empty()).map(|s| s.into_iter().map(|(x, y)| Point::new(x * k, y * k)).collect());
    Ok((strokes.collect(), scale))
}

/// The text of a PDF reflowed into paragraphs, with its tables and pictures; pages from 1.
///
/// # Errors
///
/// When pdfium is missing or cannot read the file, for a page it does not have, and for a file without text.
pub fn parse_pdf(data: &[u8], pages: Option<&[i64]>) -> Result<Vec<Block>, DocumentError> {
    let pdfium = pdfium().map_err(|e| failed(&e))?;
    let doc = pdfium.open(data).map_err(|e| refused(format!("cannot read the PDF: {e}")))?;
    let mut blocks = Vec::new();
    for index in select_pages(doc.len(), pages)? {
        let page = doc.page(index).map_err(|e| failed(&e))?;
        blocks.extend(page_blocks(&page)?);
    }
    let written = |b: &Block| match &b.kind {
        Kind::Table(table) => !table.rows.is_empty(),
        _ => b.text().chars().any(|c| !is_space(c)),
    };
    if !blocks.iter().any(written) {
        return Err(refused("the PDF has no text layer (a scan?): import it as a traced page"));
    }
    Ok(blocks)
}

/// Text above, between and below the tables and pictures of a page.
fn page_blocks(page: &Page<'_>) -> Result<Vec<Block>, DocumentError> {
    let mut lines = Lines::default();
    pdf_paths(page, &mut lines).map_err(|e| refused(e.message))?;
    let (width, height) = (f64::from(page.width()) * K, f64::from(page.height()) * K);
    let mut tables = grids(&lines, width * height);
    let text = page_lines(page, &mut tables)?;
    let tables: Vec<Grid> = tables.into_iter().filter(|g| g.filled() > 1).collect();
    let page_height = f64::from(page.height());
    let mut between: Vec<(f64, usize, Block)> =
        tables.iter().enumerate().map(|(n, g)| (page_height - g.ys[0] / K, n, g.block())).collect();
    between.extend(pictures(page, tables.len())?);
    between.sort_by(|a, b| (-a.0).partial_cmp(&-b.0).unwrap_or(std::cmp::Ordering::Equal).then(a.1.cmp(&b.1)));
    let tops: Vec<f64> = between.iter().map(|found| found.0).collect();
    let mut found = between.into_iter().map(|(_, _, block)| block);
    let mut blocks = Vec::new();
    for n in 0..=tops.len() {
        let above = |line: &&Line| tops.iter().filter(|&&top| (line.top + line.bottom) / 2.0 < top).count() == n;
        let here: Vec<&Line> = text.iter().filter(above).collect();
        blocks.extend(reflow(&here, &text));
        blocks.extend(found.next());
    }
    Ok(blocks)
}

/// `_box`: left, bottom, right, top the way the page is shown.
fn boxed(place: &Place, (l, b, r, t): Box4) -> Box4 {
    let ((x0, y0), (x1, y1)) = (place.turned(l, b), place.turned(r, t));
    (min(x0, x1), min(y0, y1), max(x0, x1), max(y0, y1))
}

/// The pictures of a page as (top, number, block); not a scan with its text behind it.
fn pictures(page: &Page<'_>, number: usize) -> Result<Vec<(f64, usize, Block)>, DocumentError> {
    let whole = f64::from(page.width()) * f64::from(page.height());
    let place = Place::try_of(page).map_err(|e| failed(&e))?;
    let mut found = Vec::new();
    images(page.objects(), 0, &mut found);
    let mut out: Vec<(f64, usize, Block)> = Vec::new();
    for obj in &found {
        let at = number + out.len();
        match picture(page, &place, obj, whole, at, out.len()) {
            Ok(None) => {}
            Ok(Some((top, block))) => out.push((top, at, block)),
            // a damaged picture is reported, the text goes on
            Err(_) => out.push((0.0, at, Block::new(Kind::Picture(Figure::LostPicture), Vec::new()))),
        }
    }
    Ok(out)
}

/// The pictures among objects and in their forms, five deep, as `get_objects` gives them.
fn images<'a>(objects: Vec<Object<'a>>, level: usize, out: &mut Vec<Object<'a>>) {
    for obj in objects {
        let kind = obj.kind();
        if kind == PAGEOBJ_IMAGE {
            out.push(obj);
        }
        if kind == PAGEOBJ_FORM && level < 4 {
            images(obj.form_objects(), level + 1, out);
        }
    }
}

/// A picture of a page and its top; none for one too small, too large or too many.
fn picture(
    page: &Page<'_>,
    place: &Place,
    obj: &Object<'_>,
    whole: f64,
    number: usize,
    so_far: usize,
) -> Result<Option<(f64, Block)>, String> {
    let (l, b, r, t) = obj.bounds().map_err(|e| e.to_string())?;
    let (left, bottom, right, top) = boxed(place, (f64::from(l), f64::from(b), f64::from(r), f64::from(t)));
    let (w, h) = ((right - left) * K, (top - bottom) * K);
    if min(w, h) < LEAST_PICTURE || (right - left) * (top - bottom) > 0.75 * whole || so_far >= MAX_PICTURES {
        return Ok(None);
    }
    let bitmap = page.picture(obj).map_err(|e| e.to_string())?;
    let turn = match place.turn {
        90 => Some(Turn::Right),
        180 => Some(Turn::Over),
        270 => Some(Turn::Left),
        _ => None,
    };
    let planes = colours(&bitmap).map(|plane| match turn {
        Some(turn) => plane.turned(turn).thumbnail(LARGEST, LARGEST),
        None => plane.thumbnail(LARGEST, LARGEST),
    });
    let picture =
        Picture { name: format!("picture-{}.png", number + 1), data: png_file(&planes)?, width: Some(w), options: Vec::new() };
    let mut block = Block::new(Kind::Picture(Figure::Picture(picture)), Vec::new());
    block.align = Align::Center;
    Ok(Some((top, block)))
}

/// Red, green and blue of what pdfium drew, as `to_pil().convert("RGB")`: what is see-through is dropped.
fn colours(bitmap: &Bitmap) -> [Grey; 3] {
    let depth = bitmap.depth.max(1);
    let plane = |i: usize| {
        let pixels = bitmap.pixels.chunks_exact(depth).map(|p| p[i.min(depth - 1)]).collect();
        Grey::new(bitmap.width, bitmap.height, pixels)
    };
    // blue, green, red in pdfium's memory
    [plane(2), plane(1), plane(0)]
}

/// The picture as a PNG file of 8 bits a colour.
fn png_file(planes: &[Grey; 3]) -> Result<Vec<u8>, String> {
    let (w, h) = (planes[0].width(), planes[0].height());
    let mut rgb = Vec::with_capacity(w * h * 3);
    for i in 0..w * h {
        rgb.extend(planes.iter().map(|plane| plane.pixels()[i]));
    }
    let size = |n: usize| u32::try_from(n).map_err(|e| e.to_string());
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, size(w)?, size(h)?);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

/// `_page_lines`: lines in reading order, from pdfium's characters; what stands in a table goes there.
///
/// pdfium puts in the spaces and line ends itself and marks a word hyphenated across lines with U+FFFE in place of
/// the hyphen.
fn page_lines(page: &Page<'_>, tables: &mut [Grid]) -> Result<Vec<Line>, DocumentError> {
    let text_page = page.text().map_err(|e| failed(&e))?;
    let place = Place::try_of(page).map_err(|e| failed(&e))?;
    let height = f64::from(page.height());
    let mut lines: Vec<Line> = Vec::new();
    let mut chars = String::new();
    let mut boxes: Vec<Box4> = Vec::new();
    // the table and cell the last letter stood in
    let mut cell: Option<(usize, (usize, usize))> = None;
    for i in 0..text_page.count_chars() {
        let ch: String = char::decode_utf16(text_page.char_text(i)).filter_map(Result::ok).collect();
        let mut letters = ch.chars();
        let one = match (letters.next(), letters.next()) {
            (Some(c), None) => Some(c),
            _ => None,
        };
        let breaks = ch.is_empty() || ch == "\r" || ch == "\n";
        let mark = one.is_some_and(|c| HYPHEN_MARKS.contains(&c));
        if breaks || one.is_some_and(is_space) || mark {
            if let Some((g, at)) = cell {
                tables[g].push(at, if mark { "" } else { " " });
            } else if breaks {
                finish(&mut chars, &mut boxes, &mut lines);
            } else {
                chars.push_str(&ch);
                if mark {
                    finish(&mut chars, &mut boxes, &mut lines);
                }
            }
            continue;
        }
        let found = boxed(&place, text_page.char_box(i).map_err(|e| failed(&e))?);
        let (x, y) = ((found.0 + found.2) / 2.0 * K, (height - (found.1 + found.3) / 2.0) * K);
        let before = cell;
        cell = tables.iter().enumerate().find_map(|(g, grid)| grid.find(x, y).map(|at| (g, at)));
        if let Some((g, at)) = cell {
            if before.is_none() {
                finish(&mut chars, &mut boxes, &mut lines);
            }
            tables[g].put(at, &ch, found.0 * K, found.2 * K);
        } else {
            if before.is_some() {
                finish(&mut chars, &mut boxes, &mut lines);
            }
            chars.push_str(&ch);
            boxes.push(found);
        }
    }
    finish(&mut chars, &mut boxes, &mut lines);
    Ok(lines)
}

/// Ends a line: its spaces as one, and where it stands.
fn finish(chars: &mut String, boxes: &mut Vec<Box4>, lines: &mut Vec<Line>) {
    let text = chars.split(is_space).filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    let all = || boxes.iter();
    if let (false, Some(left), Some(right), Some(top), Some(bottom)) = (
        text.is_empty(),
        smallest(all().map(|b| b.0)),
        largest(all().map(|b| b.2)),
        largest(all().map(|b| b.3)),
        smallest(all().map(|b| b.1)),
    ) {
        lines.push(Line { text, left, right, top, bottom });
    }
    chars.clear();
    boxes.clear();
}

/// `statistics.median`.
fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = values.len();
    if n % 2 == 1 { values[n / 2] } else { (values[n / 2 - 1] + values[n / 2]) / 2.0 }
}

/// `_BULLET`: what follows a bullet and a space.
fn bulleted(text: &str) -> Option<String> {
    let text = text.trim_start_matches(is_space);
    let mut letters = text.chars();
    let bullet = letters.next()?;
    if !BULLETS.contains(bullet) {
        return None;
    }
    to_the_end(letters.as_str())
}

/// `_NUMBER`: one to three figures and `.` or `)`, and what follows a space.
fn numbered(text: &str) -> Option<(String, String)> {
    let text = text.trim_start_matches(is_space);
    let figures: usize = text.chars().take_while(|&c| is_decimal(c)).map(char::len_utf8).sum();
    if !(1..=3).contains(&text[..figures].chars().count()) {
        return None;
    }
    let mark = text[figures..].chars().next().filter(|&c| c == '.' || c == ')')?;
    let marker = &text[..figures + mark.len_utf8()];
    Some((marker.to_owned(), to_the_end(&text[marker.len()..])?))
}

/// `\s+(.*)$`: what follows spaces, to the end of its line, which has to be the end of the text or a line end there.
fn to_the_end(text: &str) -> Option<String> {
    let rest = text.trim_start_matches(is_space);
    if rest.len() == text.len() {
        return None;
    }
    let rest = rest.strip_suffix('\n').unwrap_or(rest);
    (!rest.contains('\n')).then(|| rest.to_owned())
}

/// `_reflow`; page: all its lines, to tell what is usual there.
fn reflow(lines: &[&Line], page: &[Line]) -> Vec<Block> {
    let (Some(left), Some(right)) = (smallest(page.iter().map(|l| l.left)), largest(page.iter().map(|l| l.right))) else {
        return Vec::new();
    };
    if lines.is_empty() {
        return Vec::new();
    }
    let body = median(page.iter().map(Line::height).collect());
    let gaps: Vec<f64> = page.windows(2).map(|pair| pair[0].bottom - pair[1].top).collect();
    let usual_gap = if gaps.is_empty() { 0.0 } else { median(gaps) };
    let span = right - left;
    let mut blocks: Vec<Block> = Vec::new();
    let mut previous: Option<&Line> = None;
    for &line in lines {
        let centred = line.left - left > 0.12 * span && ((line.left - left) - (right - line.right)).abs() < 0.1 * span;
        let heading = line.text.chars().count() < 80 && line.height() > 1.25 * body;
        let starts_new = previous.is_none_or(|p| {
            p.bottom - line.top > usual_gap + 0.6 * body // extra space
                || p.right < right - 0.2 * span // a short last line
                || line.left - left > 0.6 * body && p.left - left < 0.3 * body // an indent
        });
        let item = bulleted(&line.text).map(|rest| (String::new(), rest)).or_else(|| numbered(&line.text));
        let align = if centred { Align::Center } else { Align::Left };
        if heading {
            let mut block = Block::new(Kind::Heading { level: if centred { 1 } else { 2 } }, vec![Span::new(&line.text)]);
            block.align = align;
            blocks.push(block);
        } else if let Some((marker, rest)) = item {
            blocks.push(Block::new(Kind::ListItem { level: 0, marker, task: None }, vec![Span::new(rest)]));
        } else if starts_new || blocks.last().is_none_or(|b| matches!(b.kind, Kind::Heading { .. })) {
            let mut block = Block::new(Kind::Paragraph { indent: !centred, scale: 1.0 }, vec![Span::new(&line.text)]);
            block.align = align;
            blocks.push(block);
        } else if let Some(last) = blocks.last_mut() {
            last.spans = vec![Span::new(append(&last.text(), &line.text))];
        }
        previous = Some(line);
    }
    blocks
}

/// Joins wrapped lines, undoing hyphenation.
fn append(text: &str, line: &str) -> String {
    let lower = |c: char| ('а'..='я').contains(&c) || c == 'ё' || c.is_ascii_lowercase();
    let mut back = text.chars().rev();
    let (last, before) = (back.next(), back.next());
    let hyphenated = last == Some('-') && before.is_some_and(lower) && line.chars().next().is_some_and(lower);
    if hyphenated || last.is_some_and(|c| HYPHEN_MARKS.contains(&c)) {
        let cut = text.len() - last.map_or(0, char::len_utf8);
        return format!("{}{line}", &text[..cut]);
    }
    format!("{text} {line}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, left: f64, right: f64, top: f64, bottom: f64) -> Line {
        Line { text: text.to_owned(), left, right, top, bottom }
    }

    #[test]
    fn lines_are_joined_into_paragraphs_and_hyphens_undone() {
        assert_eq!(append("пере-", "нос"), "перенос");
        assert_eq!(append("Пере-", "Нос"), "Пере- Нос");
        assert_eq!(append("ab\u{fffe}", "cd"), "abcd");
        assert_eq!(append("a", "b"), "a b");
        let page = [
            line("Title of it", 200.0, 392.0, 800.0, 780.0),
            line("The first line of a para-", 72.0, 520.0, 760.0, 750.0),
            line("graph goes on here and on.", 72.0, 300.0, 748.0, 738.0),
            line("• an item", 72.0, 200.0, 700.0, 690.0),
            line("12) twelfth", 72.0, 200.0, 688.0, 678.0),
        ];
        let lines: Vec<&Line> = page.iter().collect();
        let blocks = reflow(&lines, &page);
        let texts: Vec<String> = blocks.iter().map(Block::text).collect();
        assert_eq!(texts, ["Title of it", "The first line of a paragraph goes on here and on.", "an item", "twelfth"]);
        assert_eq!(blocks[0].kind, Kind::Heading { level: 1 });
        assert_eq!(blocks[0].align, Align::Center);
        assert_eq!(blocks[3].kind, Kind::ListItem { level: 0, marker: "12)".to_owned(), task: None });
    }

    #[test]
    fn list_markers_are_read_as_python_reads_them() {
        assert_eq!(bulleted("– dash"), Some("dash".to_owned()));
        assert_eq!(bulleted("–dash"), None);
        assert_eq!(numbered("1. one"), Some(("1.".to_owned(), "one".to_owned())));
        assert_eq!(numbered("١٢. arabic"), Some(("١٢.".to_owned(), "arabic".to_owned())));
        assert_eq!(numbered("1234. no"), None);
        assert_eq!(numbered("12 no"), None);
        assert_eq!(median(vec![3.0, 1.0, 2.0, 10.0]), 2.5);
    }

    #[test]
    fn pages_are_chosen_from_one() {
        assert_eq!(select_pages(3, None).ok(), Some(vec![0, 1, 2]));
        assert_eq!(select_pages(3, Some(&[3, 1])).ok(), Some(vec![2, 0]));
        assert_eq!(select_pages(3, Some(&[9])).map_err(|e| e.to_string()), Err("the PDF has 3 pages; no page 9".to_owned()));
    }
}
