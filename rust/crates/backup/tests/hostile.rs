//! Archives that somebody made to do harm, or that came to harm.

mod common;

use std::fs;

use common::{Home, ID, Member, file_of, note_text, others, zip};
use vecscribe_backup::{BackupError, Calibration, Lang, MAX_FILES, MAX_ONE, Report, Why, look, restore};
use vecscribe_store::Preferences;
use vecscribe_store::notes::{NoteStore, Place};

const ABOUT: (&str, &[u8]) = ("about.json", b"{\"format\": 1}");

fn about() -> Member {
    Member::stored(ABOUT.0, ABOUT.1)
}

/// Restores into an empty folder, which must stay so when it is refused.
fn refused(data: &[u8]) -> Option<BackupError> {
    let (file, home) = (file_of(data), Home::new());
    let looked = look(&file.0, &home, Lang::Ru, Calibration::Replace).err();
    let done = restore(&file.0, &home, Lang::Ru, Calibration::Replace).err();
    assert_eq!(looked, done);
    assert!(done.is_none() || !home.exists(), "nothing is written");
    done
}

fn restored(members: &[Member]) -> (Report, Home) {
    let (file, home) = (file_of(&zip(members)), Home::new());
    (restore(&file.0, &home, Lang::Ru, Calibration::IfMissing).expect("a backup"), home)
}

fn why(report: &Report) -> Vec<(&str, Why)> {
    report.refused.iter().map(|r| (r.name.as_str(), r.why)).collect()
}

#[test]
fn other_files_are_no_backup() {
    for other in [&b""[..], b"PK", b"plain text", &zip(&[Member::stored("word/document.xml", b"<a/>")])] {
        let found = refused(other);
        assert!(matches!(found, Some(BackupError::NotABackup | BackupError::Damaged)), "{found:?}");
    }
    assert_eq!(refused(b"%PDF-1.4"), Some(BackupError::NotABackup));
    assert_eq!(refused(&zip(&[Member::stored("a.txt", b"a")])), Some(BackupError::NotABackup));
    let home = Home::new();
    assert!(matches!(look(&home.join("none.zip"), &home, Lang::Ru, Calibration::IfMissing), Err(BackupError::Io(_))));
    assert!(matches!(look(&std::env::temp_dir(), &home, Lang::Ru, Calibration::IfMissing), Err(BackupError::Io(_))));
}

#[test]
fn a_format_of_a_later_program_is_not_guessed_at() {
    let of = |about: &str| refused(&zip(&[Member::stored("about.json", about.as_bytes())]));
    assert_eq!(of("{\"format\": 2}"), Some(BackupError::Newer));
    for wrong in ["{\"format\": 0}", "{\"format\": \"1\"}", "{}", "[]", "{", ""] {
        assert_eq!(of(wrong), Some(BackupError::Damaged), "{wrong}");
    }
    assert_eq!(of("{\"format\": 1, \"made\": 1e300, \"version\": 5}"), None);
}

#[test]
fn a_name_that_leads_out_of_the_folder_closes_the_archive() {
    for name in [
        "../evil.json",
        "notes/../../evil.json",
        "/tmp/evil.json",
        "C:\\evil.json",
        "c:evil.json",
        "..\\..\\evil.json",
        "\\\\host\\share\\evil.json",
        "notes/..",
    ] {
        let data = zip(&[about(), Member::stored(name, b"{}")]);
        assert!(matches!(refused(&data), Some(BackupError::Unsafe(_))), "{name}");
    }
    let long = format!("../{}\u{7}\n", "a".repeat(5_000));
    let Some(BackupError::Unsafe(shown)) = refused(&zip(&[about(), Member::stored(&long, b"")])) else { panic!("opened") };
    assert!(shown.len() <= 120 && !shown.contains(char::is_control));
}

#[test]
fn names_the_program_does_not_give_are_not_written() {
    let names = ["fonts/con.strokefont", "notes/a.txt", "pictures/run.command", "profile.before.json", "usage.json"];
    let mut members: Vec<Member> = names.iter().map(|name| Member::stored(name, b"x")).collect();
    // folders, and what systems add of their own accord, are passed over
    members.extend(["notes/", "__MACOSX/notes/._a.json", ".DS_Store"].map(|name| Member::stored(name, b"")));
    members.push(about());
    let (report, home) = restored(&members);
    assert_eq!(why(&report), others(&names, Why::Unknown));
    assert!(!home.exists());
}

