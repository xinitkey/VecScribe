//! Why a photo of the form cannot be read, in words for people.

use std::fmt;

use crate::{Lang, Sheet};

/// A corner of the photo, as a person looks at it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    /// Top left.
    TopLeft,
    /// Top right.
    TopRight,
    /// Bottom right.
    BottomRight,
    /// Bottom left.
    BottomLeft,
}

impl Corner {
    /// Where to look for it.
    fn words(self, lang: Lang) -> &'static str {
        match self {
            Self::TopLeft => lang.of("слева вверху", "at the top left"),
            Self::TopRight => lang.of("справа вверху", "at the top right"),
            Self::BottomRight => lang.of("справа внизу", "at the bottom right"),
            Self::BottomLeft => lang.of("слева внизу", "at the bottom left"),
        }
    }
}

/// The photo cannot be read, or there is not enough for a font.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum HandwritingError {
    /// There is no sheet of the form in the photo, or most of it is hidden.
    NoForm,
    /// One of the four corner squares is not seen; where it should be in the photo.
    MissingMark(Corner),
    /// The corners are there, the row of squares that tells the sheet cannot be read.
    UnknownSheet,
    /// The photo is too dark.
    TooDark,
    /// The photo is blurred.
    Blurred,
    /// The sheet is so small in the photo that its lines are lost.
    TooSmall,
    /// Another sheet was asked for.
    WrongSheet {
        /// The one asked for.
        wanted: Sheet,
        /// The one in the photo.
        found: Sheet,
    },
    /// This sheet has been read already.
    SheetTwice(Sheet),
    /// Too few small letters to know how large the writing is.
    FewLetters,
}

impl HandwritingError {
    /// The name of the refusal.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoForm => "form_none",
            Self::MissingMark(_) => "form_corner",
            Self::UnknownSheet => "form_unknown",
            Self::TooDark => "form_dark",
            Self::Blurred => "form_blurred",
            Self::TooSmall => "form_small",
            Self::WrongSheet { .. } => "form_other",
            Self::SheetTwice(_) => "form_twice",
            Self::FewLetters => "form_few",
        }
    }

    /// What to tell a person: what is wrong and what to do about it.
    #[must_use]
    pub fn message(&self, lang: Lang) -> String {
        let ru = lang == Lang::Ru;
        let of = |ru, en| lang.of(ru, en).to_owned();
        match self {
            Self::NoForm => of(
                "На фото не нашёлся лист формы. Снимите его целиком, чтобы были видны все четыре чёрных квадрата по углам.",
                "There is no sheet of the form in the photo. Take in all of it, with the four black squares in its corners.",
            ),
            Self::MissingMark(corner) => {
                let place = corner.words(lang);
                if ru {
                    format!("Не виден чёрный квадрат в углу листа, {place} на фото. Снимите лист целиком, ничем его не закрывая.")
                } else {
                    format!(
                        "The black square in the corner {place} of the photo is not seen. Take in the whole sheet, uncovered."
                    )
                }
            }
            Self::UnknownSheet => of(
                "Не читается ряд чёрных квадратиков вверху листа. Снимите лист ещё раз так, чтобы его ничто не закрывало.",
                "The row of small black squares at the top cannot be read. Take the photo again with nothing covering it.",
            ),
            Self::TooDark => of(
                "Фото слишком тёмное. Снимите лист у окна или под лампой.",
                "The photo is too dark. Take it near a window or under a lamp.",
            ),
            Self::Blurred => of(
                "Фото размыто. Держите телефон неподвижно и дождитесь, пока он наведёт резкость.",
                "The photo is blurred. Hold the phone still and wait until it has focused.",
            ),
            Self::TooSmall => of(
                "Лист на фото слишком мелкий. Снимите ближе, чтобы он занимал почти весь кадр.",
                "The sheet is too small in the photo. Go closer, so that it nearly fills the picture.",
            ),
            Self::WrongSheet { wanted, found } => {
                let (wanted, found) = (wanted.title(lang), found.title(lang));
                if ru {
                    format!("Это лист «{found}», а нужен «{wanted}».")
                } else {
                    format!("This is the sheet “{found}”; “{wanted}” is needed.")
                }
            }
            Self::SheetTwice(sheet) => {
                let title = sheet.title(lang);
                if ru {
                    format!("Лист «{title}» уже прочитан.")
                } else {
                    format!("The sheet “{title}” has been read already.")
                }
            }
            Self::FewLetters => of(
                "Для шрифта мало маленьких букв. Заполните лист с буквами.",
                "There are too few small letters for a font. Fill in the sheet with the letters.",
            ),
        }
    }
}

impl fmt::Display for HandwritingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message(Lang::En))
    }
}

impl std::error::Error for HandwritingError {}
