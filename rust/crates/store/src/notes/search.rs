//! Looking for words in the titles and the texts of the notes.

use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use super::{NoteStore, Place, Summary, changed_at, files, is_space, newest_first, read, summary, words};

/// About how many characters of the text are shown around a match.
const SNIPPET: usize = 90;
/// How many of them stand before it, when there is enough text after it.
const BEFORE: usize = 30;

/// Bytes of texts that are kept for the next letter of a search; what is over it is read again each time.
const KEPT: usize = 64 * 1024 * 1024;

/// The texts of the last searches by their files. To read a thousand notes with their versions takes half a second, too
/// long for every letter that is typed.
pub(super) type Texts = HashMap<PathBuf, Text>;

/// What a search needs of a note.
pub(super) struct Text {
    /// How long the file was and when it was changed: when either is another, it is read again.
    stamp: Stamp,
    summary: Summary,
    text: String,
    folded_title: String,
    folded: String,
}

type Stamp = (u64, Option<SystemTime>);

/// A note that has all the words looked for.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// What a list shows of it.
    pub summary: Summary,
    /// The place in the text; none when only the title has the words.
    pub snippet: Option<Snippet>,
}

/// A piece of a text in one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// The piece, with "…" where the text goes on.
    pub text: String,
    /// Where the words looked for stand in it, in bytes; in order, and never one over another.
    pub matches: Vec<Range<usize>>,
}

impl NoteStore {
    /// The notes that have every word of `query`, each in the title or in the text, wherever in a longer word it stands.
    /// Large and small letters are the same, and so are ё and е. Those with all the words in the title come first, then
    /// the order is that of [`Self::list`]. Without a word it is the whole list; damaged files are left out.
    #[must_use]
    pub fn search(&self, query: &str, place: Place) -> Vec<Found> {
        let query = fold(query);
        let words = words(&query);
        let _one = self.lock();
        let mut kept = self.texts.lock().expect("no thread panics while it searches");
        let folder = self.folder_of(place);
        let files: HashMap<PathBuf, Option<Stamp>> = files(folder).into_iter().map(|(_, p)| (p.clone(), stamp(&p))).collect();
        // of notes that are gone or were changed nothing stays
        kept.retain(|path, text| path.parent() != Some(folder) || files.get(path) == Some(&Some(text.stamp)));
        let mut size: usize = kept.values().map(Text::size).sum();
        let mut found = Vec::new();
        for (path, stamp) in files {
            if let Some(text) = kept.get(&path) {
                found.extend(text.find(&words));
            } else if let Some(text) = stamp.and_then(|stamp| Text::read(&path, stamp, place)) {
                found.extend(text.find(&words));
                size += text.size();
                if size <= KEPT {
                    kept.insert(path, text);
                } else {
                    size -= text.size();
                }
            }
        }
        found.sort_by(|(a_title, a), (b_title, b)| b_title.cmp(a_title).then_with(|| newest_first(&a.summary, &b.summary)));
        found.into_iter().map(|(_, note)| note).collect()
    }
}

fn stamp(path: &Path) -> Option<Stamp> {
    let about = fs::metadata(path).ok()?;
    Some((about.len(), about.modified().ok()))
}

impl Text {
    /// None for a damaged file.
    fn read(path: &Path, stamp: Stamp, place: Place) -> Option<Self> {
        let note = read(path).ok()?;
        let deleted = if place == Place::Trash { Some(changed_at(path).ok()?) } else { None };
        let summary = summary(&note, deleted);
        Some(Self { stamp, folded_title: fold(&summary.title), folded: fold(&note.text), summary, text: note.text })
    }

    fn size(&self) -> usize {
        self.text.len() + self.folded.len()
    }

