//! Looking for words in the notes, and notes that come from a backup.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use vecscribe_store::notes::{Brought, Format, Found, MAX_TEXT, NoteError, NoteFile, NoteStore, Place, Save, with_pictures};

/// A folder of its own for every test, taken away at its end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("vecscribe-search-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Notes made one after the other, each a second later.
fn store(folder: &Folder, notes: &[(Option<&str>, &str)]) -> NoteStore {
    let now = Arc::new(Mutex::new(1_000_000.0));
    let clock = move || {
        let mut now = now.lock().expect("a clock");
        *now += 1.0;
        *now
    };
    let store = NoteStore::with_clock(&folder.0, Arc::new(clock));
    for (title, text) in notes {
        let asked = Save { title: title.map(str::to_owned), ..Save::default() };
        store.save(None, text, Format::Markdown, asked).expect("saved");
    }
    store
}

fn titles(found: &[Found]) -> Vec<&str> {
    found.iter().map(|f| f.summary.title.as_str()).collect()
}

/// The snippet with its matches in brackets.
fn marked(found: &Found) -> String {
    let snippet = found.snippet.as_ref().expect("a snippet");
    let mut out = snippet.text.clone();
    for m in snippet.matches.iter().rev() {
        out.insert(m.end, ']');
        out.insert(m.start, '[');
    }
    out
}

#[test]
fn every_word_must_be_in_the_title_or_in_the_text() {
    let folder = Folder::new();
    let store = store(
        &folder,
        &[
            (Some("Физика"), "Закон Ома для участка цепи"),
            (Some("Ёлка и закон"), "Про праздник"),
            (Some("Покупки"), "хлеб, молоко"),
            (Some("Химия"), "закон сохранения; физика тут ни при чём"),
        ],
    );
    let search = |query: &str| store.search(query, Place::Notes);
    assert_eq!(titles(&search("закон")), ["Ёлка и закон", "Химия", "Физика"], "a title comes first, then the newest");
    assert_eq!(titles(&search("  ЗАКОН\tфизика ")), ["Химия", "Физика"], "one word may be in the title, one in the text");
    assert_eq!(titles(&search("ЕЛКА")), ["Ёлка и закон"]);
    assert_eq!(titles(&search("ёлка")), ["Ёлка и закон"]);
    assert_eq!(titles(&search("хранен")), ["Химия"], "the middle of a word");
    assert_eq!(search("закон Ньютона"), []);
    assert_eq!(titles(&search(" ")), titles(&search("")));
    assert_eq!(search("").iter().map(|f| f.summary.clone()).collect::<Vec<_>>(), store.list(Place::Notes));
    // only the title has it: nothing to show of the text
    let found = search("елка");
    assert_eq!(found[0].snippet, None);
    assert_eq!(marked(&search("закон ома")[0]), "[Закон] [Ома] для участка цепи");
}

#[test]
fn the_trash_is_searched_apart_and_damaged_notes_are_left_out() {
    let folder = Folder::new();
    let store = store(&folder, &[(None, "закон Ома"), (None, "закон Гука")]);
    let gone = store.search("гука", Place::Notes)[0].summary.id.clone();
    store.remove(&gone).expect("removed");
    fs::write(folder.0.join("00000000000000aa.json"), "{\"text\": \"закон").expect("written");
    assert_eq!(titles(&store.search("закон", Place::Notes)), ["закон Ома"]);
    let trash = store.search("закон", Place::Trash);
    assert_eq!(titles(&trash), ["закон Гука"]);
    assert!(trash[0].summary.deleted.is_some());
}

