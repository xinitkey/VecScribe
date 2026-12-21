//! What the program keeps between two starts, in the files the Python version keeps it in: the unfinished text in
//! `draft.json`, the choices in `preferences.json`. Values the window does not know yet are kept as they are.

use std::path::Path;
use vecscribe_device::plotter::{LONGEST_REST, USUAL_REST};

use serde_json::{Map, Value};
use vecscribe_store::Preferences;
use vecscribe_text::Format;

use crate::i18n::Lang;
use crate::look::Look;
use crate::units::Units;

/// The text being written.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub text: String,
    pub format: Format,
    /// The saved note it belongs to, if any: kept for the page of the Python version.
    pub note: Value,
}

/// The choices of the window.
#[derive(Debug, Clone, PartialEq)]
pub struct Choices {
    pub font: Option<String>,
    pub sheet: String,
    pub overrides: Map<String, Value>,
    pub style: Map<String, Value>,
    pub from_zero: bool,
    pub lang: Lang,
    /// Light or dark; none: as the system, which is what the page does.
    pub look: Option<Look>,
    /// Millimetres or inches: the window's own too.
    pub units: Units,
    /// A chime and a notice of the system when a sheet is done, as the page's «notify».
    pub notify: bool,
    /// GitHub is asked by itself whether a newer version is out, as the page's «checkUpdates».
    pub check_updates: bool,
    /// The plotter lets its motors go when nobody has used it for so many minutes.
    pub sleep_minutes: u32,
}

/// The minutes till the plotter's sleep that may be chosen.
pub const SLEEP_MINUTES: std::ops::RangeInclusive<u32> = 1..=(LONGEST_REST.as_secs() / 60) as u32;

/// Those minutes as they are typed; none for anything that may not be chosen.
pub fn sleep_minutes(typed: &str) -> Option<u32> {
    typed.trim().parse().ok().filter(|n| SLEEP_MINUTES.contains(n))
}

fn format_named(name: Option<&str>) -> Format {
    if name == Some("plain") { Format::Plain } else { Format::Markdown }
}

pub fn format_name(format: Format) -> &'static str {
    match format {
        Format::Plain => "plain",
        Format::Markdown => "markdown",
    }
}

pub fn draft(home: &Path) -> Draft {
    let kept = Preferences::draft(home).get();
    Draft {
        text: kept.get("text").and_then(Value::as_str).unwrap_or_default().to_owned(),
        format: format_named(kept.get("format").and_then(Value::as_str)),
        note: kept.get("note").cloned().unwrap_or(Value::Null),
    }
}

pub fn choices(home: &Path) -> Choices {
    let kept = Preferences::new(home).get();
    let map = |key: &str| kept.get(key).and_then(Value::as_object).cloned().unwrap_or_default();
    let sheet = kept.get("sheet").and_then(Value::as_str).filter(|s| vecscribe_layout::SheetSpec::NAMES.contains(s));
    Choices {
        font: kept.get("font").and_then(Value::as_str).filter(|f| !f.is_empty()).map(str::to_owned),
        sheet: sheet.unwrap_or("notebook").to_owned(),
        overrides: map("overrides"),
        style: map("style"),
        // as the page: on unless it was turned off
        from_zero: kept.get("fromZero") != Some(&Value::Bool(false)),
        lang: Lang::named(kept.get("lang").and_then(Value::as_str)),
        look: match kept.get("look").and_then(Value::as_str) {
            Some("dark") => Some(Look::Dark),
            Some("light") => Some(Look::Light),
            _ => None,
        },
        units: Units::named(kept.get("units").and_then(Value::as_str)),
        notify: kept.get("notify") == Some(&Value::Bool(true)),
        // as the page: on unless it was turned off
        check_updates: kept.get("checkUpdates") != Some(&Value::Bool(false)),
        sleep_minutes: kept
            .get("sleepMinutes")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| SLEEP_MINUTES.contains(n))
            .unwrap_or((USUAL_REST.as_secs() / 60) as u32),
    }
}

/// Remembers the text.
///
/// # Errors
///
/// What `Preferences::update` refuses, in words.
pub fn keep_draft(home: &Path, draft: &Draft) -> Result<(), String> {
    let mut patch = Map::new();
    patch.insert("text".to_owned(), draft.text.clone().into());
    patch.insert("format".to_owned(), format_name(draft.format).into());
    patch.insert("note".to_owned(), draft.note.clone());
    Preferences::draft(home).update(patch).map(drop).map_err(|e| e.to_string())
}

/// Whether the first-run tour was taken or put aside, as the page remembers it.
pub fn toured(home: &Path) -> bool {
    Preferences::new(home).get().get("tutorial").and_then(Value::as_str) == Some("done")
}

/// The tour is not offered again.
///
/// # Errors
///
/// What `Preferences::update` refuses, in words.
pub fn remember_tour(home: &Path) -> Result<(), String> {
    let mut patch = Map::new();
    patch.insert("tutorial".to_owned(), "done".into());
    Preferences::new(home).update(patch).map(drop).map_err(|e| e.to_string())
}