    /// Whether the title has all the words, and the note; none when a word is missing.
    fn find(&self, words: &[&str]) -> Option<(bool, Found)> {
        let mut in_title = true;
        let mut first: Option<Range<usize>> = None;
        for word in words {
            let titled = self.folded_title.contains(word);
            in_title &= titled;
            match self.folded.find(word) {
                Some(at) if first.as_ref().is_none_or(|f| at < f.start) => first = Some(at..at + word.len()),
                Some(_) => {}
                None if titled => {}
                None => return None,
            }
        }
        let snippet = first.map(|place| snippet(&self.text, place, words));
        Some((in_title, Found { summary: self.summary.clone(), snippet }))
    }
}

/// The text around a match, cut between words.
fn snippet(text: &str, place: Range<usize>, words: &[&str]) -> Snippet {
    let after = |at: usize, count: usize| text[at..].char_indices().nth(count).map_or(text.len(), |(i, _)| at + i);
    let to = after(place.start, SNIPPET - BEFORE);
    // near the end of the text there is more room before the match
    let room = SNIPPET - text[place.start..to].chars().count();
    let mut from = text[..place.start].char_indices().rev().take(room).last().map_or(place.start, |(i, _)| i);
    let mut to = to.max(place.end);
    if text[..from].chars().next_back().is_some_and(|c| !is_space(c))
        && let Some((space, c)) = text[from..place.start].char_indices().find(|&(_, c)| is_space(c))
    {
        from += space + c.len_utf8();
    }
    if text[to..].chars().next().is_some_and(|c| !is_space(c))
        && let Some(space) = text[place.end..to].rfind(is_space)
    {
        to = place.end + space;
    }
    let goes_on = |rest: &str| rest.contains(|c| !is_space(c));
    let mut line = if goes_on(&text[..from]) { "…".to_owned() } else { String::new() };
    let begin = line.len();
    line.push_str(&super::words(&text[from..to]).join(" "));
    let matches = places(&fold(&line[begin..]), words).into_iter().map(|m| m.start + begin..m.end + begin).collect();
    if goes_on(&text[to..]) {
        line.push('…');
    }
    Snippet { text: line, matches }
}

/// Where the words stand in a folded text; places that touch are one.
fn places(text: &str, words: &[&str]) -> Vec<Range<usize>> {
    let mut all: Vec<Range<usize>> =
        words.iter().flat_map(|word| text.match_indices(word).map(|(at, word)| at..at + word.len())).collect();
    all.sort_by_key(|m| m.start);
    let mut out: Vec<Range<usize>> = Vec::new();
    for m in all {
        match out.last_mut() {
            Some(last) if m.start <= last.end => last.end = last.end.max(m.end),
            _ => out.push(m),
        }
    }
    out
}

/// Small letters, and е for ё. Every letter keeps its length in bytes, so that a place in the folded text is the same place
/// in the text itself; the few whose small form is longer or shorter stay as they are.
fn fold(text: &str) -> String {
    text.chars().map(small).collect()
}

fn small(c: char) -> char {
    match c {
        'Ё' | 'ё' => 'е',
        'а'..='я' => c,
        _ if c.is_ascii() => c.to_ascii_lowercase(),
        _ => {
            let mut low = c.to_lowercase();
            low.next().filter(|l| low.next().is_none() && l.len_utf8() == c.len_utf8()).unwrap_or(c)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folded_text_has_every_letter_in_its_place() {
        for text in ["Ёлка И ЁЖ", "Straße ẞ", "İstanbul", "300 K", "ΑΒΓ Ωμέγα", "ǅ ﬁ Ⱥ", "𐐀 😀"] {
            let folded = fold(text);
            let ends = |t: &str| t.char_indices().map(|(i, _)| i).collect::<Vec<_>>();
            assert_eq!(ends(&folded), ends(text), "{text}");
        }
        assert_eq!(fold("Ёлка И ЁЖ, Straße, ΑΒΓ"), "елка и еж, straße, αβγ");
    }

    #[test]
    fn places_that_touch_or_lie_over_one_another_are_one() {
        assert_eq!(places("замечание меч", &["меч", "замеч", "ание"]), [0..18, 19..25]);
        assert_eq!(places("ab ab", &["ab"]), [0..2, 3..5]);
    }
}
