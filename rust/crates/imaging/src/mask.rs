//! Masks of ink: their one-pixel skeleton and how far each ink pixel is from the paper.

/// Ink or paper for every pixel, row by row from the top left corner.
#[derive(Clone, PartialEq, Eq)]
pub struct Mask {
    width: usize,
    height: usize,
    ink: Vec<bool>,
}

impl std::fmt::Debug for Mask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Mask({} x {}, {} inked)", self.width, self.height, self.ink.iter().filter(|&&v| v).count())
    }
}

/// Neighbours clockwise from north: P2..P9 in the notation of Zhang and Suen.
const RING: [(isize, isize); 8] = [(-1, 0), (-1, 1), (0, 1), (1, 1), (1, 0), (1, -1), (0, -1), (-1, -1)];
/// Neighbours counter-clockwise from east, as Yokoi counts them.
const YOKOI: [(isize, isize); 8] = [(0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1), (1, 0), (1, 1)];
/// Ink in the 5 × 5 pixels around the end of a line that is thin already.
const THIN_END: u32 = 6;

impl Mask {
    /// # Panics
    /// When there are not `width` × `height` pixels.
    pub fn new(width: usize, height: usize, ink: Vec<bool>) -> Self {
        assert_eq!(ink.len(), width * height, "{width} x {height} pixels expected");
        Self { width, height, ink }
    }

    /// Pixels across.
    pub fn width(&self) -> usize {
        self.width
    }

    /// Pixels down.
    pub fn height(&self) -> usize {
        self.height
    }

    /// Row by row.
    pub fn ink(&self) -> &[bool] {
        &self.ink
    }

    /// Whether there is ink in column `x` of row `y`; none outside.
    pub fn at(&self, x: isize, y: isize) -> bool {
        x >= 0
            && y >= 0
            && (x as usize) < self.width
            && (y as usize) < self.height
            && self.ink[y as usize * self.width + x as usize]
    }

    /// Whether there is any ink.
    pub fn any(&self) -> bool {
        self.ink.contains(&true)
    }

    fn ring(&self, x: usize, y: usize, order: &[(isize, isize); 8]) -> [bool; 8] {
        order.map(|(dy, dx)| self.at(x as isize + dx, y as isize + dy))
    }

    /// Whether one sub-iteration of Zhang and Suen takes this ink pixel away. It depends on the pixels at most two
    /// away.
    fn removable_at(&self, x: usize, y: usize, second: bool) -> bool {
        let n = self.ring(x, y, &RING);
        let count = n.iter().filter(|&&v| v).count();
        let rises = (0..8).filter(|&k| !n[k] && n[(k + 1) % 8]).count();
        let (north, east, south, west) = (n[0], n[2], n[4], n[6]);
        let edges = if second {
            !(north && east && west) && !(north && south && west)
        } else {
            !(north && east && south) && !(east && south && west)
        };
        let mut gone = (2..=6).contains(&count) && rises == 1 && edges;
        // the end of a slanted line two pixels wide looks like a corner: without this such lines are eaten up from
        // their ends
        if gone && count == 2 {
            let around: u32 = (-2..=2)
                .flat_map(|dy| (-2..=2).map(move |dx| (dx, dy)))
                .map(|(dx, dy)| u32::from(self.at(x as isize + dx, y as isize + dy)))
                .sum();
            gone = around >= THIN_END;
        }
        gone
    }

