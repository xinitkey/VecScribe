//! The names in a backup: only these are read, and none of them can lead out of the program's folder.

use vecscribe_fonts::EXTENSION;
use vecscribe_store::{MAX_DRAFT, MAX_PREFERENCES};
use vecscribe_text::is_alnum;
use vecscribe_text::picture::{is_drawing, is_photo};

use crate::{MAX_ONE, MAX_SMALL};

pub(crate) const ABOUT: &str = "about.json";
pub(crate) const PREFERENCES: &str = "preferences.json";
pub(crate) const DRAFT: &str = "draft.json";
pub(crate) const MACHINE: &str = "profile.json";
pub(crate) const NOTES: &str = "notes";
pub(crate) const TRASH: &str = "notes/trash";
pub(crate) const PICTURES: &str = "pictures";
pub(crate) const FONTS: &str = "fonts";

/// Letters of a name before its ending, as the library of fonts allows them.
pub(crate) const LONGEST_NAME: usize = 80;

/// What a file of a backup is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Part<'a> {
    About,
    Preferences,
    Draft,
    Machine,
    /// By its id.
    Note(&'a str),
    /// By its id.
    Trash(&'a str),
    /// By the name of its file.
    Picture(&'a str),
    /// By the name of its file.
    Font(&'a str),
}

impl<'a> Part<'a> {
    /// The part of this name; none for what the program does not know.
    pub(crate) fn named(name: &'a str) -> Option<Self> {
        match name {
            ABOUT => return Some(Self::About),
            PREFERENCES => return Some(Self::Preferences),
            DRAFT => return Some(Self::Draft),
            MACHINE => return Some(Self::Machine),
            _ => {}
        }
        let (folder, file) = name.rsplit_once('/')?;
        match folder {
            // the store itself looks at the id
            NOTES => file.strip_suffix(".json").map(Self::Note),
            TRASH => file.strip_suffix(".json").map(Self::Trash),
            PICTURES => is_picture(file).then_some(Self::Picture(file)),
            FONTS => is_font(file).then_some(Self::Font(file)),
            _ => None,
        }
    }

    /// The most bytes it may take.
    pub(crate) fn limit(self) -> u64 {
        match self {
            Self::About | Self::Machine => MAX_SMALL,
            Self::Preferences => MAX_PREFERENCES as u64,
            Self::Draft => MAX_DRAFT as u64,
            Self::Note(_) | Self::Trash(_) | Self::Picture(_) | Self::Font(_) => MAX_ONE,
        }
    }
}

/// Whether the program would keep a picture under this name.
pub(crate) fn is_picture(file: &str) -> bool {
    (is_photo(file) || is_drawing(file)) && file.rsplit_once('.').is_some_and(|(stem, _)| is_plain(stem))
}

/// Whether the program would find a font under this name.
pub(crate) fn is_font(file: &str) -> bool {
    file.strip_suffix(EXTENSION).is_some_and(is_plain)
}

/// Letters, figures, `_` and `-`, as the program names files itself: no folder, no drive, nothing hidden. A few such names
/// are devices on Windows.
fn is_plain(stem: &str) -> bool {
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
    let low = stem.to_lowercase();
    let port = low.strip_prefix("com").or_else(|| low.strip_prefix("lpt")).is_some_and(|n| n.chars().count() == 1);
    let length = stem.chars().count();
    (1..=LONGEST_NAME).contains(&length)
        && stem.chars().all(|c| is_alnum(c) || c.is_alphanumeric() || matches!(c, '_' | '-'))
        && !port
        && !DEVICES.contains(&low.as_str())
}

/// Whether a name leads out of the folder it is unpacked in; the reader has already made `\` to `/`.
pub(crate) fn leads_out(name: &str) -> bool {
    let drive = name.as_bytes().get(1) == Some(&b':');
    name.starts_with('/') || drive || name.split('/').any(|step| step == "..")
}

/// Folders, and what the systems put into archives of their own accord.
pub(crate) fn is_noise(name: &str) -> bool {
    name.ends_with('/') || name.split('/').any(|step| step.starts_with('.') || step == "__MACOSX")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_names_the_program_gives_are_known() {
        assert_eq!(Part::named("notes/0123456789abcdef.json"), Some(Part::Note("0123456789abcdef")));
        assert_eq!(Part::named("notes/trash/0123456789abcdef.json"), Some(Part::Trash("0123456789abcdef")));
        assert_eq!(Part::named("pictures/Фото-1.JPG"), Some(Part::Picture("Фото-1.JPG")));
        assert_eq!(Part::named("fonts/мой_почерк.strokefont"), Some(Part::Font("мой_почерк.strokefont")));
        assert_eq!(Part::named("profile.json"), Some(Part::Machine));
        for wrong in [
            "",
            "usage.json",
            "window.lock",
            "notes/a.txt",
            "notes/trash/more/0123456789abcdef.json",
            "pictures/run.command",
            "pictures/.png",
            "pictures/a b.png",
            "pictures/..png",
            "pictures/a.b.png",
            "pictures/a:b.png",
            "pictures/NUL.png",
            "pictures/com1.png",
            "pictures/sub/a.png",
            "fonts/.strokefont",
            "fonts/a.ttf",
            "fonts/profile.json",
            "Notes/0123456789abcdef.json",
        ] {
            assert_eq!(Part::named(wrong), None, "{wrong}");
        }
        assert_eq!(Part::named(&format!("fonts/{}.strokefont", "a".repeat(81))), None);
    }

    #[test]
    fn names_that_lead_out_are_seen() {
        for name in ["/etc/passwd", "../a", "notes/../../a", "C:/a", "c:a", "notes/..", "//host/a"] {
            assert!(leads_out(name), "{name}");
        }
        for name in ["notes/a.json", "a..b", "...", "pictures/a..png"] {
            assert!(!leads_out(name), "{name}");
        }
        assert!(is_noise("notes/") && is_noise("__MACOSX/notes/._a.json") && is_noise("pictures/.DS_Store"));
        assert!(!is_noise("readme.txt"));
    }
}
