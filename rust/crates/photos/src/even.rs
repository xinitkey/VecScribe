//! The finest drawing of a photo: even hatching, as clear as a pen allows.
//!
//! All strokes are straight and lie one way; a tone is how many of them are drawn: every fourth line, every second, three
//! of four, all. So that small things stay clear, the grain of the picture is taken away first, every stroke ends exactly
//! where its tone does, the dark is drawn along where it meets the light, and thin dark features (eyelids, lips, a fold)
//! get a line of their own.

use vecscribe_geometry::python::{cos_sin, hypot, round_to};
use vecscribe_imaging::Grey;

use crate::portrait::{Plane, blur, equalised, linked, loaded, map, radians, shared, softened, zip};
use crate::sharp::{PEN, features, resolution, slopes, soft, with_spots};
use crate::{Stroke, steady};

/// Degrees, and from line to line, mm: as close as the pen is wide.
const ANGLE: f64 = -45.0;
const PITCH: f64 = 0.45;
/// How dark it has to be for the lines of a turn of four: the first, the third, the second, the fourth.
const LEVELS: [f64; 4] = [0.30, 0.56, 0.42, 0.72];
/// Along a line the tone is looked at so often, mm.
const STEP: f64 = 0.1;
/// A gap so short is drawn over; so is a longer one that is nearly dark enough, mm.
const GAP: f64 = 0.4;
const FAINT_GAP: (f64, f64) = (0.9, 0.12);
/// The shortest stroke in the dark and in the light, mm. One that has no neighbour is a speck unless it is long.
const LEAST: (f64, f64) = (0.9, 2.4);
const ALONE: f64 = 3.0;
/// The sizes of small dark features, mm, and how much darker they are made.
const SMALL: [f64; 2] = [0.35, 0.7];
const BOOST: f64 = 0.15;
/// The edge of what is darker than this is drawn along, where the light is no farther than so many mm.
const RIM: f64 = 0.56;
const BESIDE: f64 = 0.7;
/// The shortest edge, mm.
const LEAST_RIM: f64 = 1.5;
/// A line of a feature is darker than what is around it by so much; a short one by more.
const DEEP: f64 = 0.05;
const SEEN: f64 = 0.36;

/// The picture without its grain: every pixel the mean of those around it that are nearly as dark (a bilateral filter).
fn grainless(v: &Plane, sigma: f64, tones: f64) -> Plane {
    const FINE: f32 = 1023.0;
    let r = (1.5 * sigma).round().max(1.0) as usize;
    let alike: Vec<f32> =
        (0..=FINE as usize).map(|i| steady((-0.5 * (i as f64 / f64::from(FINE) / tones).powi(2)).exp(), 24) as f32).collect();
    // the edges go on as they are
    let (width, height) = (v.width + 2 * r, v.height + 2 * r);
    let wide: Vec<f32> = shared(width * height, |i| {
        let x = (i % width).saturating_sub(r).min(v.width - 1);
        let y = (i / width).saturating_sub(r).min(v.height - 1);
        v.v[y * v.width + x] as f32
    });
    let mut around: Vec<(isize, f32)> = Vec::new();
    for dy in -(r as isize)..=r as isize {
        for dx in -(r as isize)..=r as isize {
            let far = (dx * dx + dy * dy) as f64;
            // every second one is enough: their grains differ as well
            if far <= (r * r) as f64 && (dx + dy) % 2 == 0 {
                around.push((dy * width as isize + dx, steady((-0.5 * far / (sigma * sigma)).exp(), 24) as f32));
            }
        }
    }
    v.with(shared(v.v.len(), |i| {
        let at = (i / v.width + r) * width + i % v.width + r;
        let here = wide[at];
        let (mut sum, mut weights) = (0.0_f32, 0.0_f32);
        for &(by, near) in &around {
            let there = wide[(at as isize + by) as usize];
            let weight = near * alike[((there - here).abs().min(1.0) * FINE) as usize];
            sum += weight * there;
            weights += weight;
        }
        f64::from(sum / weights)
    }))
}

