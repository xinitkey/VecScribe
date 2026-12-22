//! The photos drawn a moment ago.
//!
//! A window lays its whole note out again after every letter that is typed and every picture that is moved, and a photo
//! takes a second to draw. The same photo with the same settings in the same size comes out the same, so the last few
//! are kept.

use std::hash::{DefaultHasher, Hasher};
use std::sync::{Arc, Mutex, PoisonError};

use crate::open::PhotoError;
use crate::photo::{DrawnPhoto, PhotoOptions};

/// So many drawings are kept,
const MOST: usize = 16;
/// and so many points in all of them, 16 bytes each. The last one is kept however large it is.
const MOST_POINTS: usize = 3_000_000;

/// What a drawing depends on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Asked {
    /// Of the file: its length and a hash of its bytes.
    file: (usize, u64),
    options: PhotoOptions,
    /// On paper, mm.
    size: (f64, f64),
}

impl Asked {
    pub(crate) fn new(data: &[u8], options: PhotoOptions, size: (f64, f64)) -> Self {
        let mut hasher = DefaultHasher::new();
        hasher.write(data);
        Self { file: (data.len(), hasher.finish()), options, size }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Kept(Mutex<Vec<(Asked, Arc<DrawnPhoto>)>>);

/// Of the whole program.
pub(crate) static KEPT: Kept = Kept(Mutex::new(Vec::new()));

impl Kept {
    /// The drawing kept from the last time, else a new one. Others are not held up while it is drawn.
    pub(crate) fn or_draw(
        &self,
        asked: Asked,
        draw: impl FnOnce() -> Result<DrawnPhoto, PhotoError>,
    ) -> Result<DrawnPhoto, PhotoError> {
        if let Some(found) = self.find(&asked) {
            return Ok(DrawnPhoto::clone(&found));
        }
        let drawn = draw()?;
        self.keep(asked, Arc::new(drawn.clone()));
        Ok(drawn)
    }

    fn find(&self, asked: &Asked) -> Option<Arc<DrawnPhoto>> {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let at = kept.iter().position(|(a, _)| a == asked)?;
        let found = kept.remove(at);
        let drawn = Arc::clone(&found.1);
        kept.push(found); // the last used goes last
        Some(drawn)
    }

    fn keep(&self, asked: Asked, drawn: Arc<DrawnPhoto>) {
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        kept.retain(|(a, _)| *a != asked);
        kept.push((asked, drawn));
        let points = |(_, drawn): &(Asked, Arc<DrawnPhoto>)| drawn.strokes.iter().map(Vec::len).sum::<usize>();
        let mut all: usize = kept.iter().map(points).sum();
        while kept.len() > 1 && (kept.len() > MOST || all > MOST_POINTS) {
            all -= points(&kept.remove(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(points: usize) -> DrawnPhoto {
        DrawnPhoto { strokes: vec![vec![(1.0, 2.0); points]], width: 10.0, height: 5.0 }
    }

    #[test]
    fn a_photo_is_drawn_once_for_each_way_it_is_asked_for() {
        let kept = Kept::default();
        let mut times = 0;
        let mut ask = |data: &[u8], options: PhotoOptions, size| {
            let found = kept.or_draw(Asked::new(data, options, size), || {
                times += 1;
                Ok(drawn(times))
            });
            (found.expect("drawn").strokes[0].len(), times)
        };
        let plain = PhotoOptions::default();
        assert_eq!(ask(b"a", plain, (10.0, 5.0)), (1, 1));
        assert_eq!(ask(b"a", plain, (10.0, 5.0)), (1, 1), "the one drawn before");
        assert_eq!(ask(b"b", plain, (10.0, 5.0)), (2, 2), "another file");
        assert_eq!(ask(b"a", PhotoOptions { dark: 5.0, ..plain }, (10.0, 5.0)), (3, 3), "darker");
        assert_eq!(ask(b"a", plain, (12.0, 6.0)), (4, 4), "larger");
        assert_eq!(ask(b"a", plain, (10.0, 5.0)), (1, 4), "still the first");
    }

    #[test]
    fn a_refusal_is_not_kept() {
        let kept = Kept::default();
        let asked = Asked::new(b"a", PhotoOptions::default(), (1.0, 1.0));
        assert!(kept.or_draw(asked, || Err(PhotoError::new(None, "no"))).is_err());
        assert!(kept.or_draw(asked, || Ok(drawn(1))).is_ok());
    }

    #[test]
    fn the_oldest_go_when_there_are_too_many() {
        let kept = Kept::default();
        let asked = |n: usize| Asked::new(&n.to_le_bytes(), PhotoOptions::default(), (1.0, 1.0));
        (0..MOST + 3).for_each(|n| kept.keep(asked(n), Arc::new(drawn(1))));
        assert!(kept.find(&asked(2)).is_none() && kept.find(&asked(3)).is_some());
        // by their points as well, but never the last one
        kept.keep(asked(100), Arc::new(drawn(MOST_POINTS + 1)));
        assert!(kept.find(&asked(3)).is_none() && kept.find(&asked(100)).is_some());
    }
}
