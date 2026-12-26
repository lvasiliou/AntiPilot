//! How often each thing the palette offers has been run, so that the palette can put what is
//! used most where it is reached first.
//!
//! A file of its own beside the settings, because it is not a setting: it changes on every use,
//! nobody edits it, and losing it costs nothing but the order.

use crate::config::{ActionKind, KeyAction};
use crate::{log, paths};
use std::collections::HashMap;
use std::path::PathBuf;

/// Counts by [`key`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage(HashMap<String, u32>);

fn path() -> PathBuf {
    paths::config_directory().join("palette-usage.json")
}

/// What identifies an action here: what it does, not what it is called, so that renaming an
/// entry keeps its count.
pub fn key(action: &KeyAction) -> String {
    let what = match action.kind {
        ActionKind::ShellApp => action.aumid.to_lowercase(),
        ActionKind::File => format!("{} {}", action.path.trim(), action.arguments.trim()).trim().to_lowercase(),
        ActionKind::Hotkey => action.hotkey.to_lowercase(),
        ActionKind::System => action.system.name().to_lowercase(),
        ActionKind::None | ActionKind::MenuKey | ActionKind::Palette => String::new(),
    };

    format!("{}|{what}", action.kind.name())
}

impl Usage {
    /// What has been counted so far; nothing, when nothing has or the file cannot be read.
    pub fn load() -> Self {
        let counts = std::fs::read(path()).ok().and_then(|bytes| serde_json::from_slice::<HashMap<String, u32>>(&bytes).ok());
        Self(counts.unwrap_or_default())
    }

    /// A count made up of the given ones, for when there is no file to read it from.
    pub fn counting<'a>(counts: impl IntoIterator<Item = (&'a KeyAction, u32)>) -> Self {
        Self(counts.into_iter().map(|(action, count)| (key(action), count)).collect())
    }

    pub fn count(&self, action: &KeyAction) -> u32 {
        self.0.get(&key(action)).copied().unwrap_or(0)
    }

    fn add(&mut self, action: &KeyAction) {
        let count = self.0.entry(key(action)).or_insert(0);
        *count = count.saturating_add(1);
    }

    /// `actions` with the most used first. Equally used ones keep the order they came in.
    pub fn most_used_first(&self, mut actions: Vec<KeyAction>) -> Vec<KeyAction> {
        actions.sort_by_key(|action| std::cmp::Reverse(self.count(action)));
        actions
    }
}

/// Counts one more use of `action`.
pub fn record(action: &KeyAction) {
    let mut usage = Usage::load();
    usage.add(action);

    let written = serde_json::to_vec(&usage.0).map_err(|error| error.to_string()).and_then(|json| {
        std::fs::create_dir_all(paths::config_directory()).and_then(|()| std::fs::write(path(), json)).map_err(|error| error.to_string())
    });
    if let Err(error) = written {
        log::write(format!("Could not record what the palette ran: {error}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, label: &str) -> KeyAction {
        KeyAction { path: path.to_owned(), label: label.to_owned(), ..KeyAction::of(ActionKind::File) }
    }

    #[test]
    fn a_renamed_entry_keeps_its_count() {
        assert_eq!(key(&file("C:\\Tools\\a.exe", "One")), key(&file("c:\\tools\\A.exe ", "Two")));
        assert_ne!(key(&file("a.exe", "")), key(&file("b.exe", "")));
        assert_ne!(key(&KeyAction::of(ActionKind::MenuKey)), key(&KeyAction::of(ActionKind::Palette)));
    }

    #[test]
    fn the_most_used_come_first_and_ties_stay_put() {
        let (a, b, c) = (file("a", ""), file("b", ""), file("c", ""));
        let mut usage = Usage::default();
        usage.add(&c);
        usage.add(&c);
        usage.add(&b);
        usage.add(&b);

        assert_eq!(usage.most_used_first(vec![a.clone(), b.clone(), c.clone()]), [b.clone(), c.clone(), a.clone()]);
        assert_eq!(Usage::default().most_used_first(vec![a.clone(), b.clone()]), [a, b]);
    }
}
