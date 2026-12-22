//! My notes: the store, its files, versions and the trash.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use vecscribe_store::notes::{
    Format, MAX_NOTES, MAX_TEXT, MAX_VERSIONS, NoteError, NoteStore, Place, Save, Summary, default_title,
};

/// A folder of its own for every test, taken away at its end.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!("vecscribe-notes-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        Self(std::env::temp_dir().join(name))
    }

    fn notes(&self) -> PathBuf {
        self.0.join("notes")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A store and the hand on its clock.
fn store(folder: &Folder) -> (NoteStore, Arc<Mutex<f64>>) {
    let now = Arc::new(Mutex::new(1_000_000.0));
    let clock = Arc::clone(&now);
    let store = NoteStore::with_clock(folder.notes(), Arc::new(move || *clock.lock().expect("a clock")));
    (store, now)
}

fn later(clock: &Mutex<f64>, seconds: f64) {
    *clock.lock().expect("a clock") += seconds;
}

fn save(store: &NoteStore, id: Option<&str>, text: &str) -> Summary {
    store.save(id, text, Format::Markdown, Save::default()).expect("saved")
}

fn titled(title: &str) -> Save {
    Save { title: Some(title.to_owned()), ..Save::default() }
}

fn starts(store: &NoteStore, id: &str) -> Vec<String> {
    store.versions(id).expect("versions").into_iter().map(|v| v.start).collect()
}

#[test]
fn the_title_is_the_first_heading_or_the_first_words() {
    for (text, title) in [
        ("# Письмо бабушке\n\nпривет", "Письмо бабушке"),
        ("Первая строка\n## Потом заголовок", "Потом заголовок"),
        ("**Важно** и _очень_ `код`", "Важно и очень код"),
        ("- пункт один\n- два", "пункт один"),
        ("1. раз\n2. два", "раз"),
        ("> цитата", "цитата"),
        ("[ссылка](http://x.y) тут", "ссылка тут"),
        ("![](a.png)\n\nПосле картинки", "После картинки"),
        ("\n\n   \n  слова  с   пробелами \n", "слова с пробелами"),
        ("", ""),
        ("   \n\n", ""),
        ("#\n\n", ""),
    ] {
        assert_eq!(default_title(text), title, "{text:?}");
    }
    let title = default_title(&"слово ".repeat(40));
    assert!(title.chars().count() <= 60 && title.ends_with('…') && !title.contains("слов…"), "{title}");
    assert_eq!(default_title(&"я".repeat(200)).chars().count(), 60);
}

#[test]
fn a_note_is_saved_read_and_listed() {
    let folder = Folder::new();
    let (store, _) = store(&folder);
    let made = save(&store, None, "# Тема\n\nтекст");
    assert_eq!((made.id.len(), made.title.as_str(), made.custom, made.size), (16, "Тема", false, 13));
    let got = store.get(&made.id).expect("a note");
    assert_eq!((got.text.as_str(), got.summary.format), ("# Тема\n\nтекст", Format::Markdown));
    assert_eq!(store.list(Place::Notes).iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), [made.id.as_str()]);
    let names: Vec<String> = fs::read_dir(folder.notes())
        .expect("a folder")
        .map(|e| e.expect("a file").file_name().to_string_lossy().into())
        .collect();
    assert_eq!(names, [format!("{}.json", made.id)]);
}

#[test]
fn the_list_is_newest_first() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let mut ids = Vec::new();
    for word in ["один", "два", "три"] {
        ids.push(save(&store, None, word).id);
        later(&clock, 5.0);
    }
    save(&store, Some(&ids[0]), "один, потом дописано");
    let listed: Vec<String> = store.list(Place::Notes).into_iter().map(|n| n.id).collect();
    assert_eq!(listed, [ids[0].clone(), ids[2].clone(), ids[1].clone()]);
}