/// The picture as bytes, for the filters that take them.
fn bytes(v: &Plane) -> Grey {
    Grey::new(v.width, v.height, v.v.iter().map(|&x| (x.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8).collect())
}

/// Dark lines too narrow for a pen taken away: the cracks of an old painting, hairs of dust.
fn closed(v: &Plane) -> Plane {
    let grey = bytes(v).max_filter(3).min_filter(3);
    v.with(grey.pixels().iter().map(|&p| f64::from(p) / 255.0).collect())
}

/// How dark the drawing is to be, from 0 to 1, with more made of what is small.
fn tones(v: &Plane, px: f64, darker: f64) -> Plane {
    let light = zip(v, &equalised(v, 2.0, (4, 4)), |a, b| 0.55 * a + 0.45 * b);
    // the middle of the picture stands in the middle of the tones
    let mut sorted: Vec<f64> = light.v.iter().step_by(7).copied().collect();
    sorted.sort_by(f64::total_cmp);
    let middle = sorted[sorted.len() / 2].clamp(0.25, 0.8);
    let power = steady(0.5_f64.ln() / middle.ln(), 24);
    let mut sum = light.with(shared(light.v.len(), |i| steady(light.v[i].clamp(1e-3, 1.0).powf(power), 24)));
    for (size, share) in [(0.5, 1.0), (1.4, 0.7)] {
        let beside = zip(v, &soft(v, px * size), |c, b| share * (c - b));
        sum = zip(&sum, &beside, |l, n| l + n);
    }
    for size in SMALL {
        // darker than what is around, measured by how much everything there is
        let dips = zip(&blur(v, size * px), &soft(v, 3.2 * size * px), |a, b| (b - a).max(0.0));
        let usual = soft(&dips, 3.5 * px);
        let small = zip(&dips, &usual, |d, u| ((d - 1.6 * u - 0.012) / 0.05).clamp(0.0, 1.0));
        sum = zip(&sum, &small, |l, s| l - BOOST * s);
    }
    let power = std::hint::black_box(2.0_f64).powf(-darker / 40.0);
    sum.with(shared(sum.v.len(), |i| steady((1.0 - sum.v[i]).clamp(0.0, 1.0).powf(power), 20)))
}

/// The tone between the middles of four pixels.
fn between(v: &Plane, x: f64, y: f64) -> f64 {
    let place = |c: f64, n: usize| {
        let c = (c - 0.5).clamp(0.0, (n - 1) as f64);
        (c as usize, (c as usize + 1).min(n - 1), c - c.floor())
    };
    let ((x0, x1, fx), (y0, y1, fy)) = (place(x, v.width), place(y, v.height));
    let row = |y: usize| v.v[y * v.width + x0] * (1.0 - fx) + v.v[y * v.width + x1] * fx;
    row(y0) * (1.0 - fy) + row(y1) * fy
}

/// A stroke of the hatching: the number of its line, and from where to where on it, mm.
#[derive(Debug, Clone, Copy)]
struct Hatch {
    line: i64,
    from: f64,
    to: f64,
}

/// Straight parallel lines, drawn where it is dark enough for them.
fn hatching(dark: &Plane, px: f64, (w, h): (f64, f64)) -> Vec<Stroke> {
    let (cos, sin) = cos_sin(radians(ANGLE));
    let (cos, sin) = (round_to(cos, 12), round_to(sin, 12));
    let corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)];
    let range = |along: &dyn Fn((f64, f64)) -> f64| {
        corners.iter().map(|&c| along(c)).fold((f64::MAX, f64::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)))
    };
    let (u0, u1) = range(&|(x, y)| x * cos + y * sin);
    let (v0, v1) = range(&|(x, y)| y * cos - x * sin);
    let place = |line: i64, u: f64| {
        let v = line as f64 * PITCH;
        (u * cos - v * sin, u * sin + v * cos)
    };
    let steps = ((u1 - u0) / STEP) as usize + 1;
    let half = 0.5 * PEN;
    let mut found: Vec<Vec<Hatch>> = Vec::new();
    let first = (v0 / PITCH).floor() as i64;
    for line in first..=(v1 / PITCH).ceil() as i64 {
        let level = LEVELS[line.rem_euclid(4) as usize];
        let tone: Vec<f64> = (0..steps)
            .map(|k| {
                let (x, y) = place(line, u0 + k as f64 * STEP);
                let on = half <= x && x <= w - half && half <= y && y <= h - half;
                if on { between(dark, x * px, y * px) } else { -1.0 }
            })
            .collect();
        let mut runs: Vec<(usize, usize)> = Vec::new();
        for k in (0..steps).filter(|&k| tone[k] > level) {
            match runs.last_mut() {
                Some((_, end))
                    if {
                        let gap = (k - *end) as f64 * STEP;
                        let faint = || tone[*end..k].iter().all(|&t| t > level - FAINT_GAP.1);
                        gap <= GAP || (gap <= FAINT_GAP.0 && faint())
                    } =>
                {
                    *end = k;
                }
                _ => runs.push((k, k)),
            }
        }
        let strokes = runs.into_iter().filter_map(|(a, b)| {
            let mean = tone[a..=b].iter().sum::<f64>() / (b - a + 1) as f64;
            let least = if mean > 0.5 { LEAST.0 } else { LEAST.1 };
            // the width of the pen comes to both ends
            let (from, to) = (u0 + a as f64 * STEP + half, u0 + b as f64 * STEP - half);
            ((b - a) as f64 * STEP >= least && to > from).then_some(Hatch { line, from, to })
        });
        found.push(strokes.collect());
    }
    let lonely = |row: usize, s: &Hatch| {
        ![-4_i64, -2, -1, 1, 2, 4].iter().any(|by| {
            let beside = usize::try_from(row as i64 + by).ok().and_then(|r| found.get(r));
            beside.is_some_and(|b| b.iter().any(|o| o.from < s.to + 0.3 && o.to > s.from - 0.3))
        })
    };
    let kept = found.iter().enumerate().flat_map(|(row, strokes)| {
        strokes
            .iter()
            .filter(move |s| s.to - s.from >= ALONE || !lonely(row, s))
            .map(|s| vec![place(s.line, s.from), place(s.line, s.to)])
    });
    kept.collect()
}

