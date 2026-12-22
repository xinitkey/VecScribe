//! Words are found in the text of the editor, and replaced: a bar above it, opened by Cmd+F (Ctrl+F).
//!
//! What is found is coloured in the editor itself, as its selection is seen only while the editor has the keyboard.

use std::ops::Range;

use iced::advanced::text::highlighter::{Format, Highlighter};
use iced::widget::{Id, column, row, text, text_input};
use iced::{Center, Color, Element, Fill, Theme};
use vecscribe_store::notes::MAX_TEXT;

use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::marks::Edit;
use crate::reach::button;

/// The field for what is looked for.
pub const WHAT: Id = Id::new("seek-what");

#[derive(Debug, Clone)]
pub enum Msg {
    Open,
    Close,
    What(String),
    With(String),
    Next,
    Back,
    Replace,
    ReplaceAll,
}

/// With the replacements the text would be longer than a note may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TooLong;

/// What is looked for and where it stands in the text.
#[derive(Debug, Clone, Default)]
pub struct Seek {
    pub what: String,
    pub with: String,
    found: Vec<Range<usize>>,
    now: usize,
}

impl Seek {
    /// Looks through a text again. The place shown is the first one from `from` on, or the first of all.
    pub fn look(&mut self, text: &str, from: usize) {
        self.found = places(text, &self.what);
        self.now = self.found.iter().position(|p| p.start >= from).unwrap_or(0);
    }

    /// The place shown now.
    pub fn place(&self) -> Option<Range<usize>> {
        self.found.get(self.now).cloned()
    }

    /// Goes to the next place or to the one before, round the end of the text.
    pub fn step(&mut self, back: bool) {
        let n = self.found.len();
        if n > 0 {
            self.now = if back { (self.now + n - 1) % n } else { (self.now + 1) % n };
        }
    }

    /// The text with the place shown replaced and the cursor after it; none when nothing is found.
    ///
    /// # Errors
    ///
    /// [`TooLong`], as of [`Self::all_replaced`].
    pub fn replaced(&self, text: &str) -> Result<Option<Edit>, TooLong> {
        self.put(text, self.place().as_slice())
    }

    /// The text with every place replaced, and how many there were.
    ///
    /// # Errors
    ///
    /// [`TooLong`] when the text would grow beyond what a note holds.
    pub fn all_replaced(&self, text: &str) -> Result<Option<(Edit, usize)>, TooLong> {
        Ok(self.put(text, &self.found)?.map(|edit| (edit, self.found.len())))
    }

    fn put(&self, text: &str, places: &[Range<usize>]) -> Result<Option<Edit>, TooLong> {
        let Some(last) = places.last() else { return Ok(None) };
        // the length is known before anything is put together: a long word for a short one makes gigabytes
        let gone: usize = places.iter().map(ExactSizeIterator::len).sum();
        let long = self.with.len().checked_mul(places.len()).and_then(|more| (text.len() - gone).checked_add(more));
        let long = long.filter(|&long| long <= MAX_TEXT.max(text.len())).ok_or(TooLong)?;
        let (mut new, mut from) = (String::with_capacity(long), 0);
        for place in places {
            new.push_str(&text[from..place.start]);
            new.push_str(&self.with);
            from = place.end;
        }
        let end = new.len();
        new.push_str(&text[last.end..]);
        Ok(Some(Edit { text: new, start: end, end }))
    }

    /// What the editor colours: the words, and the line and column of the place shown.
    pub fn colours(&self, text: &str) -> Colours {
        let now = self.place().map(|p| {
            let before = &text[..p.start.min(text.len())];
            (before.matches('\n').count(), before.len() - before.rfind('\n').map_or(0, |i| i + 1))
        });
        Colours { what: self.what.clone(), now }
    }