    /// The one-pixel skeleton of Zhang and Suen (1984); what is connected stays connected.
    ///
    /// A pixel is looked at again only when something at most two pixels from it went in one of the last two
    /// sub-iterations: otherwise its answer for this kind of sub-iteration is the one it gave last time. The result is
    /// that of looking at every pixel each time.
    pub fn thinned(&self) -> Self {
        let (w, h) = (self.width, self.height);
        let mut img = self.clone();
        let mut seen = vec![0_u32; img.ink.len()];
        let (mut gone_last, mut gone_before): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut sub: u32 = 0;
        loop {
            let mut changed = false;
            for second in [false, true] {
                let looked: Vec<usize> = if sub < 2 {
                    (0..img.ink.len()).filter(|&i| img.ink[i]).collect()
                } else {
                    let mut looked = Vec::new();
                    for &g in gone_last.iter().chain(&gone_before) {
                        let (gx, gy) = (g % w, g / w);
                        for y in gy.saturating_sub(2)..(gy + 3).min(h) {
                            for x in gx.saturating_sub(2)..(gx + 3).min(w) {
                                let i = y * w + x;
                                if img.ink[i] && seen[i] != sub + 1 {
                                    seen[i] = sub + 1;
                                    looked.push(i);
                                }
                            }
                        }
                    }
                    looked
                };
                let gone: Vec<usize> = looked.into_iter().filter(|&i| img.removable_at(i % w, i / w, second)).collect();
                for &i in &gone {
                    img.ink[i] = false;
                }
                changed |= !gone.is_empty();
                gone_before = std::mem::replace(&mut gone_last, gone);
                sub += 1;
            }
            if !changed {
                return img;
            }
        }
    }

    /// About how far each ink pixel is from the paper, in pixels; 0 on paper.
    ///
    /// Erosions by 4 and by 8 neighbours in turn make an octagon; the factor spreads its error to both sides of the
    /// true distance.
    ///
    /// A pixel is counted once for every erosion it lives through. Only pixels next to one that went in the last two
    /// erosions can go in the next: a 4-neighbour that is gone takes it in the next one, a diagonal one in the next by
    /// 8 neighbours. So each erosion looks at the edge of what is left, not at the whole picture, and the counts are
    /// those of eroding the whole picture each time.
    pub fn half_width(&self) -> Vec<f32> {
        let (w, h) = (self.width, self.height);
        let mut alive = self.clone();
        let mut out = vec![0.0_f32; self.ink.len()];
        // the step a pixel was last looked at in, plus one: each is looked at once per step
        let mut seen = vec![0_u32; self.ink.len()];
        let around = |i: usize| {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            RING.into_iter().filter_map(move |(dy, dx)| {
                let (x, y) = (x + dx, y + dy);
                (x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h).then(|| y as usize * w + x as usize)
            })
        };
        // to begin with, paper and the outside are gone: the ink next to them, or on the border
        let edge: Vec<usize> = (0..self.ink.len())
            .filter(|&i| {
                let (x, y) = (i % w, i / w);
                self.ink[i] && (x == 0 || y == 0 || x + 1 == w || y + 1 == h || around(i).any(|j| !self.ink[j]))
            })
            .collect();
        let (mut gone_last, mut gone_before): (Vec<usize>, Vec<usize>) = (Vec::new(), Vec::new());
        let mut left = self.ink.iter().filter(|&&v| v).count();
        let mut step: u32 = 0;
        while left > 0 {
            let mut looked: Vec<usize> = Vec::new();
            let mut look = |i: usize, looked: &mut Vec<usize>| {
                if alive.ink[i] && seen[i] != step + 1 {
                    seen[i] = step + 1;
                    looked.push(i);
                }
            };
            if step < 2 {
                for &i in &edge {
                    look(i, &mut looked);
                }
            }
            for &g in gone_last.iter().chain(&gone_before) {
                for j in around(g) {
                    look(j, &mut looked);
                }
            }
            let gone: Vec<usize> = looked
                .into_iter()
                .filter(|&i| {
                    let n = alive.ring(i % w, i / w, &RING);
                    let mut stays = n[0] && n[2] && n[4] && n[6];
                    if step % 2 == 1 {
                        stays &= n[1] && n[3] && n[5] && n[7];
                    }
                    !stays
                })
                .collect();
            for &i in &gone {
                alive.ink[i] = false;
                // it lived through the erosions before this one, and was there to be counted in this one
                out[i] = (step + 1) as f32;
            }
            left -= gone.len();
            gone_before = std::mem::replace(&mut gone_last, gone);
            step += 1;
        }
        out.iter().map(|&v| v * 1.05_f32).collect()
    }