/// The edges of the dark towards the light, half a pen inside.
fn rims(dark: &Plane, px: f64) -> Vec<Stroke> {
    let (width, height) = (dark.width, dark.height);
    let calm = blur(dark, px * 0.12);
    let deep: Vec<bool> = calm.v.iter().map(|&t| t > RIM).collect();
    let half = 0.5 * PEN * px;
    let reach = half.ceil() as isize;
    let disc: Vec<(isize, isize)> = (-reach..=reach)
        .flat_map(|dy| (-reach..=reach).map(move |dx| (dx, dy)))
        .filter(|&(dx, dy)| (dx * dx + dy * dy) as f64 <= half * half)
        .collect();
    let inside: Vec<bool> = shared(deep.len(), |i| {
        let (x, y) = ((i % width) as isize, (i / width) as isize);
        deep[i]
            && disc.iter().all(|(dx, dy)| {
                let (x, y) = (x + dx, y + dy);
                x < 0 || y < 0 || x >= width as isize || y >= height as isize || deep[y as usize * width + x as usize]
            })
    });
    // the lightest tone within reach
    let near = bytes(&blur(dark, px * 0.2)).min_filter((2.0 * BESIDE * px) as usize | 1);
    let margin = ((0.3 * px) as usize).max(2);
    let wanted = |(x, y): (usize, usize)| {
        let on = x >= margin && y >= margin && x + margin < width && y + margin < height;
        on && f64::from(near.at(x, y)) / 255.0 < LEVELS[0]
    };
    let mut out = Vec::new();
    for edge in outlines(&inside, width, height) {
        let n = edge.len();
        if (n as f64) < LEAST_RIM * px {
            continue;
        }
        // what is wanted, in stretches of some length
        let reach = ((0.6 * px) as usize).min(n / 2);
        let marks: Vec<i32> = edge.iter().map(|&p| if wanted(p) { 1 } else { -1 }).collect();
        let mut sum: i32 = (0..=2 * reach).map(|k| marks[(k + n - reach) % n]).sum();
        let mut on = vec![false; n];
        for k in 0..n {
            on[k] = sum > 0;
            sum += marks[(k + reach + 1) % n] - marks[(k + n - reach) % n];
        }
        // begun where none is wanted, so that no stretch is cut in two
        let begin = on.iter().position(|&o| !o).unwrap_or(0);
        let whole = on[begin];
        let mut stretch: Stroke = Vec::new();
        let mut end = |stretch: &mut Stroke| {
            let s = std::mem::take(stretch);
            if s.len() as f64 >= LEAST_RIM * px {
                out.push(calmed(&s, whole).into_iter().map(|(x, y)| ((x + 0.5) / px, (y + 0.5) / px)).collect());
            }
        };
        for k in (begin..begin + n).map(|k| k % n) {
            if on[k] {
                stretch.push((edge[k].0 as f64, edge[k].1 as f64));
            } else {
                end(&mut stretch);
            }
        }
        end(&mut stretch);
    }
    out
}