    pub fn view(&self, lang: Lang, look: Look) -> Element<'_, Msg> {
        let small = |label: String, message: Option<Msg>| {
            button(text(label).size(13).center()).padding([6, 10]).style(look::quiet(look)).on_press_maybe(message)
        };
        let some = !self.found.is_empty();
        let step = |label: &str, message: Msg| small(label.to_owned(), some.then_some(message));
        let count = if self.what.is_empty() {
            String::new()
        } else if some {
            let words = lang.own("{n} из {all}", "{n} of {all}").to_owned();
            crate::i18n::fill(words, &[("n", (self.now + 1).to_string()), ("all", self.found.len().to_string())])
        } else {
            lang.own("Нет", "None").to_owned()
        };
        let none = !some && !self.what.is_empty();
        let what = text_input(lang.own("Найти в тексте", "Find in the text"), &self.what)
            .id(WHAT)
            .on_input(Msg::What)
            .on_submit(Msg::Next)
            .size(13)
            .padding([6, 9])
            .style(look::number(look, none));
        let with = text_input(lang.own("Заменить на", "Replace with"), &self.with)
            .on_input(Msg::With)
            .on_submit(Msg::Replace)
            .size(13)
            .padding([6, 9])
            .style(look::number(look, false));
        let count = text(count).size(12).color(if none { look.bad() } else { look.soft() });
        iced::widget::container(
            column![
                row![
                    what.width(Fill),
                    count,
                    step("↑", Msg::Back),
                    step("↓", Msg::Next),
                    button(text("×").size(14)).padding([5, 8]).style(look::quiet(look)).on_press(Msg::Close),
                ]
                .spacing(5)
                .align_y(Center),
                row![
                    with.width(Fill),
                    step(lang.own("Заменить", "Replace"), Msg::Replace),
                    step(lang.own("Все", "All"), Msg::ReplaceAll),
                ]
                .spacing(5)
                .align_y(Center),
            ]
            .spacing(5),
        )
        .padding(6)
        .style(look::panel(look))
        .into()
    }
}

/// A letter as it is compared: small, and ё as е, which people write for each other.
fn folded(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'ё' => 'е',
        c => c,
    }
}

/// Where `what` stands in the text, capital letters or small, one place after another.
pub fn places(text: &str, what: &str) -> Vec<Range<usize>> {
    let what: Vec<char> = what.chars().map(folded).collect();
    let Some((&first, rest)) = what.split_first() else { return Vec::new() };
    let mut found: Vec<Range<usize>> = Vec::new();
    for (start, c) in text.char_indices() {
        if folded(c) != first || found.last().is_some_and(|last| start < last.end) {
            continue;
        }
        let mut after = text[start + c.len_utf8()..].chars();
        let mut end = start + c.len_utf8();
        if rest.iter().all(|&wanted| {
            after.next().is_some_and(|c| {
                end += c.len_utf8();
                folded(c) == wanted
            })
        }) {
            found.push(start..end);
        }
    }
    found
}

/// What is coloured in the editor.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Colours {
    what: String,
    now: Option<(usize, usize)>,
}

/// Colours what is found, line by line. The editor always has it, so that opening the bar leaves the editor as it is.
pub struct Painter {
    colours: Colours,
    line: usize,
}

impl Highlighter for Painter {
    type Settings = Colours;
    /// Whether it is the place shown now.
    type Highlight = bool;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, bool)>;

    fn new(colours: &Colours) -> Self {
        Self { colours: colours.clone(), line: 0 }
    }

    fn update(&mut self, colours: &Colours) {
        self.colours.clone_from(colours);
        self.line = 0;
    }

    fn change_line(&mut self, line: usize) {
        self.line = self.line.min(line);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let n = self.line;
        self.line += 1;
        let found = places(line, &self.colours.what);
        let marked = found.into_iter().map(|p| (p.clone(), self.colours.now == Some((n, p.start))));
        marked.collect::<Vec<_>>().into_iter()
    }

    fn current_line(&self) -> usize {
        self.line
    }
}

