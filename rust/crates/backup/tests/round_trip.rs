//! What a person made goes into a backup and comes back, into an empty folder and into one that is in use.

mod common;

use std::fs;
use std::path::Path;

use common::{Home, ID, archive, note_text, others};
use serde_json::{Value, json};
use vecscribe_backup::{Calibration, Draft, Lang, Machine, Report, Tally, Why, look, restore, write};
use vecscribe_fonts::FontLibrary;
use vecscribe_machine::profile::ProfileStore;
use vecscribe_store::Preferences;
use vecscribe_store::notes::{Format, MAX_NOTES, NoteStore, Place, Save, default_title};

const PNG: &[u8] = b"\x89PNG one";

fn preferences(home: &Path, values: Value) {
    Preferences::new(home).update(values.as_object().cloned().expect("an object")).expect("kept");
}

fn draft(home: &Path, values: Value) {
    Preferences::draft(home).update(values.as_object().cloned().expect("an object")).expect("kept");
}

fn notes(home: &Path) -> NoteStore {
    NoteStore::new(home.join("notes"))
}

/// A folder as the program leaves it after some use. Gives the id of the note that is open.
fn used(home: &Home) -> String {
    let store = notes(home);
    let save = |text: &str, id: Option<&str>| {
        let asked = Save { snapshot: true, ..Save::default() };
        store.save(id, text, Format::Markdown, asked).expect("saved").id
    };
    let open = save("# Закон Ома\n\n![схема](Схема-1.png){width=60}", None);
    save("# Закон Ома\n\nдополнено ![схема](Схема-1.png)", Some(&open));
    let gone = save("выброшенный", None);
    store.remove(&gone).expect("removed");
    // as the Python version writes them, with a field that is not known here
    home.write(&format!("notes/{ID}.json"), note_text(ID, "", "Из Питона").as_bytes());
    home.write("pictures/Схема-1.png", PNG);
    home.write("pictures/plan.svg", b"<svg/>");
    home.write("fonts/мой-почерк.strokefont", &common::font("Мой почерк"));
    preferences(home, json!({"font": "мой-почерк", "sheet": "a5", "terms": 2, "stats": true, "statsEdition": 1}));
    draft(home, json!({"text": "черновик ![](plan.svg)", "format": "markdown", "note": open}));
    ProfileStore::new(home.join("profile.json")).update(&json!({"travel_x": 150.0})).expect("written");
    // what is not to be in a backup
    for other in ["usage.json", "crash.json", "window.lock", "window.json", "unfinished.json", "unfinished.count"] {
        home.write(other, b"{\"secret\": 1}");
    }
    home.write("lib/libpdfium.dylib", b"secret");
    home.write("profile.damaged.json", b"secret");
    home.write("notes/0000000000000000.part", b"secret");
    home.write("pictures/half.png.part", b"secret");
    home.write("pictures/.DS_Store", b"secret");
    open
}

fn see(file: &Path, home: &Path) -> Report {
    look(file, home, Lang::Ru, Calibration::IfMissing).expect("a backup")
}

fn put_back(file: &Path, home: &Path) -> Report {
    let told = see(file, home);
    let done = restore(file, home, Lang::Ru, Calibration::IfMissing).expect("a backup");
    assert_eq!(told, done, "what is told beforehand is what is done");
    done
}

