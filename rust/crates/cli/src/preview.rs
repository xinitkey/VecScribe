//! `preview.py`: a picture of a sheet with its printed grid, as the program draws it.

use vecscribe_geometry::Point;
use vecscribe_layout::SheetSpec;

const PAPER: [u8; 3] = [250, 250, 247];
const GRID: [u8; 3] = [190, 208, 226];
const INK: [u8; 3] = [25, 25, 45];
/// Drawn this many times larger and then made smaller, so that edges are smooth.
const SUPERSAMPLE: usize = 2;
/// Of the picture.
const PX_PER_MM: f64 = 6.0;
/// Of the line drawn.
const PEN_MM: f64 = 0.4;

/// What is drawn where, before it is made smaller.
struct Canvas {
    /// In pixels of the picture.
    width: usize,
    height: usize,
    /// For every pixel of the picture, two bits for each of the pixels it is made of: grid and ink.
    v: Vec<u8>,
}

/// How many pixels a pixel of the picture is made of.
const PARTS: usize = SUPERSAMPLE * SUPERSAMPLE;
const GRID_BIT: u8 = 1;
const INK_BIT: u8 = 2;

impl Canvas {
    fn mark(&mut self, x: usize, y: usize, bit: u8) {
        let part = y % SUPERSAMPLE * SUPERSAMPLE + x % SUPERSAMPLE;
        self.v[y / SUPERSAMPLE * self.width + x / SUPERSAMPLE] |= bit << (2 * part);
    }

    /// Ink on the pixels whose middle is no farther than `r` from the segment, so that segments of a stroke join round
    /// and its ends are round, as a pen draws them.
    fn segment(&mut self, a: (f64, f64), b: (f64, f64), r: f64) {
        let (x0, x1) = (a.0.min(b.0) - r, a.0.max(b.0) + r);
        let (y0, y1) = (a.1.min(b.1) - r, a.1.max(b.1) + r);
        let (width, height) = (self.width * SUPERSAMPLE, self.height * SUPERSAMPLE);
        let last = |v: f64, n: usize| (v.floor().max(0.0) as usize).min(n);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length2 = dx * dx + dy * dy;
        // a row meets the band along a steep line in a short piece; a level line has few rows
        let steep = dy.abs() > r;
        let half = r * length2.sqrt() / dy.abs();
        for y in last(y0, height)..last(y1 + 1.0, height) {
            let py = y as f64 + 0.5;
            let (mut from, mut to) = (x0, x1);
            if steep {
                let middle = a.0 + (py - a.1) * dx / dy;
                (from, to) = (from.max(middle - half - 1.0), to.min(middle + half + 1.0));
            }
            for x in last(from, width)..last(to + 1.0, width) {
                let px = x as f64 + 0.5;
                let t = if length2 > 0.0 { (((px - a.0) * dx + (py - a.1) * dy) / length2).clamp(0.0, 1.0) } else { 0.0 };
                let (ex, ey) = (a.0 + t * dx - px, a.1 + t * dy - py);
                if ex * ex + ey * ey <= r * r {
                    self.mark(x, y, INK_BIT);
                }
            }
        }
    }
}

/// The colour of a pixel of the picture by its bits in a [`Canvas`]: the mean of the square it stands for.
fn mean(bits: u8) -> [u8; 3] {
    let parts = (0..PARTS).map(|part| bits >> (2 * part));
    let colours = parts.map(|bits| {
        if bits & INK_BIT != 0 {
            INK
        } else if bits & GRID_BIT != 0 {
            GRID
        } else {
            PAPER
        }
    });
    let sum = colours.fold([0_u32; 3], |sum, c| std::array::from_fn(|i| sum[i] + u32::from(c[i])));
    let n = PARTS as u32;
    sum.map(|s| ((s + n / 2) / n) as u8)
}