#[test]
fn a_title_can_be_given_kept_and_given_up() {
    let folder = Folder::new();
    let (store, _) = store(&folder);
    let made = store.save(None, "# Другое", Format::Markdown, titled("Моё")).expect("saved");
    assert!(made.title == "Моё" && made.custom);
    assert_eq!(save(&store, Some(&made.id), "# Третье").title, "Моё");
    assert_eq!(store.save(Some(&made.id), "# Третье", Format::Markdown, titled("")).expect("saved").title, "Третье");
    assert_eq!(store.rename(&made.id, "  Новое   имя ").expect("renamed").title, "Новое имя");
    assert_eq!(store.rename(&made.id, "").expect("renamed").title, "Третье");
    assert_eq!(store.rename(&made.id, &"я".repeat(500)).expect("renamed").title.chars().count(), 120);
    assert_eq!(
        (Format::named(Some("docx")), Format::named(Some("plain")), Format::named(None)),
        (Format::Markdown, Format::Plain, Format::Markdown)
    );
}

#[test]
fn names_are_checked_strictly_so_that_no_path_leads_out() {
    let folder = Folder::new();
    let (store, _) = store(&folder);
    fs::create_dir_all(&folder.0).expect("a folder");
    fs::write(folder.0.join("secret.json"), "{}").expect("a file");
    let a16 = "a".repeat(16);
    let digits = "٠".repeat(16);
    for bad in [
        "../x",
        "..",
        "../../etc/passwd",
        &a16[..15],
        "0123456789abcdeF",
        "0123456789abcde",
        "0123456789abcdef0",
        "0123456789abcdef.json",
        "0123456789abcde/",
        "",
        " 0123456789abcdef",
        "trash",
        "0123456789abcdef\n",
        &digits,
        "../secret",
    ] {
        let code = |found: Result<(), NoteError>| found.expect_err(bad).code();
        assert_eq!(code(store.get(bad).map(drop)), "no_note", "{bad:?}");
        assert_eq!(code(store.remove(bad)), "no_note");
        assert_eq!(code(store.restore(bad).map(drop)), "no_note");
        assert_eq!(code(store.versions(bad).map(drop)), "no_note");
        assert_eq!(code(store.duplicate(bad, None).map(drop)), "no_note");
        assert_eq!(code(store.save(Some(bad), "x", Format::Markdown, Save::default()).map(drop)), "no_note");
        assert_eq!(code(store.rename(bad, "x").map(drop)), "no_note");
        assert_eq!(code(store.version(bad, 1).map(drop)), "no_note");
    }
    assert_eq!(fs::read_to_string(folder.0.join("secret.json")).expect("untouched"), "{}");
    assert!(store.list(Place::Notes).is_empty());
}

#[test]
fn limits_are_coded_errors() {
    let folder = Folder::new();
    let (store, _) = store(&folder);
    let code = |text: &str| store.save(None, text, Format::Markdown, Save::default()).expect_err("too long").code();
    assert_eq!(code(&"a".repeat(MAX_TEXT + 1)), "note_too_long");
    assert_eq!(code(&"я".repeat(MAX_TEXT / 2 + 1)), "note_too_long");
    assert!(store.list(Place::Notes).is_empty());
    let first = save(&store, None, &"a".repeat(MAX_TEXT)).id;
    assert_eq!(store.get(&first).expect("a note").summary.size, MAX_TEXT);
    for n in 1..MAX_NOTES {
        save(&store, None, &n.to_string());
    }
    assert_eq!(store.save(None, "one more", Format::Markdown, Save::default()).expect_err("full").code(), "too_many_notes");
    save(&store, Some(&first), "still can be changed");
    assert_eq!(store.duplicate(&first, None).expect_err("full").code(), "too_many_notes");
    store.remove(&first).expect("removed");
    save(&store, None, "one more");
    assert_eq!(store.restore(&first).expect_err("full").code(), "too_many_notes");
}

