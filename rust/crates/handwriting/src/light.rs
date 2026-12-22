//! How dark every place is against the paper around it, whatever light falls on the sheet.

use vecscribe_geometry::in_parallel;
use vecscribe_imaging::Grey;

/// The part of the light that ink takes away, 0 to 255, for every pixel of a straightened sheet with `px` pixels to the
/// millimetre.
pub(crate) fn darkness(page: &Grey, px: f64) -> Grey {
    let side = px.round().max(1.0) as usize;
    let paper = paper(page, side);
    let (width, height) = (page.width(), page.height());
    let rows = in_parallel(height, |y| {
        // the light between the middles of the four squares around
        let (upper, lower, down) = between(y, side, paper.height());
        let light: Vec<f32> = (0..paper.width())
            .map(|x| f32::from(paper.at(x, upper)) * (1.0 - down) + f32::from(paper.at(x, lower)) * down)
            .collect();
        let row = page.row(y).iter().enumerate();
        row.map(|(x, &v)| {
            let (left, right, along) = between(x, side, light.len());
            let light = light[left] * (1.0 - along) + light[right] * along;
            ((1.0 - f32::from(v) / light.max(1.0)).max(0.0) * 255.0 + 0.5) as u8
        })
        .collect::<Vec<u8>>()
    });
    Grey::new(width, height, rows.concat())
}

/// The two squares a pixel is between the middles of, and how far it is on the way to the second.
fn between(at: usize, side: usize, count: usize) -> (usize, usize, f32) {
    let at = ((at as f32 + 0.5) / side as f32 - 0.5).max(0.0);
    let first = (at as usize).min(count - 1);
    (first, (first + 1).min(count - 1), at - first as f32)
}

/// How light the paper itself is, a pixel for each square of `side` pixels.
fn paper(page: &Grey, side: usize) -> Grey {
    /// Squares across the widest thing on the sheet: a corner mark.
    const WIDEST: usize = 11;
    let (width, height) = (page.width().div_ceil(side), page.height().div_ceil(side));
    let rows = in_parallel(height, |row| {
        let lines = row * side..((row + 1) * side).min(page.height());
        (0..width)
            .map(|column| {
                let part = column * side..((column + 1) * side).min(page.width());
                let mut tones: Vec<u8> = lines.clone().flat_map(|y| page.row(y)[part.clone()].iter().copied()).collect();
                let at = tones.len() * 3 / 4;
                *tones.select_nth_unstable(at).1
            })
            .collect::<Vec<u8>>()
    });
    Grey::new(width, height, rows.concat()).max_filter(WIDEST).min_filter(WIDEST).gaussian_blur(1.0)
}

/// The tone that `share` of the pixels are not lighter than.
pub(crate) fn percentile(picture: &Grey, share: f64) -> u8 {
    let mut counts = [0_usize; 256];
    for &v in picture.pixels() {
        counts[usize::from(v)] += 1;
    }
    tone_at(&counts, share)
}

/// The tone that `share` of what was counted is not above.
pub(crate) fn tone_at(counts: &[usize; 256], share: f64) -> u8 {
    let wanted = counts.iter().sum::<usize>() as f64 * share;
    let mut sum = 0;
    let found = counts.iter().position(|&n| {
        sum += n;
        sum as f64 >= wanted
    });
    found.unwrap_or(255) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shadow_is_no_ink_and_ink_in_it_is_as_dark_as_elsewhere() {
        // light falls off to the right, the lower half is in the shade, two lines cross both
        let light = |x: usize, y: usize| (230.0 - 0.3 * x as f64) * if y > 100 { 0.6 } else { 1.0 };
        let ink = |x: usize| (40..43).contains(&x) || (150..153).contains(&x);
        let pixels = (0..200 * 200).map(|i| (light(i % 200, i / 200) * if ink(i % 200) { 0.3 } else { 1.0 }) as u8).collect();
        let dark = darkness(&Grey::new(200, 200, pixels), 5.0);
        for y in (5..195).filter(|y| !(92..110).contains(y)) {
            for x in 5..195 {
                let d = dark.at(x, y);
                assert!(if ink(x) { (165..=190).contains(&d) } else { d <= 14 }, "{x} {y}: {d}");
            }
        }
    }
}