#[test]
fn all_that_was_made_comes_back_into_an_empty_folder() {
    let (old, new) = (Home::new(), Home::new());
    let open = used(&old);
    let file = old.join("Копия.zip");
    let written = write(&old, &file).expect("written");
    assert_eq!((written.notes, written.trash, written.pictures, written.fonts, written.machine), (2, 1, 2, 1, true));
    assert_eq!((written.left_out.as_slice(), written.size), (&[][..], fs::metadata(&file).expect("a file").len()));

    let bytes = fs::read(&file).expect("a file");
    let (names, unpacked) = archive(&bytes);
    assert_eq!(names.len(), 10, "{names:?}");
    let all = String::from_utf8_lossy(&unpacked);
    assert!(!["secret", "terms", "stats"].iter().any(|word| all.contains(word)), "only what a person made");

    let told = see(&file, &new);
    assert!(!new.exists(), "looking changes nothing");
    assert!(told.made > 1_700_000_000 && !told.version.is_empty());
    let done = put_back(&file, &new);
    assert_eq!((done.notes.new.len(), done.trash.new.len(), done.pictures.new.len(), done.fonts.new.len()), (2, 1, 2, 1));
    assert_eq!((done.machine, done.draft, done.refused, done.stopped), (Machine::New, Draft::New, vec![], None));
    assert_eq!((done.settings, done.preferences.join(" ")), (true, "font sheet".to_owned()));
    for (name, data) in new.files() {
        if name != "preferences.json" {
            assert_eq!(fs::read(old.join(&name)).expect("a file"), data, "{name}");
        }
    }
    assert_eq!(new.files().len(), 9);
    // it is used as before
    assert_eq!(notes(&new).list(Place::Notes), notes(&old).list(Place::Notes));
    assert_eq!(notes(&new).versions(&open).expect("a note").len(), 2);
    assert_eq!(notes(&new).list(Place::Trash).len(), 1);
    assert_eq!(FontLibrary::new(new.join("fonts")).get("мой-почерк").expect("a font").name, "Мой почерк");
    assert_eq!(ProfileStore::new(new.join("profile.json")).get().expect("a profile").travel_x, 150.0);

    // once more adds nothing
    let before = new.files();
    let again = put_back(&file, &new);
    let same = |n: usize| Tally { same: n, ..Tally::default() };
    assert_eq!((again.notes, again.trash, again.pictures, again.fonts), (same(2), same(1), same(2), same(1)));
    assert_eq!((again.machine, again.draft, again.settings, again.preferences.len()), (Machine::Same, Draft::Same, true, 0));
    assert_eq!(new.files(), before);
}

#[test]
fn a_folder_in_use_loses_nothing() {
    let (old, new) = (Home::new(), Home::new());
    let open = used(&old);
    let file = old.join("backup.zip");
    // the same note, written on here since; another one thrown away here; one that is only here
    new.write(&format!("notes/{open}.json"), note_text(&open, "Моё", "другое ![](Схема-1.png)").as_bytes());
    new.write(&format!("notes/trash/{ID}.json"), note_text(ID, "", "Из Питона").as_bytes());
    new.write("notes/00000000000000aa.json", note_text("00000000000000aa", "", "только здесь").as_bytes());
    new.write("pictures/Схема-1.png", b"\x89PNG two");
    new.write("pictures/plan.svg", b"<svg/>");
    new.write("fonts/мой-почерк.strokefont", &common::font("Другой почерк"));
    preferences(&new, json!({"sheet": "a4"}));
    draft(&new, json!({"text": "пишу здесь", "format": "plain", "note": null}));
    ProfileStore::new(new.join("profile.json")).update(&json!({"travel_x": 90.0})).expect("written");
    write(&old, &file).expect("written");
    let before = new.files();

    let done = put_back(&file, &new);
    let after = new.files();
    for (name, data) in &before {
        if name != "preferences.json" {
            assert_eq!(after.get(name), Some(data), "{name} is as it was");
        }
    }
    assert_eq!(done.notes, Tally { different: vec!["Закон Ома (из копии)".to_owned()], ..Tally::default() });
    assert_eq!(done.thrown_away, ["Из Питона"]);
    assert_eq!(done.trash.new, ["выброшенный"]);
    assert_eq!((done.pictures.different, done.pictures.same), (vec!["Схема-1-2.png".to_owned()], 1));
    assert_eq!(done.fonts.different, ["мой-почерк-2.strokefont"]);
    assert_eq!(done.machine, Machine::Kept);
    assert_eq!(done.preferences, ["font"]);
    assert_eq!(Preferences::new(&new).get().get("font"), Some(&json!("мой-почерк-2")), "the font as it is called here");
    assert_eq!(Preferences::new(&new).get().get("sheet"), Some(&json!("a4")));
    // the note that came shows its own picture, not the one of that name here
    let store = notes(&new);
    let list = store.list(Place::Notes);
    let came = list.iter().find(|n| n.title == "Закон Ома (из копии)").expect("a note");
    assert_ne!(came.id, open);
    assert_eq!(store.get(&came.id).expect("a note").text, "# Закон Ома\n\nдополнено ![схема](Схема-1-2.png)");
    assert!(store.versions(&came.id).expect("a note").iter().all(|v| v.start.contains("Схема-1-2.png")));
    // the text that was being written there is a note here
    assert_eq!(done.draft, Draft::Note("черновик (из копии)".to_owned()));
    assert!(list.iter().any(|n| n.title == "черновик (из копии)" && n.custom));
    assert_eq!(list.len(), 4);

    let again = put_back(&file, &new);
    assert_eq!((again.notes.same, again.pictures.same, again.fonts.same, again.draft), (1, 2, 1, Draft::Same));
    assert_eq!(new.files(), after, "twice adds nothing");
    assert_eq!(default_title("черновик ![](plan.svg)"), "черновик");
}

