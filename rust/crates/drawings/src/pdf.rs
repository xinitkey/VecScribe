//! Vector PDF: every line and filled shape of a page, and its letters where they stand, as pypdfium2 reads them.

use vecscribe_geometry::Point;
use vecscribe_geometry::python::{cos_sin, largest, max, min, smallest};
use vecscribe_pdfium::{Object, PAGEOBJ_FORM, PAGEOBJ_PATH, Page, PdfError, SEGMENT_BEZIERTO, SEGMENT_MOVETO, TextPage, pdfium};
use vecscribe_pictures::DrawError;
use vecscribe_pictures::lettering::Sheet;
use vecscribe_text::is_space;

use crate::{NO_CODE, cubic, refusal};

/// Mm in a point.
const K: f64 = 25.4 / 72.0;

type Matrix = [f64; 6];

fn failed(e: &PdfError) -> DrawError {
    refusal(NO_CODE, e.to_string())
}

/// `_read_pdf`: the lines and letters of a page, from 1.
pub(crate) fn read(data: &[u8], sheet: &mut Sheet, page: usize) -> Result<(), DrawError> {
    let pdfium = pdfium().map_err(|e| failed(&e))?;
    let doc = pdfium.open(data).map_err(|e| refusal(NO_CODE, format!("cannot read the PDF: {e}")))?;
    let total = doc.len();
    if !(1..=total).contains(&page) {
        return Err(refusal(NO_CODE, format!("the PDF has {total} pages; no page {page}")));
    }
    let p = doc.page(page - 1).map_err(|e| failed(&e))?;
    pdf_paths(&p, sheet)?;
    let text = p.text().map_err(|e| failed(&e))?;
    pdf_text(&text, &Place::of(&p)?, sheet)
}

/// What takes the lines and filled shapes of a page: a sheet, or the lines of tables.
pub(crate) trait Paths {
    /// A line through points, so wide (mm), with its dashes from `start`.
    fn line(&mut self, points: Vec<Point>, weight: f64, dashes: Vec<f64>, start: f64) -> Result<(), DrawError>;
    /// Shapes filled in.
    fn fill(&mut self, loops: Vec<Vec<Point>>, weight: f64) -> Result<(), DrawError>;
}

impl Paths for Sheet {
    fn line(&mut self, points: Vec<Point>, weight: f64, dashes: Vec<f64>, start: f64) -> Result<(), DrawError> {
        self.add_from(points, weight, dashes, start)
    }

    fn fill(&mut self, loops: Vec<Vec<Point>>, weight: f64) -> Result<(), DrawError> {
        Sheet::fill(self, loops, weight)
    }
}

/// From the points of a page to mm from its top left corner, the way it is shown.
pub(crate) struct Place {
    /// Degrees, clockwise.
    pub(crate) turn: u32,
    width: f64,
    height: f64,
}

impl Place {
    pub(crate) fn of(page: &Page<'_>) -> Result<Self, DrawError> {
        Self::try_of(page).map_err(|e| failed(&e))
    }

    pub(crate) fn try_of(page: &Page<'_>) -> Result<Self, PdfError> {
        Ok(Self { turn: page.rotation()?, width: f64::from(page.width()), height: f64::from(page.height()) })
    }

    /// `pdf_turn`: where a point of the page is when it is shown turned, in points, y up.
    pub(crate) fn turned(&self, x: f64, y: f64) -> (f64, f64) {
        let (w, h) = (self.width, self.height);
        match self.turn {
            90 => (y, h - x),
            180 => (w - x, h - y),
            270 => (w - y, x),
            _ => (x, y),
        }
    }

    pub(crate) fn at(&self, x: f64, y: f64) -> Point {
        let (x, y) = self.turned(x, y);
        Point::new(x * K, (self.height - y) * K)
    }
}

/// `pdf_paths`: every line and filled shape of a page, in mm from its top left corner.
pub(crate) fn pdf_paths(page: &Page<'_>, sheet: &mut impl Paths) -> Result<(), DrawError> {
    let place = Place::of(page)?;
    walk(&page.objects(), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0, &place, sheet)
}

