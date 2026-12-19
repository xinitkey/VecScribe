//! Text as Python sees it: what is a space, a figure, a letter.

use unicode_properties::{GeneralCategory, GeneralCategoryGroup, UnicodeGeneralCategory};

/// `str.isspace()` and `\s`: also the separators of files, groups, records and units.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

/// `str.strip()`.
pub(crate) fn strip(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `str.rstrip()`.
pub(crate) fn strip_end(text: &str) -> &str {
    text.trim_end_matches(is_space)
}

/// `re.sub(r"\s+", " ", text)`.
pub(crate) fn single_spaced(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut spaced = false;
    for c in text.chars() {
        let space = is_space(c);
        if !space {
            out.push(c);
        } else if !spaced {
            out.push(' ');
        }
        spaced = space;
    }
    out
}

/// `str.isdecimal()` and `\d`.
pub(crate) fn is_decimal(c: char) -> bool {
    c.is_ascii_digit() || (!c.is_ascii() && c.general_category() == GeneralCategory::DecimalNumber)
}

/// What a figure of any script is worth, as `int()` has it.
pub(crate) fn decimal_value(c: char) -> Option<u8> {
    if let Some(value) = c.to_digit(10) {
        return u8::try_from(value).ok();
    }
    if !is_decimal(c) {
        return None;
    }
    // the figures of a script stand together, from nought to nine
    let before = (1..u32::from(c)).map_while(|back| char::from_u32(u32::from(c) - back)).take_while(|&c| is_decimal(c)).count();
    u8::try_from(before % 10).ok()
}

/// `\w`.
pub(crate) fn is_word(c: char) -> bool {
    c == '_' || matches!(c.general_category_group(), GeneralCategoryGroup::Letter | GeneralCategoryGroup::Number)
}

/// `[^\W\d_]`: a letter, or a number that is no plain figure.
pub(crate) fn is_letter(c: char) -> bool {
    c != '_' && is_word(c) && !is_decimal(c)
}

/// `str.isupper()`: there are capital letters, and no small ones.
pub(crate) fn is_upper(text: &str) -> bool {
    let small = |c: char| c.is_lowercase() || c.general_category() == GeneralCategory::TitlecaseLetter;
    text.chars().any(char::is_uppercase) && !text.chars().any(small)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_separators_are_spaces() {
        let spaces = "\t\n\u{b}\u{c}\r\u{1c}\u{1d}\u{1e}\u{1f} \u{85}\u{a0}\u{1680}\u{2000}\u{200a}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}";
        assert!(spaces.chars().all(is_space));
        assert!(!"\u{200b}\u{feff}\u{180e}a".chars().any(is_space));
        assert_eq!(strip("\u{1f}\u{a0} a b\u{1c}"), "a b");
        assert_eq!(strip_end(" a\u{1e}"), " a");
        assert_eq!(single_spaced("a \u{1f}\n b\u{a0}"), "a b ");
    }

    #[test]
    fn figures_of_every_script_have_their_values() {
        let worth = |text: &str| text.chars().map(decimal_value).collect::<Vec<_>>();
        assert_eq!(worth("09"), [Some(0), Some(9)]);
        assert_eq!(worth("٠٣٩"), [Some(0), Some(3), Some(9)]);
        // five sets stand end to end
        assert_eq!(worth("𝟎𝟗𝟘𝟡𝟿"), [Some(0), Some(9), Some(0), Some(9), Some(9)]);
        assert_eq!(worth("²½Ⅷ一x"), [None; 5]);
    }

    #[test]
    fn marks_are_no_letters() {
        assert!("aжª²½Ⅷ一_7".chars().all(is_word));
        assert!(!"\u{301}\u{900}Ⓐ-".chars().any(is_word));
        assert!(is_letter('²') && !is_letter('7') && !is_letter('_'));
    }

    #[test]
    fn capitals() {
        for text in ["США", "A-1", "Ⅷ"] {
            assert!(is_upper(text), "{text}");
        }
        for text in ["", "12", "США и", "ǅ", "Aǅ", "ªA"] {
            assert!(!is_upper(text), "{text}");
        }
    }
}