#[test]
fn a_search_sees_what_was_changed_since_the_last_one() {
    let folder = Folder::new();
    let store = store(&folder, &[(None, "закон Ома"), (None, "закон Гука")]);
    let search = |query: &str| store.search(query, Place::Notes);
    let id = search("ома")[0].summary.id.clone();
    // the texts are as long as before: the time tells them apart
    store.save(Some(&id), "закон Ими", Format::Markdown, Save::default()).expect("saved");
    assert_eq!((search("ома").len(), titles(&search("ими"))), (0, vec!["закон Ими"]));
    store.rename(&id, "Тема").expect("renamed");
    assert_eq!(titles(&search("ими")), ["Тема"]);
    store.remove(&id).expect("removed");
    assert_eq!((search("закон").len(), store.search("тема", Place::Trash).len()), (1, 1));
    store.restore(&id).expect("restored");
    assert_eq!((search("закон").len(), store.search("закон", Place::Trash).len()), (2, 0));
    // another program wrote it
    fs::write(folder.0.join(format!("{id}.json")), file("чужое").bytes()).expect("written");
    assert_eq!(search("закон").len(), 1, "a file with another id in it is damaged");
}

#[test]
fn a_snippet_is_a_line_cut_between_words() {
    let folder = Folder::new();
    let long = format!("{}\n\nищем\r\n  иголку {}", "до неё сено ".repeat(20), "и после неё сено ".repeat(20));
    let store = store(&folder, &[(Some("a"), &long), (Some("b"), "коротко:\nиголка"), (Some("c"), &"иголка".repeat(100))]);
    let found = store.search("иголк", Place::Notes);
    let by = |title: &str| found.iter().find(|f| f.summary.title == title).expect("found");
    let line = marked(by("a"));
    assert_eq!(line, "…сено до неё сено ищем [иголк]у и после неё сено и после неё сено и после неё сено и…");
    assert_eq!(marked(by("b")), "коротко: [иголк]а");
    // a word longer than the line is cut where it must be
    let snippet = by("c").snippet.clone().expect("a snippet");
    assert!(snippet.text.chars().count() <= 91 && snippet.text.ends_with('…'), "{}", snippet.text);
    assert_eq!(snippet.matches[0], 0.."иголк".len());
    // near the end there is more of what stands before
    let end = format!("{} конец", "слово ".repeat(60));
    let id = store.save(None, &end, Format::Plain, Save::default()).expect("saved").id;
    let found = store.search("конец", Place::Notes);
    assert_eq!(found[0].summary.id, id);
    let line = marked(&found[0]);
    assert!(line.starts_with("…слово") && line.ends_with("слово [конец]") && line.chars().count() > 80, "{line}");
}

#[test]
fn letters_of_unequal_length_do_not_shift_the_matches() {
    let folder = Folder::new();
    let store = store(&folder, &[(Some("a"), "İİİ ẞẞ 300 K 😀 ΩΜΈΓΑ Ёж")]);
    assert_eq!(marked(&store.search("ωμέγα еж", Place::Notes)[0]), "İİİ ẞẞ 300 K 😀 [ΩΜΈΓΑ] [Ёж]");
}

const ID: &str = "0123456789abcdef";

fn file(text: &str) -> NoteFile {
    // as the Python version writes it, with a field this one does not know
    let data = format!(
        "{{\"id\": \"{ID}\", \"title\": \"\", \"text\": {text:?}, \"created\": 5, \"changed\": 7.5, \"rev\": 3, \"color\": 1}}"
    );
    NoteFile::new(ID, data.into_bytes()).expect("a note")
}

#[test]
fn a_note_is_brought_under_its_own_id_byte_for_byte() {
    let folder = Folder::new();
    let store = store(&folder, &[]);
    let note = file("Закон Ома");
    assert_eq!(store.would_bring(&note, ""), Brought::Added);
    assert_eq!(store.bring(&note, Place::Notes, " (из копии)"), Ok(Brought::Added));
    assert_eq!(fs::read(folder.0.join(format!("{ID}.json"))).expect("a file"), note.bytes());
    assert_eq!(store.file(ID, Place::Notes).as_ref(), Ok(&note));
    assert_eq!(store.ids(Place::Notes), [ID]);
    assert_eq!(store.bring(&note, Place::Notes, " (из копии)"), Ok(Brought::Same(ID.to_owned(), Place::Notes)));
    store.remove(ID).expect("removed");
    assert_eq!(store.would_bring(&note, ""), Brought::Same(ID.to_owned(), Place::Trash));
    assert_eq!(store.bring(&note, Place::Notes, " (из копии)"), Ok(Brought::Same(ID.to_owned(), Place::Trash)));
}

