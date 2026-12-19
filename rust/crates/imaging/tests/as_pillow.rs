//! Small pictures whose answers Pillow 13 and VecScribe for Python gave; `tools/fuzz_imaging.py` compares many more.

use vecscribe_imaging::{Filter, Grey, Mask, Turn};

fn ramp() -> Grey {
    Grey::new(8, 6, (0..48).map(|v| v * 5).collect())
}

fn dot() -> Grey {
    let mut p = vec![0; 25];
    p[12] = 255;
    Grey::new(5, 5, p)
}

#[test]
fn resizing_weighs_as_pillow_does() {
    assert_eq!(ramp().resized(3, 2, Filter::Lanczos).pixels(), [46, 59, 73, 162, 175, 189]);
    assert_eq!(
        ramp().resized(5, 4, Filter::Bicubic).pixels(),
        [14, 21, 30, 38, 45, 70, 77, 86, 94, 101, 134, 141, 150, 158, 165, 190, 197, 206, 214, 221]
    );
    let big = Grey::new(300, 200, (0..300 * 200).map(|v| (v % 251) as u8).collect());
    let small = big.thumbnail(40, 40);
    assert_eq!((small.width(), small.height()), (40, 27));
    assert_eq!(small.pixels()[..10], [116, 95, 102, 110, 117, 125, 133, 117, 110, 120]);
}

#[test]
fn blurs_spread_a_dot() {
    assert_eq!(
        dot().gaussian_blur(1.0).pixels(),
        [0, 4, 6, 4, 0, 3, 14, 24, 14, 3, 6, 24, 42, 24, 6, 3, 14, 24, 14, 3, 0, 4, 6, 4, 0]
    );
    assert_eq!(
        dot().box_blur(0.5).pixels(),
        [0, 0, 0, 0, 0, 0, 16, 32, 16, 0, 0, 32, 64, 32, 0, 0, 16, 32, 16, 0, 0, 0, 0, 0, 0]
    );
    assert_eq!(dot().max_filter(3).pixels().iter().filter(|&&v| v == 255).count(), 9);
}

#[test]
fn tones_are_stretched() {
    assert_eq!(ramp().autocontrast(1).pixels()[..12], [0, 5, 10, 16, 21, 27, 32, 37, 43, 48, 54, 59]);
}

#[test]
fn turning_four_times_is_nothing() {
    let g = ramp();
    let right = g.turned(Turn::Right);
    assert_eq!((right.width(), right.height()), (6, 8));
    assert_eq!(right.at(5, 0), g.at(0, 0));
    assert_eq!(right.turned(Turn::Left), g);
    assert_eq!(g.turned(Turn::Over).turned(Turn::Over), g);
}

#[test]
fn a_thick_line_is_thinned_to_its_middle() {
    let mut ink = vec![false; 63];
    for y in 2..5 {
        for x in 1..8 {
            ink[y * 9 + x] = true;
        }
    }
    let m = Mask::new(9, 7, ink);
    let thin = m.thinned();
    let kept: Vec<usize> = (0..63).filter(|&i| thin.ink()[i]).collect();
    assert_eq!(kept, (28..33).collect::<Vec<_>>());
    let half = m.half_width();
    assert_eq!(half[27..36], [0.0, 1.05, 2.1, 2.1, 2.1, 2.1, 2.1, 1.05, 0.0]);
}
