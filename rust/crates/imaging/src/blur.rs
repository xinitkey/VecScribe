//! `ImageFilter.GaussianBlur` and `ImageFilter.BoxBlur` of Pillow 13: boxes of a fractional radius.

use crate::Grey;

/// `_gaussian_blur_radius`: the radius of the box that, three times over, blurs as much as a Gaussian of `radius`.
fn box_radius(radius: f32, passes: u32) -> f32 {
    let sigma2: f32 = radius * radius / passes as f32;
    let length = (12.0 * f64::from(sigma2) + 1.0).sqrt() as f32;
    let l = ((f64::from(length) - 1.0) / 2.0).floor() as f32;
    let mut a: f32 = (2.0 * l + 1.0) * (l * (l + 1.0) - 3.0 * sigma2);
    a /= 6.0 * (sigma2 - (l + 1.0) * (l + 1.0));
    l + a
}

/// `ImagingLineBoxBlur8`: one row, the edge pixels going on beyond the edges.
fn blur_line(out: &mut [u8], line: &[u8], radius: usize, edges: (usize, usize), ww: u32, fw: u32) {
    let last = line.len() - 1;
    let (edge_a, edge_b) = edges;
    let px = |i: usize| u32::from(line[i]);
    let save = |bulk: u32| (bulk.wrapping_add(1 << 23) >> 24) as u8;
    // the sum for the pixel before the first one: the first one radius + 1 times, then up to radius - 1
    let mut acc = px(0) * (radius as u32 + 1);
    for x in 0..edge_a.saturating_sub(1) {
        acc += px(x);
    }
    acc += px(last) * (radius + 1 - edge_a) as u32;
    let mut step = |x: usize, subtract: usize, add: usize, left: usize, right: usize| {
        acc = acc.wrapping_add(px(add)).wrapping_sub(px(subtract));
        let bulk = acc.wrapping_mul(ww).wrapping_add((px(left) + px(right)).wrapping_mul(fw));
        out[x] = save(bulk);
    };
    if edge_a <= edge_b {
        for x in 0..edge_a {
            step(x, 0, x + radius, 0, x + radius + 1);
        }
        for x in edge_a..edge_b {
            step(x, x - radius - 1, x + radius, x - radius - 1, x + radius + 1);
        }
        for x in edge_b..=last {
            step(x, x - radius - 1, last, x - radius - 1, last);
        }
    } else {
        for x in 0..edge_b {
            step(x, 0, x + radius, 0, x + radius + 1);
        }
        for x in edge_b..edge_a {
            step(x, 0, last, 0, last);
        }
        for x in edge_a..=last {
            step(x, x - radius - 1, last, x - radius - 1, last);
        }
    }
}

/// `ImagingHorizontalBoxBlur`.
fn blur_rows(g: &Grey, radius: f32) -> Grey {
    let r = radius as usize;
    let ww = (16_777_216.0_f32 / (radius * 2.0 + 1.0)) as u32;
    let fw = ((1_u32 << 24) - (r as u32 * 2 + 1) * ww) / 2;
    let edges = ((r + 1).min(g.width()), g.width().saturating_sub(r + 1));
    let mut out = vec![0; g.pixels().len()];
    for (y, row) in out.chunks_mut(g.width()).enumerate() {
        blur_line(row, g.row(y), r, edges, ww, fw);
    }
    Grey::new(g.width(), g.height(), out)
}

impl Grey {
    /// `Image.filter(ImageFilter.BoxBlur(radius))`: the mean of the 2 × `radius` + 1 pixels around, across and
    /// then down; a fractional radius takes the farthest pixels in part.
    pub fn box_blur(&self, radius: f32) -> Self {
        self.boxes(radius, 1)
    }

    /// `Image.filter(ImageFilter.GaussianBlur(radius))`: three box blurs.
    pub fn gaussian_blur(&self, radius: f32) -> Self {
        if radius == 0.0 {
            return self.clone();
        }
        self.boxes(box_radius(radius, 3), 3)
    }

    /// `ImagingBoxBlur`.
    fn boxes(&self, radius: f32, passes: usize) -> Self {
        if radius == 0.0 || self.width() == 0 || self.height() == 0 {
            return self.clone();
        }
        let mut g = self.clone();
        for _ in 0..passes {
            g = blur_rows(&g, radius);
        }
        let mut t = g.transposed();
        for _ in 0..passes {
            t = blur_rows(&t, radius);
        }
        t.transposed()
    }
}