/// Whether a language was chosen, here or on the page.
pub fn has_lang(home: &Path) -> bool {
    Preferences::new(home).get().get("lang").is_some_and(Value::is_string)
}

/// What the person has agreed to: the edition of the terms, and whether statistics may be sent, if that was asked of them
/// about the edition that is `current`.
pub fn consent(home: &Path, current: u64) -> (u64, Option<bool>) {
    let kept = Preferences::new(home).get();
    let number = |key: &str| kept.get(key).and_then(Value::as_u64).unwrap_or(0);
    (number("terms"), kept.get("stats").and_then(Value::as_bool).filter(|_| number("statsEdition") == current))
}

/// Remembers the edition of the terms that was accepted and, when it was asked, the answer about the statistics with
/// the edition it is about.
///
/// # Errors
///
/// What `Preferences::update` refuses, in words.
pub fn keep_consent(home: &Path, terms: u64, stats: Option<(bool, u64)>) -> Result<(), String> {
    let mut patch = Map::new();
    patch.insert("terms".to_owned(), terms.into());
    if let Some((allowed, edition)) = stats {
        patch.insert("stats".to_owned(), allowed.into());
        patch.insert("statsEdition".to_owned(), edition.into());
    }
    Preferences::new(home).update(patch).map(drop).map_err(|e| e.to_string())
}

/// Remembers the choices beside what else is remembered.
///
/// # Errors
///
/// What `Preferences::update` refuses, in words.
pub fn keep_choices(home: &Path, c: &Choices) -> Result<(), String> {
    let mut patch = Map::new();
    patch.insert("font".to_owned(), c.font.clone().map_or(Value::Null, Value::from));
    patch.insert("sheet".to_owned(), c.sheet.clone().into());
    patch.insert("overrides".to_owned(), Value::Object(c.overrides.clone()));
    patch.insert("style".to_owned(), Value::Object(c.style.clone()));
    patch.insert("fromZero".to_owned(), c.from_zero.into());
    patch.insert("lang".to_owned(), c.lang.code().into());
    let look = match c.look {
        Some(Look::Dark) => "dark",
        Some(Look::Light) => "light",
        None => "system",
    };
    patch.insert("look".to_owned(), look.into());
    patch.insert("units".to_owned(), c.units.code().into());
    patch.insert("notify".to_owned(), c.notify.into());
    patch.insert("checkUpdates".to_owned(), c.check_updates.into());
    patch.insert("sleepMinutes".to_owned(), c.sleep_minutes.into());
    Preferences::new(home).update(patch).map(drop).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plotter_sleeps_after_a_quarter_of_an_hour_unless_up_to_ninety_minutes_were_chosen() {
        let home = std::env::temp_dir().join(format!("vecscribe-kept-sleep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut c = choices(&home);
        assert_eq!(c.sleep_minutes, 15);
        c.sleep_minutes = 90;
        keep_choices(&home, &c).expect("kept");
        assert_eq!(choices(&home).sleep_minutes, 90);
        for wrong in [serde_json::json!(0), serde_json::json!(91), serde_json::json!("never"), serde_json::json!(-5)] {
            let mut patch = Map::new();
            patch.insert("sleepMinutes".to_owned(), wrong);
            Preferences::new(&home).update(patch).expect("written");
            assert_eq!(choices(&home).sleep_minutes, 15);
        }
        assert_eq!((sleep_minutes(" 45 "), sleep_minutes("1"), sleep_minutes("90")), (Some(45), Some(1), Some(90)));
        assert!(["", "0", "91", "1.5", "-3", "ten"].iter().all(|t| sleep_minutes(t).is_none()));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn what_is_kept_comes_back_and_the_rest_stays() {
        let home = std::env::temp_dir().join(format!("vecscribe-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let mut other = Map::new();
        other.insert("tutorial".to_owned(), "done".into());
        Preferences::new(&home).update(other).expect("written");
        let mut c = choices(&home);
        assert_eq!((c.sheet.as_str(), c.from_zero, c.lang), ("notebook", true, Lang::Ru));
        c.sheet = "a5".to_owned();
        c.from_zero = false;
        c.look = Some(Look::Dark);
        c.units = Units::Inches;
        c.notify = true;
        keep_choices(&home, &c).expect("kept");
        assert_eq!(choices(&home), c);
        assert_eq!(Preferences::new(&home).get().get("tutorial"), Some(&Value::from("done")));
        assert!(toured(&home));
        let d = Draft { text: "Ом".to_owned(), format: Format::Plain, note: Value::Null };
        keep_draft(&home, &d).expect("kept");
        assert_eq!(draft(&home), d);
        // what was agreed to stands beside the choices
        assert_eq!(consent(&home, 1), (0, None));
        keep_consent(&home, 1, None).expect("kept");
        assert_eq!(consent(&home, 1), (1, None));
        keep_consent(&home, 1, Some((true, 1))).expect("kept");
        keep_choices(&home, &c).expect("kept");
        assert_eq!((consent(&home, 1), consent(&home, 2)), ((1, Some(true)), (1, None)), "a yes is to one edition only");
        assert!(has_lang(&home) && toured(&home));
        let _ = std::fs::remove_dir_all(&home);
    }
}
