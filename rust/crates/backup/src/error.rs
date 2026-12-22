//! Why a backup, or a part of it, is refused, in words for people.

use std::fmt;
use std::io;

/// The language of the words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    /// Russian.
    #[default]
    Ru,
    /// English.
    En,
}

impl Lang {
    fn choose<'a>(self, ru: &'a str, en: &'a str) -> &'a str {
        if self == Self::Ru { ru } else { en }
    }

    /// What is added to the title of a note when another one is here in its place.
    #[must_use]
    pub fn mark(self) -> &'static str {
        self.choose(" (из копии)", " (from the backup)")
    }
}

/// Why nothing was done, or why it was not gone on with.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BackupError {
    /// It is another file.
    NotABackup,
    /// It cannot be read as an archive.
    Damaged,
    /// It asks for a password.
    Encrypted,
    /// Its format is of a later version of the program.
    Newer,
    /// A name in it leads out of the program's folder.
    Unsafe(String),
    /// It is over one of the limits.
    TooLarge,
    /// The disk refused.
    Io(String),
}

impl BackupError {
    /// The name of the refusal.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotABackup => "not_a_backup",
            Self::Damaged => "backup_damaged",
            Self::Encrypted => "backup_encrypted",
            Self::Newer => "backup_newer",
            Self::Unsafe(_) => "backup_unsafe",
            Self::TooLarge => "backup_too_large",
            Self::Io(_) => "backup_disk",
        }
    }

    /// The refusal in words.
    #[must_use]
    pub fn words(&self, lang: Lang) -> String {
        let said = match self {
            Self::NotABackup => lang.choose("Это не резервная копия VecScribe", "This is not a VecScribe backup"),
            Self::Damaged => lang.choose(
                "Резервная копия повреждена: возьмите другую или скопируйте файл ещё раз",
                "The backup is damaged: take another one or copy the file again",
            ),
            Self::Encrypted => {
                lang.choose("Архив закрыт паролем: сохраните его без пароля", "The archive has a password: save it without one")
            }
            Self::Newer => lang.choose(
                "Копию сделала более новая версия VecScribe: обновите программу",
                "A newer version of VecScribe made this backup: update the program",
            ),
            Self::Unsafe(name) => {
                let begin =
                    lang.choose("Архив не открыт: в нём файл с опасным именем", "Not opened: a file in it has an unsafe name");
                return format!("{begin}: {name}");
            }
            Self::TooLarge => lang.choose(
                "Резервная копия слишком большая: в ней может быть не больше 1 ГБ и 20 000 файлов",
                "The backup is too large: it may have at most 1 GB and 20,000 files",
            ),
            Self::Io(why) => {
                let begin = lang.choose("Файл не читается или не пишется", "The file cannot be read or written");
                return format!("{begin}: {why}");
            }
        };
        said.to_owned()
    }
}

impl fmt::Display for BackupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.words(Lang::En))
    }
}

impl std::error::Error for BackupError {}

impl From<io::Error> for BackupError {
    fn from(e: io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

/// A file of a backup that was not restored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refused {
    /// Its name in the backup, or the title of the note.
    pub name: String,
    /// The reason.
    pub why: Why,
}

/// Why one file is refused while the others are restored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// It cannot be read as what it should be.
    Damaged,
    /// It is longer than a note may be.
    TooLong,
    /// There are as many notes here as there may be.
    TooMany,
    /// With it the choices would take more room than they may.
    TooMuch,
    /// The program keeps no file of such a name.
    Unknown,
}

impl Why {
    /// The reason in words.
    #[must_use]
    pub fn words(self, lang: Lang) -> &'static str {
        match self {
            Self::Damaged => lang.choose("файл повреждён", "the file is damaged"),
            Self::TooLong => lang.choose("текст длиннее 2 МБ", "the text is longer than 2 MB"),
            Self::TooMany => {
                lang.choose("конспектов уже 500, больше не поместится", "there are 500 notes already, no more fit in")
            }
            Self::TooMuch => lang.choose("настроек слишком много", "there are too many settings"),
            Self::Unknown => lang.choose("программа не знает такого файла", "the program knows no such file"),
        }
    }
}