/// `render_sheet`: the strokes, in mm from the sheet's top left corner, on paper with its grid, as PNG.
///
/// # Errors
///
/// When the picture cannot be encoded.
pub fn render_sheet(strokes: &[Vec<Point>], sheet: &SheetSpec) -> Result<Vec<u8>, String> {
    let k = PX_PER_MM * SUPERSAMPLE as f64;
    let (width, height) = ((sheet.width * k).round().max(1.0) as usize, (sheet.height * k).round().max(1.0) as usize);
    let (w, h) = (width / SUPERSAMPLE, height / SUPERSAMPLE);
    let mut canvas = Canvas { width: w, height: h, v: vec![0; w * h] };
    if sheet.cell > 0.0 {
        // `line` pixels across, as Pillow draws a straight line of that width
        let line = (0.12 * k).round().max(1.0);
        let first = |at: f64| (at * k - line / 2.0).round().max(0.0) as usize;
        let mut x = sheet.grid_x.rem_euclid(sheet.cell);
        while x <= sheet.width {
            for column in (first(x)..first(x) + line as usize).filter(|&c| c < w * SUPERSAMPLE) {
                (0..h * SUPERSAMPLE).for_each(|row| canvas.mark(column, row, GRID_BIT));
            }
            x += sheet.cell;
        }
        let mut y = sheet.grid_y.rem_euclid(sheet.cell);
        while y <= sheet.height {
            for row in (first(y)..first(y) + line as usize).filter(|&r| r < h * SUPERSAMPLE) {
                (0..w * SUPERSAMPLE).for_each(|column| canvas.mark(column, row, GRID_BIT));
            }
            y += sheet.cell;
        }
    }
    let r = (PEN_MM * k).round().max(1.0) / 2.0;
    for stroke in strokes {
        let points = || stroke.iter().map(|p| (p.x * k, p.y * k));
        if let [only] = stroke[..] {
            let dot = (only.x * k, only.y * k);
            canvas.segment(dot, dot, r);
        }
        points().zip(points().skip(1)).for_each(|(a, b)| canvas.segment(a, b, r));
    }
    let colours: Vec<[u8; 3]> = (0..=u8::MAX).map(mean).collect();
    let rgb: Vec<u8> = canvas.v.iter().flat_map(|&bits| colours[usize::from(bits)]).collect();
    drop(canvas);
    let mut out = Vec::new();
    let mut png = png::Encoder::new(&mut out, w as u32, h as u32);
    png.set_color(png::ColorType::Rgb);
    png.set_depth(png::BitDepth::Eight);
    png.set_compression(png::Compression::High);
    let mut writer = png.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Map;

    #[test]
    fn a_sheet_has_its_grid_and_its_ink() {
        let sheet = SheetSpec::named("notebook", &Map::new()).expect("a sheet");
        let stroke = vec![Point::new(20.0, 20.0), Point::new(60.0, 20.0)];
        let png = render_sheet(&[stroke, vec![Point::new(80.0, 80.0)]], &sheet).expect("a picture");
        let decoder = png::Decoder::new(std::io::Cursor::new(png));
        let mut reader = decoder.read_info().expect("a header");
        let mut rgb = vec![0; reader.output_buffer_size().expect("a size")];
        let frame = reader.next_frame(&mut rgb).expect("pixels");
        let (w, h) = (frame.width as usize, frame.height as usize);
        assert_eq!((w, h), ((sheet.width * PX_PER_MM).round() as usize, (sheet.height * PX_PER_MM).round() as usize));
        let at = |x: f64, y: f64| {
            let i = ((y * PX_PER_MM) as usize * w + (x * PX_PER_MM) as usize) * 3;
            [rgb[i], rgb[i + 1], rgb[i + 2]]
        };
        assert_eq!(at(40.0, 20.0), INK, "on the line");
        assert_eq!(at(80.0, 80.0), INK, "a dot");
        assert_ne!(at(40.0, 23.3), INK, "beside it");
        let cell = sheet.cell;
        let grid = sheet.grid_x.rem_euclid(cell) + 2.0 * cell;
        assert_ne!(at(grid, 100.3), PAPER, "the grid");
    }
}