fn walk(objects: &[Object<'_>], m: Matrix, depth: usize, place: &Place, sheet: &mut impl Paths) -> Result<(), DrawError> {
    for obj in objects {
        let kind = obj.kind();
        let own = times(obj.matrix().map(f64::from), m);
        if kind == PAGEOBJ_PATH {
            path(obj, own, place, sheet)?;
        } else if kind == PAGEOBJ_FORM && depth < 8 {
            walk(&obj.form_objects(), own, depth + 1, place, sheet)?;
        }
    }
    Ok(())
}

fn times(m: Matrix, n: Matrix) -> Matrix {
    let [a, b, cc, d, e, f] = m;
    let [aa, bb, c, dd, ee, ff] = n;
    [a * aa + b * c, a * bb + b * dd, cc * aa + d * c, cc * bb + d * dd, e * aa + f * c + ee, e * bb + f * dd + ff]
}

fn path(obj: &Object<'_>, m: Matrix, place: &Place, sheet: &mut impl Paths) -> Result<(), DrawError> {
    let (fill, stroke) = obj.draw_mode();
    let colours = if stroke { obj.stroke_color() } else { obj.fill_color() };
    if !(fill != 0 || stroke) || colours[..3].iter().min().is_some_and(|&c| c > 250) || colours[3] == 0 {
        return Ok(()); // nothing, or white
    }
    let point = |x: f64, y: f64| place.at(x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]);
    let mut loops: Vec<Vec<Point>> = Vec::new();
    let mut bezier: Vec<Point> = Vec::new();
    for seg in obj.segments() {
        let p = point(f64::from(seg.x), f64::from(seg.y));
        match loops.last_mut() {
            Some(current) if seg.kind != SEGMENT_MOVETO => {
                if seg.kind == SEGMENT_BEZIERTO {
                    bezier.push(p);
                    if let [p1, p2, p3] = bezier[..] {
                        let from = current[current.len() - 1];
                        let chords =
                            cubic(from, p1, p2, p3).ok_or_else(|| refusal(NO_CODE, "cannot convert float NaN to integer"))?;
                        current.extend_from_slice(&chords[1..]);
                        bezier.clear();
                    }
                } else {
                    current.push(p);
                }
            }
            _ => loops.push(vec![p]),
        }
        let current = loops.last_mut().expect("a loop was begun");
        if seg.close && current[0] != current[current.len() - 1] {
            current.push(current[0]);
        }
    }
    if !stroke {
        return sheet.fill(loops, 0.0);
    }
    let size = (m[0] * m[3] - m[1] * m[2]).abs().sqrt() * K;
    let width = f64::from(obj.stroke_width());
    let phase = f64::from(obj.dash_phase());
    let array = obj.dash_array();
    let mut pattern: Vec<f64> = array.iter().map(|&v| f64::from(v) * size).collect();
    if array.len() % 2 == 1 {
        pattern.extend_from_within(..);
    }
    for points in loops {
        if points.len() > 1 {
            sheet.line(points, width * size, pattern.clone(), phase * size)?;
        }
    }
    Ok(())
}