#[test]
fn a_link_is_written_as_the_words_it_holds() {
    const LINK: u32 = 0o120_777;
    let name = format!("notes/{ID}.json");
    let outside = Home::new();
    outside.write("target", b"mine");
    let to = outside.join("target");
    let link = |name: &str| Member { mode: LINK, ..Member::stored(name, to.to_str().expect("a name").as_bytes()) };
    let (report, home) = restored(&[about(), link("pictures/a.png"), link(&name), link("profile.json")]);
    assert_eq!(why(&report), others(&[&name, "profile.json"], Why::Damaged));
    let picture = home.join("pictures/a.png");
    assert!(picture.symlink_metadata().expect("a file").is_file(), "no link was made");
    assert_eq!(fs::read(&picture).expect("a file"), to.to_str().expect("a name").as_bytes());
}

#[cfg(unix)]
#[test]
fn a_link_that_is_here_is_not_written_through() {
    let (home, outside) = (Home::new(), Home::new());
    outside.write("target", b"mine");
    fs::create_dir_all(home.join("pictures")).expect("a folder");
    std::os::unix::fs::symlink(outside.join("target"), home.join("pictures/a.png")).expect("a link");
    std::os::unix::fs::symlink(outside.join("nowhere"), home.join("pictures/b.png")).expect("a link");
    let file = common::file(&[ABOUT, ("pictures/a.png", b"new"), ("pictures/b.png", b"new")]);
    let done = restore(&file.0, &home, Lang::Ru, Calibration::IfMissing).expect("a backup");
    assert_eq!(done.pictures.different, ["a-2.png", "b-2.png"]);
    assert_eq!(fs::read(outside.join("target")).expect("a file"), b"mine");
    assert!(!outside.join("nowhere").exists());
}

#[test]
fn an_archive_with_a_password_is_refused() {
    let locked = Member { flags: 0x801, ..Member::stored("pictures/a.png", b"abc") };
    assert_eq!(refused(&zip(&[about(), locked])), Some(BackupError::Encrypted));
}

#[test]
fn archives_that_unpack_to_too_much_are_refused() {
    let one = |size: u64, name: &str| Member { size: size as u32, method: 8, ..Member::stored(name, b"abc") };
    let picture = |size| refused(&zip(&[about(), one(size, "pictures/a.png")]));
    assert_eq!(picture(MAX_ONE + 1), Some(BackupError::TooLarge));
    assert_eq!(picture(MAX_ONE), None, "the picture alone is refused");
    assert_eq!(refused(&zip(&[about(), one(65 << 10, "profile.json")])), Some(BackupError::TooLarge));
    assert_eq!(refused(&zip(&[about(), one(65 << 10, "preferences.json")])), Some(BackupError::TooLarge));
    // each within the limit, all together not; also when the program does not know them
    let many: Vec<Member> = (0..70).map(|n| one(MAX_ONE, &format!("pictures/a{n}.png"))).chain([about()]).collect();
    assert_eq!(refused(&zip(&many)), Some(BackupError::TooLarge));
    assert_eq!(refused(&zip(&[about(), one(3 << 30, "movie.bin")])), Some(BackupError::TooLarge));
    // more files than there may be: the directory is not read to its end
    let many: Vec<Member> = (0..=MAX_FILES).map(|n| Member::stored(&format!("a{n}"), b"")).chain([about()]).collect();
    assert_eq!(refused(&zip(&many)), Some(BackupError::TooLarge));
}