#[test]
fn damaged_files_are_left_out_of_the_list_and_told_when_opened() {
    let folder = Folder::new();
    let (store, _) = store(&folder);
    let good = save(&store, None, "good").id;
    let junk: [(&str, &[u8]); 9] = [
        ("aaaaaaaaaaaaaaaa", b"\xff\xfe not utf-8"),
        ("bbbbbbbbbbbbbbbb", b"{\"id\": \"bbbbbbbbbbbbbbbb\", \"te"),
        ("cccccccccccccccc", b"[1, 2]"),
        ("dddddddddddddddd", b""),
        ("eeeeeeeeeeeeeeee", b"{\"id\": \"other\", \"text\": \"x\"}"),
        ("ffffffffffffffff", b"{\"id\": \"ffffffffffffffff\"}"),
        ("1111111111111111", b"{\"id\": \"1111111111111111\", \"text\": \"x\", \"versions\": [{\"n\": \"a\"}]}"),
        ("2222222222222222", b"{\"id\": \"2222222222222222\", \"text\": 5}"),
        ("3333333333333333", b"{\"id\": \"3333333333333333\", \"text\": \"x\", \"versions\": 7}"),
    ];
    for (name, data) in junk {
        fs::write(folder.notes().join(format!("{name}.json")), data).expect("a file");
    }
    fs::write(folder.notes().join("readme.txt"), "not a note").expect("a file");
    fs::write(folder.notes().join("short.json"), "{}").expect("a file");
    assert_eq!(store.list(Place::Notes).into_iter().map(|n| n.id).collect::<Vec<_>>(), [good]);
    for (name, _) in junk {
        assert_eq!(store.get(name).expect_err(name).code(), "note_damaged");
        assert_eq!(store.versions(name).expect_err(name).code(), "note_damaged");
        assert_eq!(store.save(Some(name), "x", Format::Markdown, Save::default()).expect_err(name).code(), "note_damaged");
    }
    assert_eq!(store.pictures(), "");
    save(&store, None, "new one");
    assert_eq!(store.list(Place::Notes).len(), 2);
    let file = Folder::new();
    fs::create_dir_all(&file.0).expect("a folder");
    fs::write(file.notes(), "a file where the folder should be").expect("a file");
    assert!(NoteStore::new(file.notes()).list(Place::Notes).is_empty());
}

#[test]
fn a_version_is_made_when_the_text_differs_and_the_last_is_old_enough() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let note = save(&store, None, "первое").id;
    assert!(starts(&store, &note).is_empty());
    later(&clock, 5.0);
    save(&store, Some(&note), "второе");
    assert_eq!(starts(&store, &note), ["первое"]);
    later(&clock, 5.0);
    save(&store, Some(&note), "третье");
    later(&clock, 590.0);
    save(&store, Some(&note), "четвёртое");
    assert_eq!(starts(&store, &note), ["первое"]);
    later(&clock, 10.0);
    save(&store, Some(&note), "пятое");
    assert_eq!(starts(&store, &note), ["четвёртое", "первое"]);
    later(&clock, 5000.0);
    save(&store, Some(&note), "пятое");
    assert_eq!(starts(&store, &note).len(), 2);
}

#[test]
fn a_snapshot_keeps_the_text_that_is_saved_and_never_twice() {
    let folder = Folder::new();
    let (store, _) = store(&folder);
    let snapshot = Save { snapshot: true, ..Save::default() };
    let note = save(&store, None, "одно").id;
    store.save(Some(&note), "другое", Format::Markdown, snapshot.clone()).expect("saved");
    assert_eq!(starts(&store, &note), ["другое", "одно"]);
    store.save(Some(&note), "другое", Format::Markdown, snapshot.clone()).expect("saved");
    store.save(Some(&note), "  \n", Format::Markdown, snapshot).expect("saved");
    assert_eq!(starts(&store, &note).len(), 2);
    assert_eq!(store.get(&note).expect("a note").text, "  \n");
}

#[test]
fn versions_are_numbered_for_good_and_kept_thirty() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let note = save(&store, None, "0").id;
    for n in 1..45 {
        later(&clock, 1000.0);
        save(&store, Some(&note), &n.to_string());
    }
    let versions = store.versions(&note).expect("versions");
    assert_eq!(versions.len(), MAX_VERSIONS);
    assert!(versions.windows(2).all(|w| w[0].n > w[1].n));
    assert_eq!((versions[0].start.as_str(), versions[MAX_VERSIONS - 1].start.as_str()), ("43", "14"));
    assert_eq!(store.version(&note, versions[MAX_VERSIONS - 1].n).expect("a version").text, "14");
    for n in [1, 9999] {
        assert_eq!(store.version(&note, n).expect_err("gone").code(), "no_version");
    }
}

