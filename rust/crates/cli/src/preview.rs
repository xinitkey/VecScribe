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
    width: usize,
    height: usize,
    /// 0 paper, 1 grid, 2 ink.
    v: Vec<u8>,
}

impl Canvas {
    /// The pixels whose middle is no farther than `r` from the segment become `what`, so that segments of a stroke
    /// join round and its ends are round, as a pen draws them.
    fn segment(&mut self, a: (f64, f64), b: (f64, f64), r: f64, what: u8) {
        let (x0, x1) = (a.0.min(b.0) - r, a.0.max(b.0) + r);
        let (y0, y1) = (a.1.min(b.1) - r, a.1.max(b.1) + r);
        let last = |v: f64, n: usize| (v.floor().max(0.0) as usize).min(n);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let length2 = dx * dx + dy * dy;
        for y in last(y0, self.height)..last(y1 + 1.0, self.height) {
            for x in last(x0, self.width)..last(x1 + 1.0, self.width) {
                let (px, py) = (x as f64 + 0.5, y as f64 + 0.5);
                let t = if length2 > 0.0 { (((px - a.0) * dx + (py - a.1) * dy) / length2).clamp(0.0, 1.0) } else { 0.0 };
                let (ex, ey) = (a.0 + t * dx - px, a.1 + t * dy - py);
                if ex * ex + ey * ey <= r * r {
                    let at = &mut self.v[y * self.width + x];
                    *at = (*at).max(what);
                }
            }
        }
    }
}

/// `render_sheet`: the strokes, in mm from the sheet's top left corner, on paper with its grid, as PNG.
///
/// # Errors
///
/// When the picture cannot be encoded.
pub fn render_sheet(strokes: &[Vec<Point>], sheet: &SheetSpec) -> Result<Vec<u8>, String> {
    let k = PX_PER_MM * SUPERSAMPLE as f64;
    let (width, height) = ((sheet.width * k).round().max(1.0) as usize, (sheet.height * k).round().max(1.0) as usize);
    let mut canvas = Canvas { width, height, v: vec![0; width * height] };
    if sheet.cell > 0.0 {
        // `line` pixels across, as Pillow draws a straight line of that width
        let line = (0.12 * k).round().max(1.0);
        let first = |at: f64| (at * k - line / 2.0).round().max(0.0) as usize;
        let mut x = sheet.grid_x.rem_euclid(sheet.cell);
        while x <= sheet.width {
            for column in (first(x)..first(x) + line as usize).filter(|&c| c < width) {
                for row in 0..height {
                    canvas.v[row * width + column] = canvas.v[row * width + column].max(1);
                }
            }
            x += sheet.cell;
        }
        let mut y = sheet.grid_y.rem_euclid(sheet.cell);
        while y <= sheet.height {
            for row in (first(y)..first(y) + line as usize).filter(|&r| r < height) {
                for v in &mut canvas.v[row * width..(row + 1) * width] {
                    *v = (*v).max(1);
                }
            }
            y += sheet.cell;
        }
    }
    let r = (PEN_MM * k).round().max(1.0) / 2.0;
    for stroke in strokes {
        let points: Vec<(f64, f64)> = stroke.iter().map(|p| (p.x * k, p.y * k)).collect();
        match points.as_slice() {
            [] => {}
            [only] => canvas.segment(*only, *only, r, 2),
            _ => {
                for pair in points.windows(2) {
                    canvas.segment(pair[0], pair[1], r, 2);
                }
            }
        }
    }
    // each pixel of the picture is the mean of the square it stands for
    let (w, h) = (width / SUPERSAMPLE, height / SUPERSAMPLE);
    let colours = [PAPER, GRID, INK];
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0_u32; 3];
            for dy in 0..SUPERSAMPLE {
                for dx in 0..SUPERSAMPLE {
                    let c = colours[usize::from(canvas.v[(y * SUPERSAMPLE + dy) * width + x * SUPERSAMPLE + dx])];
                    for (s, &v) in sum.iter_mut().zip(&c) {
                        *s += u32::from(v);
                    }
                }
            }
            let n = (SUPERSAMPLE * SUPERSAMPLE) as u32;
            rgb.extend(sum.map(|s| ((s + n / 2) / n) as u8));
        }
    }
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