#[test]
fn a_calibration_is_replaced_only_when_asked_and_the_old_one_is_kept() {
    let (old, new) = (Home::new(), Home::new());
    ProfileStore::new(old.join("profile.json")).update(&json!({"travel_x": 150.0})).expect("written");
    let file = old.join("backup.zip");
    write(&old, &file).expect("written");
    ProfileStore::new(new.join("profile.json")).update(&json!({"travel_x": 90.0})).expect("written");
    let mine = fs::read(new.join("profile.json")).expect("a file");
    assert_eq!(put_back(&file, &new).machine, Machine::Kept);
    assert_eq!(fs::read(new.join("profile.json")).expect("a file"), mine);
    let replaced = Machine::Replaced("profile.before.json".to_owned());
    assert_eq!(look(&file, &new, Lang::Ru, Calibration::Replace).expect("a backup").machine, replaced);
    assert_eq!(fs::read(new.join("profile.json")).expect("a file"), mine);
    assert_eq!(restore(&file, &new, Lang::Ru, Calibration::Replace).expect("a backup").machine, replaced);
    assert_eq!(ProfileStore::new(new.join("profile.json")).get().expect("a profile").travel_x, 150.0);
    assert_eq!(fs::read(new.join("profile.before.json")).expect("a file"), mine);
    assert_eq!(restore(&file, &new, Lang::Ru, Calibration::Replace).expect("a backup").machine, Machine::Same);
    // a second one is not written over the first
    fs::write(new.join("profile.json"), b"damaged").expect("written");
    assert_eq!(put_back(&file, &new).machine, Machine::Kept, "a damaged one may still be mended by hand");
    let done = restore(&file, &new, Lang::Ru, Calibration::Replace).expect("a backup");
    assert_eq!(done.machine, Machine::Replaced("profile.before-2.json".to_owned()));
    assert_eq!(fs::read(new.join("profile.before.json")).expect("a file"), mine);
}

#[test]
fn an_older_backup_without_some_parts_is_restored() {
    let home = Home::new();
    let about = json!({"format": 1}).to_string();
    let name = format!("notes/{ID}.json");
    let file = common::file(&[("about.json", about.as_bytes()), (&name, note_text(ID, "Старый", "a").as_bytes())]);
    let done = put_back(&file.0, &home);
    assert_eq!((done.made, done.version.as_str(), done.notes.new.as_slice()), (0, "", &["Старый".to_owned()][..]));
    assert_eq!((done.draft, done.machine, done.settings, done.refused), (Draft::None, Machine::None, false, vec![]));
    assert_eq!(home.files().len(), 1);
    // and one of nothing at all
    let (old, new) = (Home::new(), Home::new());
    fs::create_dir_all(&old.0).expect("a folder");
    let file = old.join("backup.zip");
    assert_eq!(write(&old, &file).expect("written").notes, 0);
    assert_eq!(put_back(&file, &new).notes, Tally::default());
    assert!(!new.exists());
}

