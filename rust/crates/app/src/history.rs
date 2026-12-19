//! Undo for the text editor, which has none of its own.

use std::time::{Duration, Instant};

/// Letters typed one after another are undone together.
const TOGETHER: Duration = Duration::from_millis(700);
const KEPT: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct Moment<Cursor> {
    pub text: String,
    pub cursor: Cursor,
}

#[derive(Debug)]
pub struct History<Cursor> {
    back: Vec<Moment<Cursor>>,
    forward: Vec<Moment<Cursor>>,
    last: Option<Instant>,
}

impl<Cursor> Default for History<Cursor> {
    fn default() -> Self {
        Self { back: Vec::new(), forward: Vec::new(), last: None }
    }
}

impl<Cursor> History<Cursor> {
    /// Called before a change: what the text is now.
    pub fn changes(&mut self, at: Instant, now: impl FnOnce() -> Moment<Cursor>) {
        let goes_on = self.last.is_some_and(|last| at.duration_since(last) < TOGETHER);
        if !goes_on {
            self.back.push(now());
            if self.back.len() > KEPT {
                self.back.remove(0);
            }
        }
        self.forward.clear();
        self.last = Some(at);
    }

    /// Called before a change that is undone by itself, as a button of the formatting bar.
    pub fn apart(&mut self, now: Moment<Cursor>) {
        self.back.push(now);
        if self.back.len() > KEPT {
            self.back.remove(0);
        }
        self.forward.clear();
        self.last = None;
    }

    pub fn undo(&mut self, now: Moment<Cursor>) -> Option<Moment<Cursor>> {
        let before = self.back.pop()?;
        self.forward.push(now);
        self.last = None;
        Some(before)
    }

    pub fn redo(&mut self, now: Moment<Cursor>) -> Option<Moment<Cursor>> {
        let after = self.forward.pop()?;
        self.back.push(now);
        self.last = None;
        Some(after)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Moment<usize> {
        Moment { text: text.to_owned(), cursor: text.len() }
    }

    #[test]
    fn a_word_typed_at_once_is_undone_at_once() {
        let (mut history, t) = (History::default(), Instant::now());
        history.changes(t, || at(""));
        history.changes(t + Duration::from_millis(100), || at("а"));
        history.changes(t + Duration::from_secs(5), || at("аб"));
        assert_eq!(history.undo(at("аб в")), Some(at("аб")));
        assert_eq!(history.undo(at("аб")), Some(at("")));
        assert_eq!(history.undo(at("")), None);
        assert_eq!(history.redo(at("")), Some(at("аб")));
        assert_eq!(history.redo(at("аб")), Some(at("аб в")));
    }

    #[test]
    fn a_new_change_forgets_what_was_undone() {
        let (mut history, t) = (History::default(), Instant::now());
        history.changes(t, || at(""));
        assert!(history.undo(at("а")).is_some());
        history.changes(t + Duration::from_secs(1), || at(""));
        assert_eq!(history.redo(at("б")), None);
    }
}