#[test]
fn members_that_lie_about_their_length_are_refused() {
    let zeros = miniz_oxide::deflate::compress_to_vec(&vec![b' '; 5_000_000], 6);
    assert!(zeros.len() < 10_000);
    let bomb = Member { method: 8, body: zeros, size: 100, ..Member::stored("pictures/bomb.png", b"") };
    let short = Member { size: 100, ..Member::stored("pictures/short.png", b"abc") };
    let (report, home) = restored(&[about(), bomb, short, Member::stored("pictures/good.png", b"good")]);
    assert_eq!(why(&report), others(&["pictures/bomb.png", "pictures/short.png"], Why::Damaged));
    assert_eq!(home.files().into_keys().collect::<Vec<_>>(), ["pictures/good.png"]);
    // one piece of the archive told to be many members
    let body = vec![b'x'; 10_000];
    let first = Member::stored("pictures/a0.png", &body);
    let over =
        |n: u32| Member { name: format!("pictures/a{n}.png"), body: vec![], packed: Some(10_000), at: Some(0), ..first.clone() };
    let many: Vec<Member> = std::iter::once(first.clone()).chain((1..50).map(over)).chain([about()]).collect();
    assert_eq!(refused(&zip(&many)), Some(BackupError::Damaged));
    // and two of one name, of which programs show one and unpack the other
    assert_eq!(refused(&zip(&[about(), first.clone(), first])), Some(BackupError::Damaged));
}

#[test]
fn one_damaged_file_does_not_take_the_others_with_it() {
    let (good, bad) = (note_text(ID, "Хороший", "a"), note_text("fedcba9876543210", "Плохой", "b"));
    let bad = Member { crc: 1, ..Member::stored("notes/fedcba9876543210.json", bad.as_bytes()) };
    let odd = Member { method: 99, ..Member::stored("fonts/a.strokefont", b"abc") };
    let foreign = Member::stored("notes/trash/00000000000000aa.json", good.as_bytes());
    let good = Member::stored(&format!("notes/{ID}.json"), good.as_bytes());
    let (report, home) = restored(&[bad, odd, good, foreign, about()]);
    let names = ["fonts/a.strokefont", "notes/fedcba9876543210.json", "notes/trash/00000000000000aa.json"];
    assert_eq!(why(&report), others(&names, Why::Damaged));
    assert_eq!(report.notes.new, ["Хороший"]);
    assert_eq!(NoteStore::new(home.join("notes")).list(Place::Notes).len(), 1);
}

#[test]
fn choices_and_calibrations_are_looked_at_first() {
    let agreed = b"{\"terms\": 99, \"stats\": true, \"statsEdition\": 1, \"sheet\": \"a5\"}";
    let odd = b"{\"travel_x\": -5}";
    let (report, home) = restored(&[about(), Member::stored("preferences.json", agreed), Member::stored("profile.json", odd)]);
    assert_eq!(report.preferences, ["sheet"], "nobody agrees to anything by restoring a backup");
    assert_eq!(Preferences::new(&home).get().len(), 1);
    assert_eq!(why(&report), others(&["profile.json"], Why::Damaged));
    let deep = "[".repeat(50_000);
    for wrong in [&b"[1, 2]"[..], b"\xff\xfe", deep.as_bytes()] {
        let names = ["preferences.json", "draft.json", "profile.json"];
        let members: Vec<Member> = names.iter().map(|name| Member::stored(name, wrong)).chain([about()]).collect();
        let (mut report, home) = restored(&members);
        report.refused.sort_by(|a, b| b.name.cmp(&a.name));
        assert_eq!(why(&report), others(&["profile.json", "preferences.json", "draft.json"], Why::Damaged));
        assert!(!home.exists());
    }
}

#[test]
fn a_backup_damaged_anywhere_breaks_nothing() {
    let note = note_text(ID, "", "закон Ома");
    let name = format!("notes/{ID}.json");
    let packed = Member {
        method: 8,
        body: miniz_oxide::deflate::compress_to_vec(note.as_bytes(), 6),
        ..Member::stored(&name, note.as_bytes())
    };
    let whole = zip(&[about(), packed, Member::stored("pictures/a.png", b"abc")]);
    let (file, home) = (file_of(b""), Home::new());
    let mut opened = 0;
    let mut look = |data: &[u8]| {
        fs::write(&file.0, data).expect("written");
        if let Ok(report) = look(&file.0, &home, Lang::Ru, Calibration::IfMissing) {
            opened += 1;
            let kept = report.notes.new.len() + report.pictures.new.len() + report.refused.len();
            assert!(kept <= 2, "{report:?}");
        }
    };
    for at in 0..whole.len() {
        for wrong in [0, 0x2F, 0xFF] {
            let mut data = whole.clone();
            data[at] = wrong;
            look(&data);
        }
        look(&whole[..at]);
        look(&whole[at..]);
    }
    assert!(opened > 0);
    assert!(!home.exists());
}