    /// Without the skeleton pixels that only make a staircase: lines keep their length and their connections, and
    /// every pixel of a line has exactly two neighbours, so junctions are real ones.
    pub fn minimal_skeleton(&self) -> Self {
        let mut sk = self.clone();
        loop {
            let mut changed = false;
            let inked: Vec<usize> = (0..sk.ink.len()).filter(|&i| sk.ink[i]).collect();
            for i in inked {
                let (x, y) = (i % sk.width, i / sk.width);
                let n = sk.ring(x, y, &YOKOI);
                if n.iter().filter(|&&v| v).count() < 2 {
                    continue; // an end: the full length is kept
                }
                let c = n.map(|v| i32::from(!v));
                let n8: i32 = [0, 2, 4, 6].iter().map(|&k| c[k] - c[k] * c[(k + 1) % 8] * c[(k + 2) % 8]).sum();
                if n8 == 1 {
                    sk.ink[i] = false;
                    changed = true;
                }
            }
            if !changed {
                return sk;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `half_width` as it was first written: every erosion over the whole picture.
    fn by_whole_erosions(mask: &Mask) -> Vec<f32> {
        let mut img = mask.clone();
        let mut out = vec![0.0_f32; mask.ink.len()];
        let mut step = 0;
        while img.any() {
            for (o, &v) in out.iter_mut().zip(&img.ink) {
                *o += f32::from(u8::from(v));
            }
            let mut keep = vec![false; img.ink.len()];
            for y in 0..img.height {
                for x in 0..img.width {
                    let n = img.ring(x, y, &RING);
                    let mut k = img.ink[y * img.width + x] && n[0] && n[2] && n[4] && n[6];
                    if step % 2 == 1 {
                        k &= n[1] && n[3] && n[5] && n[7];
                    }
                    keep[y * img.width + x] = k;
                }
            }
            img.ink = keep;
            step += 1;
        }
        out.iter().map(|&v| v * 1.05_f32).collect()
    }

    /// `thinned` as it was first written: every sub-iteration over the whole picture.
    fn by_whole_scans(mask: &Mask) -> Mask {
        let mut img = mask.clone();
        loop {
            let mut changed = false;
            for second in [false, true] {
                let drop: Vec<bool> =
                    (0..img.ink.len()).map(|i| img.ink[i] && img.removable_at(i % img.width, i / img.width, second)).collect();
                if drop.contains(&true) {
                    for (v, d) in img.ink.iter_mut().zip(drop) {
                        *v &= !d;
                    }
                    changed = true;
                }
            }
            if !changed {
                return img;
            }
        }
    }

    /// Masks of every kind, from a seed.
    fn masks() -> Vec<Mask> {
        let mut seed: u64 = 0x2545_f491_4f6c_dd1d;
        let mut next = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        (0..300)
            .map(|case| {
                let (w, h) = (1 + (next() % 40) as usize, 1 + (next() % 40) as usize);
                // blobs of every size, lines, specks, full pictures and empty ones
                let mut ink = vec![case % 37 == 1; w * h];
                for _ in 0..(next() % 12) {
                    let (cx, cy, r) = ((next() % w as u64) as i64, (next() % h as u64) as i64, (next() % 15) as i64);
                    let shape = next() % 3;
                    for y in 0..h as i64 {
                        for x in 0..w as i64 {
                            let (dx, dy) = ((x - cx).abs(), (y - cy).abs());
                            let inside = match shape {
                                0 => dx.max(dy) <= r,
                                1 => dx * dx + dy * dy <= r * r,
                                _ => (x - cx - (y - cy)).abs() <= r % 3 && dy <= r,
                            };
                            if inside {
                                ink[y as usize * w + x as usize] = case % 5 != 0;
                            }
                        }
                    }
                }
                for v in &mut ink {
                    if next() % 50 == 0 {
                        *v = !*v;
                    }
                }
                Mask::new(w, h, ink)
            })
            .collect()
    }

    #[test]
    fn thinning_is_that_of_looking_at_every_pixel() {
        for (case, mask) in masks().iter().enumerate() {
            assert_eq!(mask.thinned().ink, by_whole_scans(mask).ink, "case {case}: {} x {}", mask.width, mask.height);
        }
    }

    #[test]
    fn half_widths_are_those_of_eroding_the_whole_picture() {
        for (case, mask) in masks().iter().enumerate() {
            assert_eq!(mask.half_width(), by_whole_erosions(mask), "case {case}: {} x {}", mask.width, mask.height);
        }
    }
}