#[test]
fn a_version_has_its_text_format_and_time() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let note = store.save(None, &"я".repeat(500), Format::Plain, Save::default()).expect("saved").id;
    later(&clock, 10.0);
    save(&store, Some(&note), "new");
    let versions = store.versions(&note).expect("versions");
    let [v] = &versions[..] else { panic!("one version: {versions:?}") };
    assert_eq!((v.size, v.start.chars().count(), v.at, v.format), (500, 200, 1_000_010.0, Format::Plain));
}

#[test]
fn a_write_that_missed_another_keeps_what_it_overwrites() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let note = save(&store, None, "начало");
    later(&clock, 5000.0);
    save(&store, Some(&note.id), "правка из первого окна");
    later(&clock, 5.0);
    let other = save(&store, Some(&note.id), "правка из первого окна, ещё");
    later(&clock, 100.0);
    let seen = |rev| Save { seen: Some(rev), ..Save::default() };
    let late = store.save(Some(&note.id), "правка из второго окна", Format::Markdown, seen(note.rev)).expect("saved");
    assert_eq!(late.rev, other.rev + 1);
    assert_eq!(starts(&store, &note.id)[0], "правка из первого окна, ещё");
    let again = store.save(Some(&note.id), "и ещё слово", Format::Markdown, seen(late.rev)).expect("saved");
    assert_eq!((starts(&store, &note.id).len(), again.rev), (2, late.rev + 1));
}

#[test]
fn two_windows_typing_in_turns_do_not_fill_the_versions() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let note = save(&store, None, "x");
    later(&clock, 5000.0);
    let mut seen = [note.rev, note.rev];
    for n in 0..40 {
        later(&clock, 0.4);
        let asked = Save { seen: Some(seen[n % 2]), ..Save::default() };
        seen[n % 2] = store.save(Some(&note.id), &format!("text {n}"), Format::Markdown, asked).expect("saved").rev;
    }
    assert!(starts(&store, &note.id).len() <= 2);
}

#[test]
fn the_same_text_changes_neither_the_revision_nor_the_time() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let note = save(&store, None, "text");
    later(&clock, 99.0);
    let again = save(&store, Some(&note.id), "text");
    assert_eq!((again.rev, again.changed), (note.rev, note.changed));
    assert_eq!(store.rename(&note.id, "name").expect("renamed").changed, note.changed);
}

#[test]
fn a_copy_is_a_note_of_its_own_without_the_versions() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let note = store.save(None, "один", Format::Markdown, titled("Имя")).expect("saved").id;
    later(&clock, 5000.0);
    save(&store, Some(&note), "два");
    let copy = store.duplicate(&note, Some("Имя (копия)")).expect("a copy");
    assert!(copy.id != note && copy.title == "Имя (копия)");
    assert_eq!(store.get(&copy.id).expect("a note").text, "два");
    assert_eq!((starts(&store, &copy.id).len(), starts(&store, &note).len()), (0, 1));
    assert_eq!(store.duplicate(&note, None).expect("a copy").title, "Имя");
    let auto = save(&store, None, "# Auto").id;
    assert!(!store.duplicate(&auto, None).expect("a copy").custom);
}

#[test]
fn a_removed_note_waits_in_the_trash_and_comes_back() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let note = store.save(None, "text", Format::Markdown, titled("Имя")).expect("saved").id;
    later(&clock, 5000.0);
    save(&store, Some(&note), "text two");
    store.remove(&note).expect("removed");
    assert!(store.list(Place::Notes).is_empty());
    assert_eq!(store.get(&note).expect_err("gone").code(), "no_note");
    let trash = store.list(Place::Trash);
    assert_eq!(trash.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(), [note.as_str()]);
    assert!(trash[0].deleted.is_some());
    assert_eq!(store.remove(&note).expect_err("gone").code(), "no_note");
    let back = store.restore(&note).expect("restored");
    assert_eq!(back.title, "Имя");
    assert_eq!((store.get(&note).expect("a note").text.as_str(), starts(&store, &note).len()), ("text two", 1));
    assert!(store.list(Place::Trash).is_empty());
    assert_eq!(store.restore(&note).expect_err("gone").code(), "no_note");
}

