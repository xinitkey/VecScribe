//! What the settings of the system say: the language and the country for the statistics, and the name of the system for a
//! report of a problem.

use std::process::{Command, Stdio};

use crate::update::{hide_window, of_windows};

/// The language and the country of the settings of the system: not where the computer is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Place {
    pub language: Option<String>,
    pub country: Option<String>,
}

impl Place {
    /// Of `ru_RU.UTF-8`, `en-GB`, `zh-Hans-CN`, or `en_US@rg=dezzzz`, as macOS writes another region than the language's.
    fn of_locale(locale: &str) -> Self {
        let locale = locale.trim().trim_matches('"');
        let (name, more) = locale.split_once('@').unwrap_or((locale, ""));
        let name = name.split('.').next().unwrap_or_default();
        let mut parts = name.split(['_', '-']);
        let language = parts
            .next()
            .filter(|l| (2..=3).contains(&l.len()) && l.bytes().all(|b| b.is_ascii_alphabetic()))
            .map(str::to_lowercase);
        let region = more.split(';').find_map(|m| m.strip_prefix("rg=")).and_then(|r| r.get(..2)).and_then(country);
        Self { language, country: region.or_else(|| parts.find_map(country)) }
    }
}

/// Two letters of a country.
fn country(text: &str) -> Option<String> {
    (text.len() == 2 && text.bytes().all(|b| b.is_ascii_alphabetic())).then(|| text.to_uppercase())
}

/// The first value of `reg query KEY /v NAME`: `    Name    REG_SZ    DE`.
fn registry_value(listing: &str) -> Option<&str> {
    let (_, value) = listing.lines().find_map(|l| l.split_once("REG_MULTI_SZ").or_else(|| l.split_once("REG_SZ")))?;
    // several are written with \0 between them
    value.trim().split(r"\0").next().filter(|v| !v.is_empty())
}

/// What a program of the system says; none when it fails.
fn said(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null());
    hide_window(&mut command);
    let out = command.output().ok().filter(|out| out.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn place() -> Place {
    if cfg!(target_os = "macos") {
        let place = said("/usr/bin/defaults", &["read", "-g", "AppleLocale"]).map(|l| Place::of_locale(&l)).unwrap_or_default();
        // the language the system speaks, which need not be that of its dates: `(\n    "ru-RU",\n    "en-DE"\n)`
        let spoken = said("/usr/bin/defaults", &["read", "-g", "AppleLanguages"])
            .and_then(|l| l.split('"').nth(1).and_then(|first| Place::of_locale(first).language));
        return Place { language: spoken.or(place.language), country: place.country };
    }
    if cfg!(windows) {
        let format =
            registry(r"HKCU\Control Panel\International", "LocaleName").map(|l| Place::of_locale(&l)).unwrap_or_default();
        let spoken = registry(r"HKCU\Control Panel\Desktop", "PreferredUILanguages").and_then(|l| Place::of_locale(&l).language);
        let region = registry(r"HKCU\Control Panel\International\Geo", "Name").and_then(|name| country(&name));
        return Place { language: spoken.or(format.language), country: region.or(format.country) };
    }
    let set = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    set("LC_ALL").or_else(|| set("LC_MESSAGES")).or_else(|| set("LANG")).map(|l| Place::of_locale(&l)).unwrap_or_default()
}

/// The value `name` of a `key` of the registry of Windows.
fn registry(key: &str, name: &str) -> Option<String> {
    registry_value(&said(of_windows("reg.exe"), &["query", key, "/v", name])?).map(str::to_owned)
}

/// The system with its version, as "macOS 15.1 (aarch64)".
pub fn name() -> String {
    let named = if cfg!(target_os = "macos") {
        said("/usr/bin/sw_vers", &["-productVersion"]).map(|version| format!("macOS {}", version.trim()))
    } else if cfg!(windows) {
        registry(r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuild")
            .map(|build| format!("Windows, build {build}"))
    } else {
        std::fs::read_to_string("/etc/os-release").ok().and_then(|about| {
            about.lines().find_map(|l| l.strip_prefix("PRETTY_NAME=")).map(|name| name.trim_matches('"').to_owned())
        })
    };
    format!("{} ({})", named.unwrap_or_else(|| std::env::consts::OS.to_owned()), std::env::consts::ARCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_of_the_system_tell_language_and_country() {
        for (locale, language, country) in [
            ("ru_RU\n", "ru", "RU"),
            ("ru_RU.UTF-8", "ru", "RU"),
            ("en-GB", "en", "GB"),
            ("zh-Hans-CN", "zh", "CN"),
            ("en_US@rg=dezzzz", "en", "DE"),
            ("en_US@calendar=gregorian;rg=kzzzzz", "en", "KZ"),
            ("uk", "uk", ""),
            ("C", "", ""),
            ("POSIX", "", ""),
            ("es_419", "es", ""),
            ("", "", ""),
        ] {
            let place = Place::of_locale(locale);
            assert_eq!(
                (place.language.as_deref().unwrap_or(""), place.country.as_deref().unwrap_or("")),
                (language, country),
                "{locale}"
            );
        }
        let listing = "\r\nHKEY_CURRENT_USER\\Control Panel\\International\\Geo\r\n    Name    REG_SZ    DE\r\n\r\n";
        assert_eq!(registry_value(listing), Some("DE"));
        assert_eq!(registry_value("    PreferredUILanguages    REG_MULTI_SZ    ru-RU\\0en-US\r\n"), Some("ru-RU"));
        assert_eq!(registry_value("ERROR"), None);
    }

    #[test]
    fn the_system_names_itself() {
        assert!(name().ends_with(&format!("({})", std::env::consts::ARCH)), "{}", name());
    }
}
