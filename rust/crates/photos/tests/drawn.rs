//! What photos become; `tools/fuzz_photos.py` holds many more against VecScribe for Python.

use vecscribe_imaging::Grey;
use vecscribe_photos::{Detail, hatch, steady, waves};

fn half_black(w: usize, h: usize) -> Grey {
    Grey::new(w, h, (0..w * h).map(|i| if i % w < w / 2 { 0 } else { 255 }).collect())
}

#[test]
fn white_paper_stays_white() {
    let white = Grey::filled(40, 30, 255);
    assert!(waves(&white, Detail::Normal, 0.0, 40.0, 30.0).is_empty());
    assert!(hatch(&white, Detail::Normal, 0.0, 40.0, 30.0).is_empty());
}

#[test]
fn ink_goes_where_it_is_dark() {
    let photo = half_black(60, 40);
    let rows = waves(&photo, Detail::Normal, 0.0, 60.0, 40.0);
    assert_eq!(rows.len(), 20, "one wave per row of 2 mm");
    // a wave goes on up to 3 mm into the light before the pen is lifted
    assert!(rows.iter().flatten().all(|&(x, _)| x < 40.0));
    let lines = hatch(&photo, Detail::Coarse, 0.0, 60.0, 40.0);
    assert!(!lines.is_empty() && lines.iter().flatten().all(|&(x, _)| x < 40.0));
}

#[test]
fn steady_numbers_are_multiples_of_a_power_of_two() {
    assert_eq!(steady(0.1, 4), 0.125);
    assert_eq!(steady(1.0 / 3.0, 36) * 68_719_476_736.0, 22_906_492_245.0);
}
