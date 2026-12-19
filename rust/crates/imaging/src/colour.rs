//! The grey of colours, and pictures that can be seen through laid on white paper, as Pillow does it.

/// `L = R * 299/1000 + G * 587/1000 + B * 114/1000`, rounded as Pillow does.
fn grey(r: u8, g: u8, b: u8) -> u8 {
    ((u32::from(r) * 19595 + u32::from(g) * 38470 + u32::from(b) * 7471 + 0x8000) >> 16) as u8
}

/// `Image.convert("L")` of red, green and blue in turn.
pub fn grey_of_rgb(rgb: &[u8]) -> Vec<u8> {
    rgb.as_chunks::<3>().0.iter().map(|&[r, g, b]| grey(r, g, b)).collect()
}

/// `Image.alpha_composite(white, picture)` of red, green, blue and opacity in turn: what shows on white paper.
pub fn rgba_on_white(rgba: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(rgba.len());
    for p in rgba.as_chunks::<4>().0 {
        let a = u32::from(p[3]);
        if a == 0 {
            out.extend_from_slice(&[255, 255, 255, 255]);
            continue;
        }
        // AlphaComposite.c, 7 bits of precision; the paper is white and opaque
        let blend = 255 * (255 - a);
        let outa255 = a * 255 + blend;
        let coef1 = a * 255 * 255 * (1 << 7) / outa255;
        let coef2 = 255 * (1 << 7) - coef1;
        let shift = |v: u32| (((v >> 8) + v) >> 8) >> 7;
        for &c in &p[..3] {
            out.push(shift(u32::from(c) * coef1 + 255 * coef2 + (0x80 << 7)) as u8);
        }
        out.push(((((outa255 + 0x80) >> 8) + outa255 + 0x80) >> 8) as u8);
    }
    out
}

/// `Image.alpha_composite(white, picture).convert("L")`.
pub fn grey_of_rgba_on_white(rgba: &[u8]) -> Vec<u8> {
    rgba_on_white(rgba).as_chunks::<4>().0.iter().map(|&[r, g, b, _]| grey(r, g, b)).collect()
}