/// `str.isprintable` of Python 3.13 for one character of the Basic Multilingual Plane.
fn is_printable(c: char) -> bool {
    let c = u32::from(c);
    UNPRINTABLE
        .binary_search_by(|&(a, b)| {
            if b < c {
                std::cmp::Ordering::Less
            } else if a > c {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_err()
}

/// `_pdf_text`: every character where it stands; its box tells the size, whatever the font claims.
fn pdf_text(text: &TextPage<'_>, place: &Place, sheet: &mut Sheet) -> Result<(), DrawError> {
    for i in 0..text.count_chars() {
        let units = text.char_text(i);
        let decoded: String = char::decode_utf16(units).filter_map(Result::ok).collect();
        let mut chars = decoded.chars();
        let (Some(ch), None) = (chars.next(), chars.next()) else { continue };
        if is_space(ch) || !is_printable(ch) {
            continue;
        }
        let Some(shape) = sheet.letter(ch).0 else { continue };
        let Some((x, y)) = text.char_origin(i) else { continue };
        let angle = -f64::from(text.char_angle(i)); // pdfium counts clockwise
        let (cos, sin) = cos_sin(angle);
        let (left, bottom, right, top) = text.char_box(i).map_err(|e| failed(&e))?;
        let upright = sin.abs() < 0.5;
        let (wide, tall) = if upright { (right - left, top - bottom) } else { (top - bottom, right - left) };
        let ys = || shape.strokes.iter().flatten().map(|p| p.y);
        let (Some(high), Some(low)) = (largest(ys()), smallest(ys())) else {
            return Err(refusal(NO_CODE, "max() iterable argument is empty"));
        };
        let ink = high - low;
        let unit = if tall <= 0.0 || ink <= 0.05 { text.font_size(i) * 0.48 } else { tall / ink };
        let sx = if shape.width * unit > 0.0 && wide > 0.0 { min(max(wide / (shape.width * unit), 0.5), 2.0) } else { 1.0 };
        let (ox, oy) = if upright && cos > 0.0 && ink > 0.05 { (left, bottom + high * unit) } else { (x, y) };
        for s in &shape.strokes {
            let points = s
                .iter()
                .map(|p| place.at(ox + p.x * unit * sx * cos + p.y * unit * sin, oy + p.x * unit * sx * sin - p.y * unit * cos))
                .collect();
            sheet.add(points, 0.0, Vec::new())?;
        }
    }
    Ok(())
}

/// Runs of characters `str.isprintable` of Python 3.13 refuses, first and last.
#[rustfmt::skip]
static UNPRINTABLE: &[(u32, u32)] = &[
    (0x0, 0x1f), (0x7f, 0xa0), (0xad, 0xad), (0x378, 0x379), (0x380, 0x383), (0x38b, 0x38b), (0x38d, 0x38d),
    (0x3a2, 0x3a2), (0x530, 0x530), (0x557, 0x558), (0x58b, 0x58c), (0x590, 0x590), (0x5c8, 0x5cf), (0x5eb, 0x5ee),
    (0x5f5, 0x605), (0x61c, 0x61c), (0x6dd, 0x6dd), (0x70e, 0x70f), (0x74b, 0x74c), (0x7b2, 0x7bf), (0x7fb, 0x7fc),
    (0x82e, 0x82f), (0x83f, 0x83f), (0x85c, 0x85d), (0x85f, 0x85f), (0x86b, 0x86f), (0x88f, 0x897), (0x8e2, 0x8e2),
    (0x984, 0x984), (0x98d, 0x98e), (0x991, 0x992), (0x9a9, 0x9a9), (0x9b1, 0x9b1), (0x9b3, 0x9b5), (0x9ba, 0x9bb),
    (0x9c5, 0x9c6), (0x9c9, 0x9ca), (0x9cf, 0x9d6), (0x9d8, 0x9db), (0x9de, 0x9de), (0x9e4, 0x9e5), (0x9ff, 0xa00),
    (0xa04, 0xa04), (0xa0b, 0xa0e), (0xa11, 0xa12), (0xa29, 0xa29), (0xa31, 0xa31), (0xa34, 0xa34), (0xa37, 0xa37),
    (0xa3a, 0xa3b), (0xa3d, 0xa3d), (0xa43, 0xa46), (0xa49, 0xa4a), (0xa4e, 0xa50), (0xa52, 0xa58), (0xa5d, 0xa5d),
    (0xa5f, 0xa65), (0xa77, 0xa80), (0xa84, 0xa84), (0xa8e, 0xa8e), (0xa92, 0xa92), (0xaa9, 0xaa9), (0xab1, 0xab1),
    (0xab4, 0xab4), (0xaba, 0xabb), (0xac6, 0xac6), (0xaca, 0xaca), (0xace, 0xacf), (0xad1, 0xadf), (0xae4, 0xae5),
    (0xaf2, 0xaf8), (0xb00, 0xb00), (0xb04, 0xb04), (0xb0d, 0xb0e), (0xb11, 0xb12), (0xb29, 0xb29), (0xb31, 0xb31),
    (0xb34, 0xb34), (0xb3a, 0xb3b), (0xb45, 0xb46), (0xb49, 0xb4a), (0xb4e, 0xb54), (0xb58, 0xb5b), (0xb5e, 0xb5e),
    (0xb64, 0xb65), (0xb78, 0xb81), (0xb84, 0xb84), (0xb8b, 0xb8d), (0xb91, 0xb91), (0xb96, 0xb98), (0xb9b, 0xb9b),
    (0xb9d, 0xb9d), (0xba0, 0xba2), (0xba5, 0xba7), (0xbab, 0xbad), (0xbba, 0xbbd), (0xbc3, 0xbc5), (0xbc9, 0xbc9),
    (0xbce, 0xbcf), (0xbd1, 0xbd6), (0xbd8, 0xbe5), (0xbfb, 0xbff), (0xc0d, 0xc0d), (0xc11, 0xc11), (0xc29, 0xc29),
    (0xc3a, 0xc3b), (0xc45, 0xc45), (0xc49, 0xc49), (0xc4e, 0xc54), (0xc57, 0xc57), (0xc5b, 0xc5c), (0xc5e, 0xc5f),
    (0xc64, 0xc65), (0xc70, 0xc76), (0xc8d, 0xc8d), (0xc91, 0xc91), (0xca9, 0xca9), (0xcb4, 0xcb4), (0xcba, 0xcbb),
    (0xcc5, 0xcc5), (0xcc9, 0xcc9), (0xcce, 0xcd4), (0xcd7, 0xcdc), (0xcdf, 0xcdf), (0xce4, 0xce5), (0xcf0, 0xcf0),
    (0xcf4, 0xcff), (0xd0d, 0xd0d), (0xd11, 0xd11), (0xd45, 0xd45), (0xd49, 0xd49), (0xd50, 0xd53), (0xd64, 0xd65),
    (0xd80, 0xd80), (0xd84, 0xd84), (0xd97, 0xd99), (0xdb2, 0xdb2), (0xdbc, 0xdbc), (0xdbe, 0xdbf), (0xdc7, 0xdc9),
    (0xdcb, 0xdce), (0xdd5, 0xdd5), (0xdd7, 0xdd7), (0xde0, 0xde5), (0xdf0, 0xdf1), (0xdf5, 0xe00), (0xe3b, 0xe3e),
    (0xe5c, 0xe80), (0xe83, 0xe83), (0xe85, 0xe85), (0xe8b, 0xe8b), (0xea4, 0xea4), (0xea6, 0xea6), (0xebe, 0xebf),
    (0xec5, 0xec5), (0xec7, 0xec7), (0xecf, 0xecf), (0xeda, 0xedb), (0xee0, 0xeff), (0xf48, 0xf48), (0xf6d, 0xf70),
    (0xf98, 0xf98), (0xfbd, 0xfbd), (0xfcd, 0xfcd), (0xfdb, 0xfff), (0x10c6, 0x10c6), (0x10c8, 0x10cc),
    (0x10ce, 0x10cf), (0x1249, 0x1249), (0x124e, 0x124f), (0x1257, 0x1257), (0x1259, 0x1259), (0x125e, 0x125f),
    (0x1289, 0x1289), (0x128e, 0x128f), (0x12b1, 0x12b1), (0x12b6, 0x12b7), (0x12bf, 0x12bf), (0x12c1, 0x12c1),
    (0x12c6, 0x12c7), (0x12d7, 0x12d7), (0x1311, 0x1311), (0x1316, 0x1317), (0x135b, 0x135c), (0x137d, 0x137f),
    (0x139a, 0x139f), (0x13f6, 0x13f7), (0x13fe, 0x13ff), (0x1680, 0x1680), (0x169d, 0x169f), (0x16f9, 0x16ff),
    (0x1716, 0x171e), (0x1737, 0x173f), (0x1754, 0x175f), (0x176d, 0x176d), (0x1771, 0x1771), (0x1774, 0x177f),
    (0x17de, 0x17df), (0x17ea, 0x17ef), (0x17fa, 0x17ff), (0x180e, 0x180e), (0x181a, 0x181f), (0x1879, 0x187f),
    (0x18ab, 0x18af), (0x18f6, 0x18ff), (0x191f, 0x191f), (0x192c, 0x192f), (0x193c, 0x193f), (0x1941, 0x1943),
    (0x196e, 0x196f), (0x1975, 0x197f), (0x19ac, 0x19af), (0x19ca, 0x19cf), (0x19db, 0x19dd), (0x1a1c, 0x1a1d),
    (0x1a5f, 0x1a5f), (0x1a7d, 0x1a7e), (0x1a8a, 0x1a8f), (0x1a9a, 0x1a9f), (0x1aae, 0x1aaf), (0x1acf, 0x1aff),
    (0x1b4d, 0x1b4f), (0x1b7f, 0x1b7f), (0x1bf4, 0x1bfb), (0x1c38, 0x1c3a), (0x1c4a, 0x1c4c), (0x1c89, 0x1c8f),
    (0x1cbb, 0x1cbc), (0x1cc8, 0x1ccf), (0x1cfb, 0x1cff), (0x1f16, 0x1f17), (0x1f1e, 0x1f1f), (0x1f46, 0x1f47),
    (0x1f4e, 0x1f4f), (0x1f58, 0x1f58), (0x1f5a, 0x1f5a), (0x1f5c, 0x1f5c), (0x1f5e, 0x1f5e), (0x1f7e, 0x1f7f),
    (0x1fb5, 0x1fb5), (0x1fc5, 0x1fc5), (0x1fd4, 0x1fd5), (0x1fdc, 0x1fdc), (0x1ff0, 0x1ff1), (0x1ff5, 0x1ff5),
    (0x1fff, 0x200f), (0x2028, 0x202f), (0x205f, 0x206f), (0x2072, 0x2073), (0x208f, 0x208f), (0x209d, 0x209f),
    (0x20c1, 0x20cf), (0x20f1, 0x20ff), (0x218c, 0x218f), (0x2427, 0x243f), (0x244b, 0x245f), (0x2b74, 0x2b75),
    (0x2b96, 0x2b96), (0x2cf4, 0x2cf8), (0x2d26, 0x2d26), (0x2d28, 0x2d2c), (0x2d2e, 0x2d2f), (0x2d68, 0x2d6e),
    (0x2d71, 0x2d7e), (0x2d97, 0x2d9f), (0x2da7, 0x2da7), (0x2daf, 0x2daf), (0x2db7, 0x2db7), (0x2dbf, 0x2dbf),
    (0x2dc7, 0x2dc7), (0x2dcf, 0x2dcf), (0x2dd7, 0x2dd7), (0x2ddf, 0x2ddf), (0x2e5e, 0x2e7f), (0x2e9a, 0x2e9a),
    (0x2ef4, 0x2eff), (0x2fd6, 0x2fef), (0x3000, 0x3000), (0x3040, 0x3040), (0x3097, 0x3098), (0x3100, 0x3104),
    (0x3130, 0x3130), (0x318f, 0x318f), (0x31e4, 0x31ee), (0x321f, 0x321f), (0xa48d, 0xa48f), (0xa4c7, 0xa4cf),
    (0xa62c, 0xa63f), (0xa6f8, 0xa6ff), (0xa7cb, 0xa7cf), (0xa7d2, 0xa7d2), (0xa7d4, 0xa7d4), (0xa7da, 0xa7f1),
    (0xa82d, 0xa82f), (0xa83a, 0xa83f), (0xa878, 0xa87f), (0xa8c6, 0xa8cd), (0xa8da, 0xa8df), (0xa954, 0xa95e),
    (0xa97d, 0xa97f), (0xa9ce, 0xa9ce), (0xa9da, 0xa9dd), (0xa9ff, 0xa9ff), (0xaa37, 0xaa3f), (0xaa4e, 0xaa4f),
    (0xaa5a, 0xaa5b), (0xaac3, 0xaada), (0xaaf7, 0xab00), (0xab07, 0xab08), (0xab0f, 0xab10), (0xab17, 0xab1f),
    (0xab27, 0xab27), (0xab2f, 0xab2f), (0xab6c, 0xab6f), (0xabee, 0xabef), (0xabfa, 0xabff), (0xd7a4, 0xd7af),
    (0xd7c7, 0xd7ca), (0xd7fc, 0xd7ff), (0xe000, 0xf8ff), (0xfa6e, 0xfa6f), (0xfada, 0xfaff), (0xfb07, 0xfb12),
    (0xfb18, 0xfb1c), (0xfb37, 0xfb37), (0xfb3d, 0xfb3d), (0xfb3f, 0xfb3f), (0xfb42, 0xfb42), (0xfb45, 0xfb45),
    (0xfbc3, 0xfbd2), (0xfd90, 0xfd91), (0xfdc8, 0xfdce), (0xfdd0, 0xfdef), (0xfe1a, 0xfe1f), (0xfe53, 0xfe53),
    (0xfe67, 0xfe67), (0xfe6c, 0xfe6f), (0xfe75, 0xfe75), (0xfefd, 0xff00), (0xffbf, 0xffc1), (0xffc8, 0xffc9),
    (0xffd0, 0xffd1), (0xffd8, 0xffd9), (0xffdd, 0xffdf), (0xffe7, 0xffe7), (0xffef, 0xfffb), (0xfffe, 0xffff),
];
