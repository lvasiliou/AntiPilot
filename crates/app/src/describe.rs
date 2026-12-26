//! Describing an action in a line, for lists and menus.

use crate::strings::{S, tr};
use antipilot_core::config::{ActionKind, KeyAction, SystemAction};
use antipilot_core::text::{expand_environment, is_blank};

fn file_name(path: &str) -> &str {
    path.rfind(['\\', '/']).map_or(path, |cut| &path[cut + 1..])
}

/// What a system action is called.
pub fn system(action: SystemAction) -> &'static str {
    tr(match action {
        SystemAction::PlayPause => S::SystemPlayPause,
        SystemAction::NextTrack => S::SystemNextTrack,
        SystemAction::PreviousTrack => S::SystemPreviousTrack,
        SystemAction::MuteSound => S::SystemMuteSound,
        SystemAction::MuteMicrophone => S::SystemMuteMicrophone,
        SystemAction::Lock => S::SystemLock,
        SystemAction::Screenshot => S::SystemScreenshot,
        SystemAction::ShowDesktop => S::SystemShowDesktop,
    })
}

/// What an action does, in the fewest words that identify it: its label when it has one.
pub fn action(action: &KeyAction) -> String {
    if !is_blank(&action.label) {
        return action.label.clone();
    }

    match action.kind {
        ActionKind::ShellApp if !is_blank(&action.display_name) => action.display_name.clone(),
        ActionKind::ShellApp if !action.aumid.is_empty() => action.aumid.clone(),
        ActionKind::ShellApp => tr(S::NoApp).to_owned(),
        ActionKind::File if !is_blank(&action.path) => file_name(&action.path).to_owned(),
        ActionKind::Hotkey if !is_blank(&action.hotkey) => action.hotkey.clone(),
        ActionKind::MenuKey => tr(S::MenuKeyShort).to_owned(),
        ActionKind::Palette => tr(S::PaletteShort).to_owned(),
        ActionKind::System => system(action.system).to_owned(),
        _ => tr(S::Nothing).to_owned(),
    }
}

/// What an action acts on, ignoring any label: the second column of the palette list.
pub fn target(action: &KeyAction) -> String {
    match action.kind {
        ActionKind::ShellApp if !action.display_name.is_empty() => action.display_name.clone(),
        ActionKind::ShellApp => action.aumid.clone(),
        ActionKind::File => action.path.clone(),
        ActionKind::Hotkey => action.hotkey.clone(),
        ActionKind::MenuKey => tr(S::MenuKeyShort).to_owned(),
        ActionKind::Palette => tr(S::PaletteShort).to_owned(),
        ActionKind::System => system(action.system).to_owned(),
        ActionKind::None => String::new(),
    }
}

/// True for something a browser or a mail client opens, as opposed to a path on disk.
pub fn is_url(path: &str) -> bool {
    let path = expand_environment(path);
    path.find("://").is_some_and(|colon| colon > 1 && path[..colon].chars().all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter)))
        || path.to_ascii_lowercase().starts_with("mailto:")
}

/// A Segoe Fluent glyph that says what kind of thing an action is, for when it has no icon of
/// its own.
pub fn glyph(action: &KeyAction) -> &'static str {
    match action.kind {
        ActionKind::ShellApp => "\u{ECAA}",
        ActionKind::File if is_url(&action.path) => "\u{E774}",
        ActionKind::File if std::path::Path::new(&expand_environment(&action.path)).is_dir() => "\u{E8B7}",
        ActionKind::File => "\u{E7C3}",
        ActionKind::Palette => "\u{E71D}",
        ActionKind::None => "\u{E711}",
        ActionKind::MenuKey | ActionKind::Hotkey => "\u{E765}",
        ActionKind::System => match action.system {
            SystemAction::PlayPause => "\u{E768}",
            SystemAction::NextTrack => "\u{E893}",
            SystemAction::PreviousTrack => "\u{E892}",
            SystemAction::MuteSound => "\u{E74F}",
            SystemAction::MuteMicrophone => "\u{E720}",
            SystemAction::Lock => "\u{E72E}",
            SystemAction::Screenshot => "\u{E722}",
            SystemAction::ShowDesktop => "\u{E7F4}",
        },
    }
}

#[cfg(test)]
mod tests {
    use super::is_url;

    #[test]
    fn urls_are_told_from_paths() {
        assert!(is_url("https://example.com"));
        assert!(is_url("mailto:someone@example.com"));
        assert!(!is_url("C:\\Tools\\thing.exe"));
        assert!(!is_url("notepad"));
    }
}
