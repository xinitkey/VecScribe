//! The texts of the window in Russian or English, as the page of the Python version has them.

use crate::strings::STRINGS;
use crate::wording::WORDING;

/// The language of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Lang {
    #[default]
    Ru,
    En,
}

impl Lang {
    /// From `preferences.json`.
    pub fn named(name: Option<&str>) -> Self {
        if name == Some("en") { Self::En } else { Self::Ru }
    }

    /// For a person whose system speaks this language, as the page chooses by the browser's.
    pub fn of_system(language: Option<&str>) -> Self {
        if matches!(language, Some("ru" | "uk" | "be" | "kk")) { Self::Ru } else { Self::En }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Ru => "ru",
            Self::En => "en",
        }
    }

    /// The text of a key: the window's own wording if it has one, else the page's; the key itself when there is
    /// none, as the page does.
    pub fn t(self, key: &str) -> String {
        let ru = self == Self::Ru;
        look_up(WORDING, key, ru).or_else(|| look_up(STRINGS, key, ru)).unwrap_or(key).to_owned()
    }

    /// The text of a key with `{name}` filled in.
    pub fn tf(self, key: &str, values: &[(&str, String)]) -> String {
        fill(self.t(key), values)
    }

    /// A text of the window that the page has not: Russian, English.
    pub fn own(self, ru: &'static str, en: &'static str) -> &'static str {
        if self == Self::Ru { ru } else { en }
    }
}

/// A text with `{name}` filled in.
pub fn fill(mut text: String, values: &[(&str, String)]) -> String {
    for (name, value) in values {
        text = text.replace(&format!("{{{name}}}"), value);
    }
    text
}

/// A text of a table sorted by key.
fn look_up(table: &'static [(&'static str, &'static str, &'static str)], key: &str, ru: bool) -> Option<&'static str> {
    let i = table.binary_search_by(|(k, _, _)| (*k).cmp(key)).ok()?;
    Some(if ru { table[i].1 } else { table[i].2 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_found_and_filled() {
        assert_eq!(Lang::Ru.t("font"), "Шрифт");
        assert_eq!(Lang::En.tf("sheetOf", &[("i", "2".into()), ("n", "3".into())]), "Sheet 2 of 3");
        assert_eq!(Lang::En.t("no such key"), "no such key");
        assert!(STRINGS.windows(2).all(|w| w[0].0 < w[1].0), "sorted for the search");
        assert!(WORDING.windows(2).all(|w| w[0].0 < w[1].0), "sorted for the search");
        let page = |key: &str| STRINGS.iter().any(|(k, _, _)| *k == key);
        assert!(WORDING.iter().all(|(k, _, _)| page(k)), "the window rewords only what the page says");
        assert_eq!(Lang::Ru.t("step"), "Шаг, {u}", "the window's own wording first");
        assert_eq!(Lang::En.t("s.letter"), "Letter (8.5 × 11″), blank");
    }
}
