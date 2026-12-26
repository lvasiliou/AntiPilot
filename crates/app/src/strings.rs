//! Every user-visible string, in every shipped language.

use std::sync::OnceLock;
use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
use windows::core::PWSTR;

include!(concat!(env!("OUT_DIR"), "/strings.rs"));

/// The languages offered in the picker, in the order they are offered, each named the way its
/// own speakers write it.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en", "English"),
    ("ru", "Русский"),
    ("es", "Español"),
    ("zh-Hans", "中文(简体)"),
    ("pt-BR", "Português (Brasil)"),
    ("tr", "Türkçe"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("ar", "العربية"),
    ("id", "Indonesia"),
    ("zh-Hant", "中文(繁體)"),
    ("el", "Ελληνικά"),
    ("uk", "Українська"),
    ("ms", "Bahasa Melayu"),
    ("th", "ไทย"),
    ("vi", "Tiếng Việt"),
    ("de", "Deutsch"),
    ("he", "עברית"),
    ("fr", "Français"),
];

/// The shipped languages written right to left, whose windows are mirrored.
const RIGHT_TO_LEFT_LANGUAGES: [&str; 2] = ["ar", "he"];

static ACTIVE: OnceLock<&'static [&'static str]> = OnceLock::new();
static RIGHT_TO_LEFT: OnceLock<bool> = OnceLock::new();

fn table(tag: &str) -> Option<&'static [&'static str]> {
    TABLES.iter().find(|(candidate, _)| candidate.eq_ignore_ascii_case(tag)).map(|(_, table)| *table)
}

/// The shipped language closest to a Windows language tag such as `pt-PT` or `zh-TW`.
pub fn closest(tag: &str) -> Option<&'static str> {
    let exact = |wanted: &str| TABLES.iter().map(|(candidate, _)| *candidate).find(|candidate| candidate.eq_ignore_ascii_case(wanted));
    if let Some(found) = exact(tag) {
        return Some(found);
    }

    // Chinese is two written languages that Windows names by region as often as by script.
    let lower = tag.to_ascii_lowercase();
    if lower == "zh" || lower.starts_with("zh-") {
        let traditional = ["hant", "tw", "hk", "mo"].iter().any(|part| lower.split('-').any(|piece| piece == *part));
        return exact(if traditional { "zh-Hant" } else { "zh-Hans" });
    }

    let primary = lower.split('-').next().unwrap_or_default();
    TABLES.iter().map(|(candidate, _)| *candidate).find(|candidate| {
        candidate.split('-').next().is_some_and(|candidate_primary| candidate_primary.eq_ignore_ascii_case(primary))
    })
}

/// The user's Windows display languages, most preferred first.
fn windows_languages() -> Vec<String> {
    let (mut count, mut length) = (0u32, 0u32);
    unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length).is_err() || length == 0 {
            return Vec::new();
        }

        let mut buffer = vec![0u16; length as usize];
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, Some(PWSTR(buffer.as_mut_ptr())), &mut length).is_err() {
            return Vec::new();
        }

        buffer.split(|unit| *unit == 0).filter(|tag| !tag.is_empty()).map(String::from_utf16_lossy).collect()
    }
}

/// Picks the language for this process: the one pinned in settings, or else the first Windows
/// display language there is a translation for, or else English. Called once, before any window.
pub fn select(pinned: &str) {
    let chosen = closest(pinned).filter(|_| !pinned.trim().is_empty()).or_else(|| windows_languages().iter().find_map(|tag| closest(tag)));
    let _ = ACTIVE.set(chosen.and_then(table).unwrap_or(TABLES[0].1));
    let _ = RIGHT_TO_LEFT.set(chosen.is_some_and(|tag| RIGHT_TO_LEFT_LANGUAGES.iter().any(|written| tag.eq_ignore_ascii_case(written))));
}

/// True when the language in use is written right to left, and windows should be mirrored.
pub fn is_right_to_left() -> bool {
    RIGHT_TO_LEFT.get().copied().unwrap_or(false)
}

/// The text of a string in the language in use.
pub fn tr(key: S) -> &'static str {
    ACTIVE.get().copied().unwrap_or(TABLES[0].1)[key as usize]
}

/// The text of a string with its `{0}` placeholder filled in.
pub fn tr_with(key: S, value: impl std::fmt::Display) -> String {
    tr(key).replace("{0}", &value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_language_is_shipped_and_complete() {
        let english = TABLES[0].1;
        for (tag, _) in LANGUAGES {
            let table = table(tag).unwrap_or_else(|| panic!("{tag} is offered but has no table"));
            assert_eq!(english.len(), table.len(), "{tag}");
        }

        assert_eq!(LANGUAGES.len(), TABLES.len(), "a translation file exists that the picker does not offer");
    }

    #[test]
    fn every_translation_actually_translates() {
        // A language that silently resolves to English is how a missing file goes unnoticed.
        let english = TABLES[0].1;
        for (tag, table) in &TABLES[1..] {
            assert_ne!(english[S::Save as usize], table[S::Save as usize], "{tag}");
            let same = english.iter().zip(table.iter()).filter(|(left, right)| left == right).count();
            assert!(same * 4 < english.len(), "{tag}: {same} of {} strings are still English", english.len());
        }
    }

    #[test]
    fn placeholders_survive_translation() {
        let english = TABLES[0].1;
        for (tag, table) in TABLES {
            for (index, text) in english.iter().enumerate() {
                assert_eq!(text.contains("{0}"), table[index].contains("{0}"), "{tag}: string {index}");
            }
        }
    }

    #[test]
    fn windows_tags_map_to_the_nearest_shipped_language() {
        for (tag, expected) in [
            ("el-GR", Some("el")),
            ("pt-PT", Some("pt-BR")),
            ("pt-BR", Some("pt-BR")),
            ("zh-CN", Some("zh-Hans")),
            ("zh-TW", Some("zh-Hant")),
            ("zh-Hant-HK", Some("zh-Hant")),
            ("en-GB", Some("en")),
            ("fr-CA", Some("fr")),
            ("de-AT", Some("de")),
            ("he-IL", Some("he")),
            ("ms-MY", Some("ms")),
            ("nl-NL", None),
        ] {
            assert_eq!(expected, closest(tag), "{tag}");
        }
    }
}