/// The colour of what is found, and a stronger one for the place shown.
pub fn paint(now: &bool, theme: &Theme) -> Format<iced::Font> {
    let palette = theme.palette();
    let colour: Color = if *now { palette.danger } else { palette.primary };
    Format { color: Some(colour), font: now.then_some(look::BOLD) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seek(text: &str, what: &str, with: &str) -> Seek {
        let mut seek = Seek { what: what.to_owned(), with: with.to_owned(), ..Seek::default() };
        seek.look(text, 0);
        seek
    }

    #[test]
    fn words_are_found_whatever_their_capitals_and_yo() {
        let text = "Ёлка, елка и ЕЛКИ. ёл";
        let found: Vec<&str> = places(text, "елк").into_iter().map(|p| &text[p]).collect();
        assert_eq!(found, ["Ёлк", "елк", "ЕЛК"]);
        assert_eq!(places("аааа", "аа"), [0..4, 4..8], "one after another");
        assert!(places("текст", "").is_empty() && places("", "т").is_empty() && places("тек", "текст").is_empty());
    }

    #[test]
    fn the_places_go_round_from_where_the_cursor_is() {
        let text = "один два один два один";
        let mut s = Seek { what: "один".to_owned(), ..Seek::default() };
        s.look(text, 10);
        let second = text.match_indices("один").nth(1).map(|(i, _)| i);
        assert_eq!(s.place().map(|p| p.start), second);
        s.step(false);
        s.step(false);
        assert_eq!(s.place().map(|p| p.start), Some(0), "round the end");
        s.step(true);
        assert_eq!(s.now, 2);
        s.look("ничего", 0);
        s.step(true);
        assert_eq!(s.place(), None);
    }

    #[test]
    fn one_place_or_every_one_is_replaced() {
        let text = "ток I, Ток I2, ток";
        let one = seek(text, "ток", "заряд").replaced(text).expect("short").expect("found");
        assert_eq!((one.text.as_str(), one.start), ("заряд I, Ток I2, ток", "заряд".len()));
        let (all, n) = seek(text, "ток", "").all_replaced(text).expect("short").expect("found");
        assert_eq!((all.text.as_str(), n), (" I,  I2, ", 3));
        assert_eq!(seek(text, "нет", "x").replaced(text), Ok(None));
        assert_eq!(seek(text, "нет", "x").all_replaced(text), Ok(None));
    }

    #[test]
    fn the_editor_colours_what_is_found_and_the_place_shown_stands_out() {
        let text = "а б\nб а б";
        let mut s = seek(text, "б", "");
        s.step(false);
        s.step(false);
        let mut painter = Painter::new(&s.colours(text));
        let lines: Vec<Vec<(Range<usize>, bool)>> = text.lines().map(|l| painter.highlight_line(l).collect()).collect();
        assert_eq!(lines, [vec![(3..5, false)], vec![(0..2, false), (6..8, true)]]);
        painter.change_line(1);
        assert_eq!(painter.current_line(), 1);
    }

    #[test]
    fn a_text_never_grows_beyond_what_a_note_holds() {
        let text = "а ".repeat(5000);
        let long = "б".repeat(1000);
        assert_eq!(seek(&text, "а", &long).all_replaced(&text), Err(TooLong), "5000 places of 2000 bytes");
        assert!(matches!(seek(&text, "а", &long).replaced(&text), Ok(Some(_))), "one of them has room");
        let huge = "б".repeat(MAX_TEXT / 2);
        assert_eq!(seek(&text, "а", &huge).replaced(&text), Err(TooLong));
        // one that is too long already may be made shorter
        let text = "а ".repeat(MAX_TEXT / 2);
        assert!(matches!(seek(&text, "а", "").all_replaced(&text), Ok(Some((edit, _))) if edit.text.len() == MAX_TEXT / 2));
        assert!(matches!(seek(&text, "а", "б").all_replaced(&text), Ok(Some(_))));
    }
}