#[test]
fn damaged_files_are_named_and_the_others_are_kept() {
    let (old, new) = (Home::new(), Home::new());
    used(&old);
    old.write("notes/00000000000000bb.json", b"{\"id\": ");
    old.write("fonts/broken.strokefont", b"{}");
    old.write("pictures/my photo.png", PNG);
    fs::write(old.join("profile.json"), b"{\"pen\": {").expect("written");
    let file = old.join("backup.zip");
    let written = write(&old, &file).expect("written");
    assert_eq!(
        written.left_out,
        ["notes/00000000000000bb.json", "pictures/my photo.png", "fonts/broken.strokefont", "profile.json"]
    );
    assert_eq!((written.notes, written.machine), (2, false));
    let done = put_back(&file, &new);
    assert_eq!((done.notes.new.len(), done.machine, done.refused), (2, Machine::None, vec![]));
}

#[test]
fn notes_that_do_not_fit_in_are_named() {
    let (old, new) = (Home::new(), Home::new());
    let text = |n: usize| note_text(&format!("{n:016x}"), &format!("n{n}"), "a");
    for n in 0..MAX_NOTES - 1 {
        new.write(&format!("notes/{n:016x}.json"), text(n).as_bytes());
    }
    for n in 1000..1003 {
        old.write(&format!("notes/{n:016x}.json"), text(n).as_bytes());
    }
    old.write(&format!("notes/trash/{:016x}.json", 2000), text(2000).as_bytes());
    let file = old.join("backup.zip");
    write(&old, &file).expect("written");
    let done = put_back(&file, &new);
    assert_eq!((done.notes.new.as_slice(), done.trash.new.as_slice()), (&["n1000".to_owned()][..], &["n2000".to_owned()][..]));
    assert_eq!(
        done.refused.iter().map(|r| (r.name.as_str(), r.why)).collect::<Vec<_>>(),
        others(&["n1001", "n1002"], Why::TooMany)
    );
    assert_eq!((notes(&new).list(Place::Notes).len(), done.stopped), (MAX_NOTES, None));
}

#[test]
fn a_draft_is_never_tied_to_a_note_that_is_another_one_here() {
    let (old, new) = (Home::new(), Home::new());
    old.write(&format!("notes/{ID}.json"), note_text(ID, "", "там").as_bytes());
    draft(&old, json!({"text": "там, дальше", "format": "plain", "note": ID}));
    let file = old.join("backup.zip");
    write(&old, &file).expect("written");
    new.write(&format!("notes/{ID}.json"), note_text(ID, "", "здесь").as_bytes());
    draft(&new, json!({"text": " \n", "format": "plain", "note": ID}));
    assert_eq!(put_back(&file, &new).draft, Draft::New);
    let kept = Preferences::draft(&new).get();
    let note = kept.get("note").and_then(Value::as_str).expect("a note");
    assert_ne!(note, ID);
    assert_eq!(notes(&new).get(note).expect("a note").text, "там");
    assert_eq!(kept.get("text"), Some(&json!("там, дальше")));
}

#[test]
fn a_restore_that_is_stopped_leaves_whole_files() {
    let (old, new) = (Home::new(), Home::new());
    used(&old);
    let file = old.join("backup.zip");
    write(&old, &file).expect("written");
    // the notes cannot be written: there is a file where their folder should be
    new.write("notes", b"in the way");
    let done = restore(&file, &new, Lang::En, Calibration::IfMissing).expect("a backup");
    assert!(matches!(done.stopped, Some(vecscribe_backup::BackupError::Io(_))), "{:?}", done.stopped);
    assert_eq!((done.fonts.new.len(), done.pictures.new.len(), done.notes.new.len()), (1, 2, 0));
    for (name, data) in new.files() {
        assert!(name == "notes" || fs::read(old.join(&name)).expect("a file") == data, "{name}");
    }
    fs::remove_file(new.join("notes")).expect("removed");
    let done = put_back(&file, &new);
    assert_eq!((done.fonts.same, done.pictures.same, done.notes.new.len(), done.stopped), (1, 2, 2, None));
}