#[test]
fn another_note_of_the_same_id_stays_and_the_one_brought_is_added_once() {
    let folder = Folder::new();
    let store = store(&folder, &[]);
    store.bring(&file("Старый текст"), Place::Notes, "").expect("added");
    let here = store.get(ID).expect("a note");
    let new = file("Новый текст");
    let Ok(Brought::Copied(id, title)) = store.bring(&new, Place::Notes, " (из копии)") else { panic!("not a copy") };
    let copy = store.get(&id).expect("a note");
    assert_eq!((copy.summary.title.as_str(), copy.text.as_str(), copy.summary.rev), ("Новый текст (из копии)", "Новый текст", 3));
    assert_eq!((store.get(ID).as_ref(), title), (Ok(&here), copy.summary.title));
    assert_eq!(store.bring(&new, Place::Notes, " (из копии)"), Ok(Brought::Same(id.clone(), Place::Notes)));
    // the copy was written in since: that text is not lost either
    store.save(Some(&id), "Дописано", Format::Markdown, Save::default()).expect("saved");
    assert!(matches!(store.bring(&new, Place::Trash, " (из копии)"), Ok(Brought::Copied(other, _)) if other != id));
    assert_eq!((store.ids(Place::Notes).len(), store.ids(Place::Trash).len()), (2, 1));
    // a long title gives way to the mark
    store.rename(ID, &"я".repeat(120)).expect("renamed");
    let long = store.file(ID, Place::Notes).expect("a file");
    store.rename(ID, "иначе").expect("renamed");
    let Ok(Brought::Copied(id, _)) = store.bring(&long, Place::Notes, " (из копии)") else { panic!("not a copy") };
    assert_eq!(store.get(&id).expect("a note").summary.title, format!("{} (из копии)", "я".repeat(109)));
}

#[test]
fn files_that_would_spoil_a_note_are_refused() {
    let damaged = Err(NoteError::Damaged(ID.to_owned()));
    let new = |data: String| NoteFile::new(ID, data.into_bytes()).map(|n| n.title());
    for wrong in [
        String::new(),
        "[]".to_owned(),
        "[".repeat(100_000),
        "{\"id\": \"fedcba9876543210\", \"text\": \"\"}".to_owned(),
        format!("{{\"id\": \"{ID}\"}}"),
        format!("{{\"id\": \"{ID}\", \"text\": \"\", \"rev\": 9223372036854775807}}"),
        format!("{{\"id\": \"{ID}\", \"text\": \"\", \"rev\": -1}}"),
        format!("{{\"id\": \"{ID}\", \"text\": \"\", \"changed\": \"inf\"}}"),
        format!(
            "{{\"id\": \"{ID}\", \"text\": \"\", \"versions\": [{{\"n\": 9223372036854775807, \"at\": 1, \"text\": \"\"}}]}}"
        ),
    ] {
        assert_eq!(new(wrong.clone()), damaged, "{}", &wrong[..wrong.len().min(80)]);
    }
    assert_eq!(NoteFile::new(ID, vec![0xff, 0xfe]), Err(NoteError::Damaged(ID.to_owned())));
    assert_eq!(NoteFile::new("../../evil", b"{}".to_vec()), Err(NoteError::NoNote));
    let long = format!("{{\"id\": \"{ID}\", \"text\": \"{}\"}}", "a".repeat(MAX_TEXT + 1));
    assert_eq!(new(long), Err(NoteError::TooLong));
}

#[test]
fn pictures_get_other_names_only_where_they_are_mentioned() {
    let names = HashMap::from([("a.png".to_owned(), "a-2.png".to_owned())]);
    let text = "a.png ![x](a.png){width=60} и [y](a.png)\n![](b.png) (a.png) ](a.png";
    assert_eq!(with_pictures(text, &names), "a.png ![x](a-2.png){width=60} и [y](a-2.png)\n![](b.png) (a.png) ](a.png");
    let note = file("![](a.png)").with_pictures(&names);
    assert_eq!((note.text(), note.id()), ("![](a-2.png)", ID));
    let same = file("![](b.png)");
    assert_eq!(same.with_pictures(&names), same, "not a byte of it is changed");
}
