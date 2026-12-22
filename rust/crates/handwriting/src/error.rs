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
    /// There is no frame on a squared sheet, or not all of it is in the photo.
    NoFrame,
    /// There is a frame, but no filled square in its top left corner.
    NoFilledSquare,
    /// The frame has too few squares, across and down.
    SmallFrame {
        /// Those it has.
        found: (usize, usize),
        /// Those it should have.
        needed: (usize, usize),
    },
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
            Self::NoFrame => "frame_none",
            Self::NoFilledSquare => "frame_square",
            Self::SmallFrame { .. } => "frame_small",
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
            Self::NoFrame => of(
                "На фото не нашлась рамка. Обведите её по линейке тёмной ручкой и снимите лист поближе, но так, чтобы были видны все четыре угла рамки.",
                "The frame is not found in the photo. Draw it along a ruler with a dark pen, go closer and take in all four of its corners.",
            ),
            Self::NoFilledSquare => of(
                "Рамка есть, но в её левом верхнем углу нет закрашенной клетки. По ней программа понимает, какой это лист: одна клетка — русские буквы, две — цифры и знаки, три — латинские.",
                "There is a frame, but no filled square in its top left corner. It tells which sheet this is: one square for Russian letters, two for digits and signs, three for Latin letters.",
            ),
            Self::SmallFrame { found: (across, down), needed: (wide, high) } => {
                if ru {
                    format!(
                        "В рамке вышло {across} клеток в ширину и {down} в высоту, а нужно {wide} и {high}. Пересчитайте клетки и обведите рамку заново."
                    )
                } else {
                    format!(
                        "The frame is {across} squares wide and {down} high; it should be {wide} by {high}. Count the squares again and draw a new frame."
                    )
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
