//! Checking that an action still points at something, before it is saved.
//!
//! Advisory, not a veto: a target can be a removable drive or an app about to be reinstalled,
//! and refusing the save outright would be wrong in both cases.

use crate::strings::{S, tr};
use crate::{apps, describe};
use antipilot_core::config::{ActionKind, AppConfig, KeyAction};
use antipilot_core::hotkey::Hotkey;
use antipilot_core::text::{expand_environment, is_blank, is_path_rooted};
use std::path::Path;

/// A bare command such as `notepad` or `winget` is resolved against PATH at launch, so it is
/// checked the same way rather than called missing.
fn resolves_on_path(command: &str) -> bool {
    if is_path_rooted(command) || command.contains('\\') {
        return false;
    }

    let extensions = std::env::var("PATHEXT").unwrap_or_else(|_| ".EXE;.CMD;.BAT".to_owned());
    let Some(search) = std::env::var_os("PATH") else { return false };
    std::env::split_paths(&search).any(|directory| {
        directory.join(command).is_file()
            || extensions.split(';').map(str::trim).filter(|extension| !extension.is_empty()).any(|extension| {
                directory.join(format!("{command}{extension}")).is_file()
            })
    })
}

/// True for `https:`, `ms-settings:`, `shell:` and the like: a scheme of two or more letters,
/// which is what tells a link from a drive letter.
fn is_link(target: &str) -> bool {
    target.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() >= 2
            && !scheme.eq_ignore_ascii_case("file")
            && scheme.chars().next().is_some_and(|first| first.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

fn file_target_exists(path: &str) -> bool {
    let expanded = expand_environment(path);
    let expanded = expanded.trim();

    // A link has no file to look for, and the shell is the only thing that can say whether it
    // resolves. Take it on trust.
    !expanded.is_empty() && (is_link(expanded) || Path::new(expanded).exists() || resolves_on_path(expanded))
}

/// What is wrong with an action, or nothing. "Nothing" is a choice, not an oversight, so it is
/// the one kind that never complains.
pub fn action(action: &KeyAction) -> Option<&'static str> {
    match action.kind {
        ActionKind::ShellApp if is_blank(&action.aumid) => Some(tr(S::NoAppChosen)),
        ActionKind::ShellApp if !apps::exists(&action.aumid) => Some(tr(S::TargetMissingApp)),
        ActionKind::File if !file_target_exists(&action.path) => Some(tr(S::TargetMissingFile)),
        ActionKind::Hotkey if Hotkey::parse(&action.hotkey).is_none() => Some(tr(S::HotkeyInvalid)),
        _ => None,
    }
}

/// Every problem in a config, each prefixed with where it is.
pub fn config(config: &AppConfig) -> Vec<String> {
    let mut checks: Vec<(String, &KeyAction)> = vec![(tr(S::TabSinglePress).to_owned(), &config.tap)];
    if config.double_tap_enabled {
        checks.push((tr(S::TabDoublePress).to_owned(), &config.double_tap));
    }

    if config.long_press_enabled {
        checks.push((tr(S::TabLongPress).to_owned(), &config.long_press));
    }

    for rule in &config.app_rules {
        let place = if rule.process_name.is_empty() { tr(S::TabPerApp).to_owned() } else { rule.process_name.clone() };
        checks.push((place, &rule.action));
    }

    checks.extend(config.palette.iter().map(|entry| (describe::action(entry), entry)));
    checks.into_iter().filter_map(|(place, checked)| action(checked).map(|problem| format!("{place}: {problem}"))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str) -> KeyAction {
        KeyAction { path: path.to_owned(), ..KeyAction::of(ActionKind::File) }
    }

    #[test]
    fn nothing_and_the_menu_key_never_complain() {
        assert_eq!(None, action(&KeyAction::default()));
        assert_eq!(None, action(&KeyAction::of(ActionKind::MenuKey)));
        assert_eq!(None, action(&KeyAction::of(ActionKind::Palette)));
    }

    #[test]
    fn a_file_target_is_found_the_way_the_shell_finds_it() {
        assert_eq!(None, action(&file(r"%SystemRoot%\System32\notepad.exe")));
        assert_eq!(None, action(&file("notepad")));
        assert_eq!(None, action(&file("https://example.com")));
        assert_eq!(None, action(&file("ms-settings:keyboard")));
        assert!(action(&file(r"C:\no\such\thing.exe")).is_some());
        assert!(action(&file("no-such-command-anywhere")).is_some());
        assert!(action(&file("   ")).is_some());
    }

    #[test]
    fn a_drive_letter_is_not_a_link() {
        assert!(!is_link(r"C:\Windows"));
        assert!(!is_link("file:///C:/x"));
        assert!(is_link("shell:Downloads"));
    }

    #[test]
    fn an_unsendable_shortcut_and_an_unchosen_app_are_reported() {
        assert!(action(&KeyAction { hotkey: "Ctrl".to_owned(), ..KeyAction::of(ActionKind::Hotkey) }).is_some());
        assert!(action(&KeyAction::of(ActionKind::ShellApp)).is_some());
    }

    #[test]
    fn the_double_press_action_is_only_checked_when_it_is_on() {
        let mut settings = AppConfig { double_tap: KeyAction::of(ActionKind::ShellApp), ..AppConfig::default() };
        assert!(config(&settings).is_empty());
        settings.double_tap_enabled = true;
        assert_eq!(1, config(&settings).len());
    }
}