#[test]
fn a_note_that_may_only_be_read_is_removed_with_the_date_of_today() {
    let folder = Folder::new();
    let (store, _) = store(&folder);
    let note = save(&store, None, "text").id;
    let path = folder.notes().join(format!("{note}.json"));
    let file = fs::File::options().append(true).open(&path).expect("a file");
    file.set_modified(SystemTime::now() - Duration::from_secs(90 * 86_400)).expect("a time");
    let mut rights = file.metadata().expect("a file").permissions();
    rights.set_readonly(true);
    fs::set_permissions(&path, rights).expect("set");
    store.remove(&note).expect("removed");
    let there = folder.notes().join("trash").join(format!("{note}.json"));
    let age = fs::metadata(&there).expect("in the trash").modified().expect("a time").elapsed().unwrap_or_default();
    assert!(age < Duration::from_secs(3600), "its month in the trash begins now, not {age:?} ago");
    #[expect(clippy::permissions_set_readonly_false, reason = "a file of this test, about to be removed")]
    {
        let mut rights = fs::metadata(&there).expect("a file").permissions();
        rights.set_readonly(false);
        fs::set_permissions(&there, rights).expect("set");
    }
}

#[test]
fn the_trash_is_emptied_of_old_things_on_a_later_save() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let (old, new) = (save(&store, None, "old").id, save(&store, None, "new").id);
    store.remove(&old).expect("removed");
    store.remove(&new).expect("removed");
    for (note, days) in [(&old, 31), (&new, 29)] {
        let file = fs::File::options().append(true).open(folder.notes().join("trash").join(format!("{note}.json")));
        let past = SystemTime::now() - Duration::from_secs(days * 86_400);
        file.expect("a file").set_modified(past).expect("a time");
    }
    *clock.lock().expect("a clock") = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).expect("after 1970").as_secs_f64();
    assert_eq!(store.list(Place::Trash).len(), 2);
    save(&store, None, "something");
    assert_eq!(store.list(Place::Trash).into_iter().map(|n| n.id).collect::<Vec<_>>(), [new]);
    let junk = folder.notes().join("trash").join("aaaaaaaaaaaaaaaa.json");
    fs::write(&junk, "junk").expect("a file");
    assert_eq!(store.list(Place::Trash).len(), 1);
    assert_eq!(store.restore("aaaaaaaaaaaaaaaa").expect_err("damaged").code(), "note_damaged");
}

#[test]
fn the_pictures_of_every_note_version_and_note_in_the_trash_are_named() {
    let folder = Folder::new();
    let (store, clock) = store(&folder);
    let a = save(&store, None, "![](one.png)\n![a](two.jpg){width=50} [x](no space.png) ![](с пробелом.png)").id;
    later(&clock, 5000.0);
    save(&store, Some(&a), "no picture now");
    let b = save(&store, None, "![](three.png)").id;
    store.remove(&b).expect("removed");
    let mut names: Vec<String> = store.pictures().split('\n').map(str::to_owned).collect();
    names.sort();
    assert_eq!(names, ["one.png", "three.png", "two.jpg"]);
}

#[test]
fn many_threads_leave_whole_notes() {
    let folder = Folder::new();
    let (store, _) = store(&folder);
    let note = save(&store, None, "start").id;
    std::thread::scope(|scope| {
        for t in 0..8 {
            let (store, note) = (&store, &note);
            scope.spawn(move || {
                for n in 0..25 {
                    store.save(Some(note), &format!("thread {t} line {n}"), Format::Plain, Save::default()).expect("saved");
                    store.get(note).expect("a whole note");
                }
            });
        }
    });
    assert!(store.get(&note).expect("a note").text.starts_with("thread "));
    assert_eq!(store.list(Place::Notes).len(), 1);
}