/// A stroke without the steps of its pixels, every third point of it; `round` closes it.
fn calmed(s: &[(f64, f64)], round: bool) -> Stroke {
    const AROUND: i64 = 3;
    let n = s.len() as i64;
    let at = |k: i64| s[if round { k.rem_euclid(n) } else { k.clamp(0, n - 1) } as usize];
    let mean = |k: i64| {
        let reach = if round { AROUND } else { AROUND.min(k).min(n - 1 - k) };
        let sum = (-reach..=reach).map(|d| at(k + d)).fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
        let count = (2 * reach + 1) as f64;
        (sum.0 / count, sum.1 / count)
    };
    let mut out: Stroke = (0..n).step_by(3).map(mean).collect();
    out.push(mean(if round { 0 } else { n - 1 }));
    out
}

/// The outlines of what is set, each as the pixels along its inside, in their order around it.
fn outlines(set: &[bool], width: usize, height: usize) -> Vec<Vec<(usize, usize)>> {
    let at = |x: isize, y: isize| {
        x >= 0 && y >= 0 && x < width as isize && y < height as isize && set[y as usize * width + x as usize]
    };
    // the side of a pixel that is looked at: up, right, down, left; the set is on the right of the way
    const OUT: [(isize, isize); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
    let mut seen = vec![false; set.len()]; // the upper sides already walked along
    let mut all = Vec::new();
    for start in (0..set.len()).filter(|&i| set[i]) {
        let (sx, sy) = ((start % width) as isize, (start / width) as isize);
        if seen[start] || at(sx, sy - 1) {
            continue;
        }
        let (mut x, mut y, mut side) = (sx, sy, 0_usize);
        let mut edge: Vec<(usize, usize)> = Vec::new();
        loop {
            let pixel = (x as usize, y as usize);
            if side == 0 {
                seen[pixel.1 * width + pixel.0] = true;
            }
            if edge.last() != Some(&pixel) {
                edge.push(pixel);
            }
            let (out, on) = (OUT[side], OUT[(side + 1) % 4]);
            if at(x + on.0 + out.0, y + on.1 + out.1) && at(x + on.0, y + on.1) {
                (x, y) = (x + on.0 + out.0, y + on.1 + out.1); // a corner inwards
                side = (side + 3) % 4;
            } else if at(x + on.0, y + on.1) {
                (x, y) = (x + on.0, y + on.1);
            } else {
                side = (side + 1) % 4;
            }
            if (x, y, side) == (sx, sy, 0) {
                break;
            }
        }
        all.push(edge);
    }
    all
}

/// The lines of thin dark features that are deep enough.
fn fine_lines(v: &Plane, px: f64, darker: f64) -> Vec<Stroke> {
    let lines = with_spots(features(v, &slopes(v, px), px, darker), v, px);
    let around = soft(v, px);
    let deep = |s: &Stroke| {
        let tone = |&(x, y): &(f64, f64)| {
            let i = ((y * px) as usize).min(v.height - 1) * v.width + ((x * px) as usize).min(v.width - 1);
            around.v[i] - v.v[i]
        };
        let long: f64 = s.windows(2).map(|p| hypot(p[1].0 - p[0].0, p[1].1 - p[0].1)).sum();
        let deep = s.iter().map(tone).sum::<f64>() / s.len().max(1) as f64;
        deep > DEEP && deep * long.min(6.0) > SEEN
    };
    lines.into_iter().filter(deep).map(softened).collect()
}

/// Only the lines of the features, as clear as they get: a few minutes to draw.
pub fn sharp_contours(image: &Grey, darker: f64, w: f64, h: f64) -> Vec<Stroke> {
    let px = resolution(w, h);
    fine_lines(&closed(&without_grain(image, w, h, px)), px, darker)
}

fn without_grain(image: &Grey, w: f64, h: f64, px: f64) -> Plane {
    let mut v = loaded(image, w, h, px);
    for _ in 0..2 {
        v = grainless(&v, 0.45 * px, 0.08);
    }
    v
}

/// The finest drawing with a pen: even hatching with clear edges and features.
pub fn even_drawing(image: &Grey, darker: f64, w: f64, h: f64) -> Vec<Stroke> {
    let px = resolution(w, h);
    let v = without_grain(image, w, h, px);
    let dark = tones(&v, px, darker);
    let mut out = fine_lines(&closed(&v), px, darker);
    out.extend(rims(&dark, px));
    // from stroke to stroke without a lift only where everything is black
    let black = map(&dark, |t| if t > LEVELS[3] { 1.0 } else { 0.0 });
    out.extend(linked(&hatching(&dark, px, (w, h)), &black, px));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::length;

    fn picture(width: usize, height: usize, tone: impl Fn(usize, usize) -> u8) -> Grey {
        Grey::new(width, height, (0..width * height).map(|i| tone(i % width, i / width)).collect())
    }

    #[test]
    fn strokes_end_where_the_dark_ends_and_the_light_stays_paper() {
        // the left half is black, over it all is white
        let image = picture(400, 400, |x, _| if x < 200 { 20 } else { 250 });
        let strokes = even_drawing(&image, 0.0, 60.0, 60.0);
        let drawn: f64 = strokes.iter().map(|s| length(s)).sum();
        assert!(drawn > 60.0 * 30.0 / PEN * 0.5, "the dark is covered: {drawn} mm");
        for &(x, y) in strokes.iter().flatten() {
            assert!((0.0..=60.0).contains(&x) && (0.0..=60.0).contains(&y), "on the picture: {x}, {y}");
            assert!(x < 30.4, "past the edge of the dark: {x}");
        }
    }

    #[test]
    fn a_thin_line_is_drawn_along_and_the_grain_of_a_film_is_not() {
        let line = picture(400, 400, |x, y| if y.abs_diff(200) < 2 && (60..340).contains(&x) { 60 } else { 235 });
        let drawn = sharp_contours(&line, 0.0, 60.0, 60.0);
        let along: f64 = drawn.iter().map(|s| length(s)).sum();
        assert!((36.0..60.0).contains(&along), "{along} mm of a line of 42 mm");
        assert!(drawn.iter().flatten().all(|&(_, y)| (y - 30.0).abs() < 0.6));
        // specks everywhere, of no order; a black and a white bar hold the range of the tones
        let grain = picture(400, 400, |x, y| match y {
            0..40 => 0,
            40..80 => 255,
            _ => 170 + (((x * 7919 + y * 104_729) ^ (x * y * 31)) % 61) as u8,
        });
        let drawn: f64 =
            sharp_contours(&grain, 0.0, 60.0, 60.0).iter().filter(|s| s.iter().all(|p| p.1 > 13.0)).map(|s| length(s)).sum();
        assert!(drawn < 20.0, "{drawn} mm");
    }

    #[test]
    fn a_tone_is_as_many_lines_as_it_is_dark() {
        // from white to black in five steps, 12 mm each
        let image = picture(600, 200, |x, _| [255, 190, 150, 100, 0][x / 120]);
        let strokes = even_drawing(&image, 0.0, 60.0, 20.0);
        let ink = |from: f64| -> f64 {
            let pieces = strokes.iter().flat_map(|s| s.windows(2));
            let inside = pieces.filter(|p| (from + 2.0..from + 10.0).contains(&((p[0].0 + p[1].0) / 2.0)));
            inside.map(|p| hypot(p[1].0 - p[0].0, p[1].1 - p[0].1)).sum::<f64>()
        };
        let drawn = [0.0, 12.0, 24.0, 36.0, 48.0].map(ink);
        assert!(drawn[0] < 1.0 && drawn.windows(2).all(|d| d[0] <= d[1]) && drawn[4] > 250.0, "{drawn:?}");
        // a straight stroke of the hatching lies at 45 degrees
        let slanted = strokes.iter().flat_map(|s| s.windows(2)).filter(|p| p[1].0 - p[0].0 > 3.0);
        assert!(slanted.clone().count() > 20);
        assert!(slanted.filter(|p| (p[1].0 - p[0].0 + p[1].1 - p[0].1).abs() < 1e-6).count() > 20);
    }

    #[test]
    fn an_outline_goes_around_a_shape_and_around_its_hole() {
        // 5 x 5 with a hole of one pixel, and one pixel alone that touches a corner
        let set: Vec<bool> =
            (0..64).map(|i| (i % 8, i / 8)).map(|(x, y)| (x < 5 && y < 5 && (x, y) != (2, 2)) || (x, y) == (5, 5)).collect();
        let mut all = outlines(&set, 8, 8);
        all.sort_by_key(Vec::len);
        assert_eq!(all[0], [(5, 5)]);
        assert_eq!(all.len(), 3);
        assert!(all[1].iter().all(|&(x, y)| x.abs_diff(2) <= 1 && y.abs_diff(2) <= 1), "{:?}", all[1]);
        assert!(all[2].iter().all(|&(x, y)| x == 0 || y == 0 || x == 4 || y == 4) && all[2].len() >= 16, "{:?}", all[2]);
    }

    #[test]
    fn any_picture_will_do() {
        for (image, w, h) in [
            (picture(1, 1, |_, _| 0), 100.0, 100.0),
            (picture(900, 3, |x, _| (x % 256) as u8), 150.0, 0.5),
            (picture(3, 900, |_, y| (y % 256) as u8), 0.5, 150.0),
            (picture(64, 64, |_, _| 255), 40.0, 40.0),
        ] {
            for s in even_drawing(&image, 50.0, w, h).iter().chain(&sharp_contours(&image, -50.0, w, h)) {
                assert!(!s.is_empty() && s.iter().all(|&(x, y)| x.is_finite() && y.is_finite()));
                assert!(
                    s.iter().all(|&(x, y)| (-0.5..=w + 0.5).contains(&x) && (-0.5..=h + 0.5).contains(&y)),
                    "{w} x {h}: {s:?}"
                );
            }
        }
    }
}
