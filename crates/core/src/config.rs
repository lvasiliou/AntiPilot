//! The settings file and what it says a press should do.

use crate::hotkey::Hotkey;
use crate::text::{ends_with_ignore_case, eq_ignore_case, is_blank};
use crate::{log, paths};
use serde_json::{Map, Value, json};
use std::path::Path;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActionKind {
    /// Do nothing at all.
    #[default]
    None,

    /// Launch an entry from the Start menu / Apps folder (Store apps included), by AUMID.
    ShellApp,

    /// Launch an arbitrary file, shortcut, folder or URL through the shell.
    File,

    /// Behave like the old Menu / context-menu key (`VK_APPS`).
    MenuKey,

    /// Synthesise any keyboard chord into whatever has focus.
    Hotkey,

    /// Show the quick-launch palette.
    Palette,

    /// One of the things Windows does itself: see [`SystemAction`].
    System,
}

impl ActionKind {
    pub const ALL: [Self; 7] = [Self::None, Self::ShellApp, Self::File, Self::MenuKey, Self::Hotkey, Self::Palette, Self::System];

    /// The name a kind is written under in the config, which is also how the log refers to it.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::ShellApp => "ShellApp",
            Self::File => "File",
            Self::MenuKey => "MenuKey",
            Self::Hotkey => "Hotkey",
            Self::Palette => "Palette",
            Self::System => "System",
        }
    }
}

/// Which system action a [`ActionKind::System`] action is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SystemAction {
    #[default]
    PlayPause,
    NextTrack,
    PreviousTrack,
    MuteSound,
    MuteMicrophone,
    Lock,
    Screenshot,
    ShowDesktop,
}

impl SystemAction {
    pub const ALL: [Self; 8] =
        [Self::PlayPause, Self::NextTrack, Self::PreviousTrack, Self::MuteSound, Self::MuteMicrophone, Self::Lock, Self::Screenshot, Self::ShowDesktop];

    pub fn name(self) -> &'static str {
        match self {
            Self::PlayPause => "PlayPause",
            Self::NextTrack => "NextTrack",
            Self::PreviousTrack => "PreviousTrack",
            Self::MuteSound => "MuteSound",
            Self::MuteMicrophone => "MuteMicrophone",
            Self::Lock => "Lock",
            Self::Screenshot => "Screenshot",
            Self::ShowDesktop => "ShowDesktop",
        }
    }
}

/// Which theme the app's windows and its tray menu use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    /// Whatever Windows is set to, following it when it changes.
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    pub fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

/// What to do when the target of a launch action already has a window open.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LaunchBehaviour {
    /// Hand the target to the shell every time, however many copies that leaves running.
    #[default]
    Always,

    /// Bring an existing window to the front instead of starting a second copy.
    FocusIfRunning,

    /// Focus it, or minimise it when it is already the foreground window.
    Toggle,
}

impl LaunchBehaviour {
    pub const ALL: [Self; 3] = [Self::Always, Self::FocusIfRunning, Self::Toggle];

    pub fn name(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::FocusIfRunning => "FocusIfRunning",
            Self::Toggle => "Toggle",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeyAction {
    pub kind: ActionKind,

    /// Parsing name of the Apps-folder item; an AUMID for packaged apps.
    pub aumid: String,
    pub display_name: String,
    pub path: String,
    pub arguments: String,
    pub working_directory: String,

    /// Only consulted for `File`: start it with no window, as one would a script.
    pub hidden: bool,

    /// Only consulted for `File`: start it elevated. Windows asks for consent each time.
    pub elevated: bool,

    /// A chord in the form [`Hotkey`] round-trips, e.g. `Ctrl+Shift+Escape`.
    pub hotkey: String,

    /// Only consulted for `System`.
    pub system: SystemAction,

    /// Only consulted for `ShellApp` and `File`.
    pub behaviour: LaunchBehaviour,
    pub label: String,
}

impl KeyAction {
    pub fn of(kind: ActionKind) -> Self {
        Self { kind, ..Self::default() }
    }

    /// True when the action will actually do something. "Nothing" is not configured; see
    /// [`AppConfig::outcome_for`].
    pub fn is_configured(&self) -> bool {
        match self.kind {
            ActionKind::None => false,
            ActionKind::ShellApp => !is_blank(&self.aumid),
            ActionKind::File => !is_blank(&self.path),
            ActionKind::Hotkey => Hotkey::parse(&self.hotkey).is_some(),
            ActionKind::MenuKey | ActionKind::Palette | ActionKind::System => true,
        }
    }
}

/// One "while this app is in front, do that instead" override.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppRule {
    /// Process executable name, with or without the extension. Matched case-insensitively.
    pub process_name: String,
    pub action: KeyAction,
}

impl AppRule {
    /// Strips the extension so `chrome` and `chrome.exe` are the same rule.
    pub fn normalise(value: &str) -> &str {
        let trimmed = value.trim();
        if ends_with_ignore_case(trimmed, ".exe") { &trimmed[..trimmed.len() - 4] } else { trimmed }
    }

    pub fn is_usable(&self) -> bool {
        !is_blank(&self.process_name) && self.action.is_configured()
    }

    /// True when this rule is the one to apply to the process in front. Empty means nothing is.
    pub fn matches(&self, foreground_process: &str) -> bool {
        !is_blank(&self.process_name)
            && !is_blank(foreground_process)
            && eq_ignore_case(Self::normalise(&self.process_name), Self::normalise(foreground_process))
    }
}

/// What a press of the key should actually do, once the configuration has had its say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyPressOutcome {
    /// Nothing has ever been set up, so show the user where to set it up.
    OpenSettings,

    /// The user chose "Nothing". Honour that and stay out of the way.
    DoNothing,

    /// Carry out the configured action.
    RunAction,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppConfig {
    pub tap: KeyAction,
    pub double_tap: KeyAction,
    pub double_tap_enabled: bool,
    pub double_tap_window_ms: u32,
    pub long_press: KeyAction,
    pub long_press_enabled: bool,
    pub long_press_ms: u32,
    pub app_rules: Vec<AppRule>,
    pub palette: Vec<KeyAction>,

    /// Show the palette's entries most used first, rather than in the order they were put in.
    pub palette_most_used_first: bool,
    pub tray_intro_shown: bool,

    /// A language tag to pin the UI to, or empty to follow Windows.
    pub language: String,
    pub theme: Theme,

    /// True when these settings came from a file the user has actually saved. This is what
    /// separates "never set up" from "set up as Nothing", which [`ActionKind::None`] alone
    /// cannot. The existence of the file is the signal, so nothing is stored for it.
    pub has_been_saved: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            tap: KeyAction::default(),
            double_tap: KeyAction::default(),
            double_tap_enabled: false,
            double_tap_window_ms: Self::DEFAULT_DOUBLE_TAP_WINDOW_MS,
            long_press: KeyAction::default(),
            long_press_enabled: false,
            long_press_ms: Self::DEFAULT_LONG_PRESS_MS,
            app_rules: Vec::new(),
            palette: Vec::new(),
            palette_most_used_first: false,
            tray_intro_shown: false,
            language: String::new(),
            theme: Theme::System,
            has_been_saved: false,
        }
    }
}

// ---- reading ---------------------------------------------------------------

/// Reads the members of one object strictly: names are case-sensitive, unknown ones are ignored,
/// null means "not set", and a value of the wrong type refuses the whole document rather than
/// quietly becoming a default. A corrupt file is then a clear "not ours", not a wrong answer.
struct Reader<'a>(&'a Map<String, Value>);

impl<'a> Reader<'a> {
    fn member(&self, key: &str) -> Option<&'a Value> {
        self.0.get(key).filter(|value| !value.is_null())
    }

    fn string(&self, key: &str, out: &mut String) -> Result<(), String> {
        if let Some(value) = self.member(key) {
            *out = value.as_str().ok_or_else(|| format!("'{key}' should be a string"))?.to_owned();
        }

        Ok(())
    }

    fn boolean(&self, key: &str, out: &mut bool) -> Result<(), String> {
        if let Some(value) = self.member(key) {
            *out = value.as_bool().ok_or_else(|| format!("'{key}' should be true or false"))?;
        }

        Ok(())
    }

    fn whole_number(&self, key: &str) -> Result<Option<i64>, String> {
        let Some(value) = self.member(key) else { return Ok(None) };
        value
            .as_i64()
            .or_else(|| value.as_f64().filter(|number| number.fract() == 0.0).map(|number| number as i64))
            .map(Some)
            .ok_or_else(|| format!("'{key}' should be a whole number"))
    }

    /// An enum written as its name. Read back by name without regard to case, and as a bare
    /// index too, which is what earlier versions of the app accepted.
    fn named<T: Copy>(&self, key: &str, all: &[T], name: fn(T) -> &'static str, out: &mut T) -> Result<(), String> {
        let Some(value) = self.member(key) else { return Ok(()) };
        let found = match value {
            Value::Number(number) => number.as_u64().and_then(|index| all.get(index as usize)),
            Value::String(text) => all.iter().find(|candidate| eq_ignore_case(name(**candidate), text)),
            _ => return Err(format!("'{key}' should be a name")),
        };

        *out = *found.ok_or_else(|| format!("{value} is not a value '{key}' can take"))?;
        Ok(())
    }

    fn list(&self, key: &str) -> Result<&'a [Value], String> {
        match self.member(key) {
            None => Ok(&[]),
            Some(value) => value.as_array().map(Vec::as_slice).ok_or_else(|| format!("'{key}' should be a list")),
        }
    }

    fn object(&self, key: &str) -> Result<Option<&'a Value>, String> {
        match self.member(key) {
            Some(value) if !value.is_object() => Err(format!("'{key}' should be an object")),
            other => Ok(other),
        }
    }
}

fn read_action(value: &Value) -> Result<KeyAction, String> {
    let reader = Reader(value.as_object().ok_or("an action should be an object")?);
    let mut action = KeyAction::default();
    reader.named("Kind", &ActionKind::ALL, ActionKind::name, &mut action.kind)?;
    reader.string("Aumid", &mut action.aumid)?;
    reader.string("DisplayName", &mut action.display_name)?;
    reader.string("Path", &mut action.path)?;
    reader.string("Arguments", &mut action.arguments)?;
    reader.string("WorkingDirectory", &mut action.working_directory)?;
    reader.boolean("Hidden", &mut action.hidden)?;
    reader.boolean("Elevated", &mut action.elevated)?;
    reader.string("Hotkey", &mut action.hotkey)?;
    reader.named("System", &SystemAction::ALL, SystemAction::name, &mut action.system)?;
    reader.named("Behaviour", &LaunchBehaviour::ALL, LaunchBehaviour::name, &mut action.behaviour)?;
    reader.string("Label", &mut action.label)?;
    Ok(action)
}

fn read_rule(value: &Value) -> Result<AppRule, String> {
    let reader = Reader(value.as_object().ok_or("a rule should be an object")?);
    let mut rule = AppRule::default();
    reader.string("ProcessName", &mut rule.process_name)?;
    if let Some(action) = reader.object("Action")? {
        rule.action = read_action(action)?;
    }

    Ok(rule)
}

// ---- writing ---------------------------------------------------------------

/// A string member the way an unset one has always been written: null, not "".
fn string_or_null(value: &str) -> Value {
    if value.is_empty() { Value::Null } else { Value::String(value.to_owned()) }
}

fn write_action(action: &KeyAction) -> Value {
    json!({
        "Kind": action.kind.name(),
        "Aumid": string_or_null(&action.aumid),
        "DisplayName": string_or_null(&action.display_name),
        "Path": string_or_null(&action.path),
        "Arguments": string_or_null(&action.arguments),
        "WorkingDirectory": string_or_null(&action.working_directory),
        "Hidden": action.hidden,
        "Elevated": action.elevated,
        "Hotkey": string_or_null(&action.hotkey),
        "System": action.system.name(),
        "Behaviour": action.behaviour.name(),
        "Label": string_or_null(&action.label),
    })
}

impl AppConfig {
    pub const CURRENT_SCHEMA: u32 = 2;

    /// Below this a second press cannot be hit reliably; above it every press feels broken.
    pub const MIN_DOUBLE_TAP_WINDOW_MS: u32 = 200;
    pub const MAX_DOUBLE_TAP_WINDOW_MS: u32 = 1000;
    pub const DEFAULT_DOUBLE_TAP_WINDOW_MS: u32 = 350;

    /// Below this an unhurried ordinary press counts as long; above it holding feels like waiting.
    pub const MIN_LONG_PRESS_MS: u32 = 300;
    pub const MAX_LONG_PRESS_MS: u32 = 1500;
    pub const DEFAULT_LONG_PRESS_MS: u32 = 500;

    /// The file on disk, or a fresh unsaved config when there is none or it cannot be read.
    pub fn load() -> Self {
        Self::load_from(&paths::config_path()).unwrap_or_default()
    }

    /// Reads a config file. Nothing when it is missing, unreadable or not one of ours.
    pub fn load_from(path: &Path) -> Option<Self> {
        let content = std::fs::read(path).ok()?;
        match Self::from_json(&content) {
            Ok(config) => Some(config),
            Err(error) => {
                log::write(format!("Failed to read config from '{}': {error}", path.display()));
                None
            }
        }
    }

    /// Reads config text. Marked as saved, since text only ever comes from a file.
    pub fn from_json(utf8: &[u8]) -> Result<Self, String> {
        let utf8 = utf8.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(utf8);
        let document: Value = serde_json::from_slice(utf8).map_err(|error| error.to_string())?;
        let reader = Reader(document.as_object().ok_or("the document is not an object")?);

        let mut config = Self::default();
        reader.boolean("DoubleTapEnabled", &mut config.double_tap_enabled)?;
        reader.boolean("LongPressEnabled", &mut config.long_press_enabled)?;
        reader.boolean("PaletteMostUsedFirst", &mut config.palette_most_used_first)?;
        reader.boolean("TrayIntroShown", &mut config.tray_intro_shown)?;
        reader.string("Language", &mut config.language)?;
        reader.named("Theme", &Theme::ALL, Theme::name, &mut config.theme)?;
        reader.whole_number("Schema")?;

        // Clamped rather than refused: a hand-edited window of 5 ms would make the key look broken.
        if let Some(window) = reader.whole_number("DoubleTapWindowMs")? {
            let (low, high) = (Self::MIN_DOUBLE_TAP_WINDOW_MS, Self::MAX_DOUBLE_TAP_WINDOW_MS);
            config.double_tap_window_ms = window.clamp(i64::from(low), i64::from(high)) as u32;
        }

        if let Some(held) = reader.whole_number("LongPressMs")? {
            config.long_press_ms = held.clamp(i64::from(Self::MIN_LONG_PRESS_MS), i64::from(Self::MAX_LONG_PRESS_MS)) as u32;
        }

        if let Some(long_press) = reader.object("LongPress")? {
            config.long_press = read_action(long_press)?;
        }

        if let Some(tap) = reader.object("Tap")? {
            config.tap = read_action(tap)?;
        }

        if let Some(double_tap) = reader.object("DoubleTap")? {
            config.double_tap = read_action(double_tap)?;
        }

        // A null entry has nothing in it to keep, so it is dropped rather than refused.
        for item in reader.list("AppRules")?.iter().filter(|item| !item.is_null()) {
            config.app_rules.push(read_rule(item)?);
        }

        for item in reader.list("Palette")?.iter().filter(|item| !item.is_null()) {
            config.palette.push(read_action(item)?);
        }

        config.has_been_saved = true;
        Ok(config)
    }

    /// The config as the text that is saved: two-space indent, unset strings as null.
    pub fn to_json(&self) -> String {
        let rules: Vec<Value> = self
            .app_rules
            .iter()
            .map(|rule| json!({ "ProcessName": string_or_null(&rule.process_name), "Action": write_action(&rule.action) }))
            .collect();

        let root = json!({
            "Schema": Self::CURRENT_SCHEMA,
            "Tap": write_action(&self.tap),
            "DoubleTap": write_action(&self.double_tap),
            "DoubleTapEnabled": self.double_tap_enabled,
            "DoubleTapWindowMs": self.double_tap_window_ms,
            "LongPress": write_action(&self.long_press),
            "LongPressEnabled": self.long_press_enabled,
            "LongPressMs": self.long_press_ms,
            "AppRules": rules,
            "Palette": self.palette.iter().map(write_action).collect::<Vec<_>>(),
            "PaletteMostUsedFirst": self.palette_most_used_first,
            "TrayIntroShown": self.tray_intro_shown,
            "Theme": self.theme.name(),
            "Language": string_or_null(&self.language),
        });

        serde_json::to_string_pretty(&root).unwrap_or_default()
    }

    /// Writes the file through a temporary next to it and a rename, so a crash mid-write leaves
    /// the previous file rather than half of a new one.
    pub fn save_to(&mut self, path: &Path) -> std::io::Result<()> {
        if let Some(directory) = path.parent() {
            std::fs::create_dir_all(directory)?;
        }

        let mut temporary = path.as_os_str().to_owned();
        temporary.push(".tmp");
        std::fs::write(&temporary, self.to_json())?;
        if let Err(error) = std::fs::rename(&temporary, path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(error);
        }

        self.has_been_saved = true;
        Ok(())
    }

    pub fn save(&mut self) -> std::io::Result<()> {
        self.save_to(&paths::config_path())
    }

    /// The action a press should run, once foreground-app rules have had their say.
    pub fn resolve_tap(&self, foreground_process: &str) -> &KeyAction {
        match self.app_rules.iter().find(|rule| rule.is_usable() && rule.matches(foreground_process)) {
            Some(rule) => {
                log::write(format!("App rule for '{}' matched.", rule.process_name));
                &rule.action
            }
            None => &self.tap,
        }
    }

    /// Decides what a press should do. Issue #1 was this decision being made from
    /// [`KeyAction::is_configured`] alone, which cannot tell a chosen "Nothing" from a fresh install.
    pub fn outcome_for(&self, action: &KeyAction) -> KeyPressOutcome {
        if !self.has_been_saved {
            return KeyPressOutcome::OpenSettings;
        }

        if action.kind == ActionKind::None {
            return KeyPressOutcome::DoNothing;
        }

        // A kind was chosen but its target never was: "launch an app" with no app. The user meant
        // something, so send them back to finish it.
        if action.is_configured() { KeyPressOutcome::RunAction } else { KeyPressOutcome::OpenSettings }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- rules ---------------------------------------------------------------

    fn rule(process: &str, action: KeyAction) -> AppRule {
        AppRule { process_name: process.to_owned(), action }
    }

    fn hotkey_rule(process: &str, hotkey: &str) -> AppRule {
        rule(process, KeyAction { hotkey: hotkey.to_owned(), ..KeyAction::of(ActionKind::Hotkey) })
    }

    fn menu_key_config(app_rules: Vec<AppRule>) -> AppConfig {
        AppConfig { tap: KeyAction::of(ActionKind::MenuKey), app_rules, ..AppConfig::default() }
    }

    #[test]
    fn matches_regardless_of_how_the_name_was_typed() {
        for (rule_name, foreground, expected) in [
            ("chrome", "chrome", true),
            ("chrome.exe", "chrome", true),
            ("chrome", "chrome.exe", true),
            ("CHROME.EXE", "chrome", true),
            ("  chrome  ", "chrome", true),
            ("chrome", "firefox", false),
            ("chrome", "", false),
        ] {
            assert_eq!(expected, rule(rule_name, KeyAction::default()).matches(foreground), "{rule_name} / {foreground}");
        }
    }

    #[test]
    fn an_empty_rule_matches_nothing() {
        assert!(!AppRule::default().matches("chrome"));
        assert!(!rule("   ", KeyAction::default()).matches("chrome"));
    }

    #[test]
    fn is_usable_needs_both_halves() {
        assert!(!rule("chrome", KeyAction::default()).is_usable());
        assert!(!rule("", KeyAction::of(ActionKind::MenuKey)).is_usable());
        assert!(rule("chrome", KeyAction::of(ActionKind::MenuKey)).is_usable());
    }

    #[test]
    fn resolve_tap_prefers_the_first_matching_rule() {
        let config = menu_key_config(vec![hotkey_rule("code", "Ctrl+P"), hotkey_rule("code", "Ctrl+B")]);
        assert_eq!("Ctrl+P", config.resolve_tap("code").hotkey);
    }

    #[test]
    fn resolve_tap_falls_through_to_the_single_press_action() {
        let config = menu_key_config(vec![hotkey_rule("code", "Ctrl+P")]);
        assert_eq!(ActionKind::MenuKey, config.resolve_tap("notepad").kind);
        assert_eq!(ActionKind::MenuKey, config.resolve_tap("").kind);
    }

    #[test]
    fn an_unusable_rule_is_skipped_rather_than_applied() {
        // A rule pointing at nothing must not shadow the single-press action, or the key would go
        // dead in that one app with no explanation. This is also why "Nothing" cannot count as
        // configured: it would make exactly such a rule usable.
        let config = menu_key_config(vec![rule("code", KeyAction::default())]);
        assert!(!config.app_rules[0].is_usable());
        assert_eq!(ActionKind::MenuKey, config.resolve_tap("code").kind);
    }

    // ---- what a press means ----------------------------------------------------

    /// A saved config with the given tap action, in the shape the settings window writes.
    fn saved(tap_body: &str) -> AppConfig {
        let text = format!(
            "{{\r\n  \"Schema\": 2,\r\n  \"Tap\": {tap_body},\r\n  \"DoubleTap\": {{ \"Kind\": \"None\", \"Aumid\": null, \
             \"DisplayName\": null, \"Path\": null, \"Arguments\": null, \"WorkingDirectory\": null, \"Hotkey\": null, \
             \"Behaviour\": \"Always\", \"Label\": null }},\r\n  \"DoubleTapEnabled\": false,\r\n  \"DoubleTapWindowMs\": 350,\r\n  \
             \"AppRules\": [],\r\n  \"Palette\": [],\r\n  \"TrayIntroShown\": false,\r\n  \"Language\": null\r\n}}\r\n"
        );

        AppConfig::from_json(text.as_bytes()).expect("a saved config reads back")
    }

    #[test]
    fn a_fresh_install_opens_settings() {
        // No file on disk: the user has never been to the settings window, and a key that appears
        // to do nothing on a brand new install is how people conclude the app is broken.
        let config = AppConfig::default();
        assert!(!config.has_been_saved);
        assert_eq!(KeyPressOutcome::OpenSettings, config.outcome_for(&config.tap));
    }

    #[test]
    fn choosing_nothing_does_nothing() {
        // Issue #1: this used to open the settings window on every single press.
        let config = saved(r#"{ "Kind": "None" }"#);
        assert!(config.has_been_saved);
        assert_eq!(KeyPressOutcome::DoNothing, config.outcome_for(&config.tap));
    }

    #[test]
    fn a_configured_action_runs() {
        for kind in ["MenuKey", "Palette"] {
            let config = saved(&format!(r#"{{ "Kind": "{kind}" }}"#));
            assert_eq!(KeyPressOutcome::RunAction, config.outcome_for(&config.tap), "{kind}");
        }
    }

    #[test]
    fn a_kind_chosen_without_a_target_goes_back_to_settings() {
        // "Launch an app" with no app picked. The user meant something and did not finish.
        let config = saved(r#"{ "Kind": "ShellApp" }"#);
        assert_eq!(KeyPressOutcome::OpenSettings, config.outcome_for(&config.tap));
    }

    // ---- the file ---------------------------------------------------------------

    #[test]
    fn reads_what_earlier_versions_wrote() {
        let json = concat!(
            "{\r\n",
            "  \"Schema\": 2,\r\n",
            "  \"Tap\": { \"Kind\": \"File\", \"Aumid\": null, \"DisplayName\": null, \"Path\": \"C:\\\\Tools\\\\note pad.exe\", ",
            "\"Arguments\": \"--new \\\"Untitled\\\"\", \"WorkingDirectory\": null, \"Hotkey\": null, \"Behaviour\": \"Toggle\", \"Label\": null },\r\n",
            "  \"DoubleTap\": { \"Kind\": \"Hotkey\", \"Hotkey\": \"Ctrl+Shift+Escape\", \"Behaviour\": \"Always\" },\r\n",
            "  \"DoubleTapEnabled\": true,\r\n",
            "  \"DoubleTapWindowMs\": 420,\r\n",
            "  \"AppRules\": [ { \"ProcessName\": \"chrome\", \"Action\": { \"Kind\": \"MenuKey\" } } ],\r\n",
            "  \"Palette\": [ { \"Kind\": \"File\", \"Path\": \"calc.exe\", \"Label\": \"Calculator \\u2014 \\ud83e\\uddee\" } ],\r\n",
            "  \"TrayIntroShown\": true,\r\n",
            "  \"Language\": \"el\"\r\n",
            "}\r\n"
        );

        let config = AppConfig::from_json(json.as_bytes()).unwrap();
        assert_eq!(ActionKind::File, config.tap.kind);
        assert_eq!(r"C:\Tools\note pad.exe", config.tap.path);
        assert_eq!(r#"--new "Untitled""#, config.tap.arguments);
        assert_eq!(LaunchBehaviour::Toggle, config.tap.behaviour);
        assert_eq!(ActionKind::Hotkey, config.double_tap.kind);
        assert!(config.double_tap_enabled);
        assert_eq!(420, config.double_tap_window_ms);
        assert_eq!(1, config.app_rules.len());
        assert_eq!(ActionKind::MenuKey, config.app_rules[0].action.kind);
        assert_eq!(1, config.palette.len());
        assert_eq!("Calculator \u{2014} \u{1F9EE}", config.palette[0].label);
        assert!(config.tray_intro_shown);
        assert_eq!("el", config.language);
    }

    #[test]
    fn a_missing_file_is_not_an_error() {
        assert_eq!(None, AppConfig::load_from(Path::new(r"C:\this\does\not\exist\config.json")));
    }

    #[test]
    fn garbage_is_rejected_rather_than_misread() {
        for text in [
            "",
            "not json",
            "[1, 2]",
            "null",
            r#"{"Tap": 5}"#,
            r#"{"DoubleTapWindowMs": "soon"}"#,
            r#"{"DoubleTapWindowMs": 350.5}"#,
            r#"{"Tap": {"Kind": "Teleport"}}"#,
            r#"{"Tap": {"Kind": 17}}"#,
            r#"{"AppRules": [7]}"#,
            r#"{"Tap": {"Kind": "None"},}"#,
            r#"{'Tap': null}"#,
        ] {
            assert!(AppConfig::from_json(text.as_bytes()).is_err(), "{text}");
        }
    }

    #[test]
    fn skips_a_byte_order_mark() {
        let config = AppConfig::from_json(b"\xEF\xBB\xBF{\"DoubleTapEnabled\": true}").unwrap();
        assert!(config.double_tap_enabled);
    }

    #[test]
    fn fills_in_what_an_older_file_left_out() {
        let config = AppConfig::from_json(br#"{ "Tap": { "Kind": "MenuKey" } }"#).unwrap();
        assert_eq!(350, config.double_tap_window_ms);
        assert!(!config.double_tap_enabled);
        assert!(config.app_rules.is_empty());
        assert!(config.palette.is_empty());
        assert_eq!(ActionKind::None, config.double_tap.kind);
    }

    #[test]
    fn a_system_action_round_trips_and_older_files_read_without_one() {
        let config = AppConfig { tap: KeyAction { system: SystemAction::MuteMicrophone, ..KeyAction::of(ActionKind::System) }, ..AppConfig::default() };
        assert!(config.tap.is_configured());
        let read = AppConfig::from_json(config.to_json().as_bytes()).unwrap();
        assert_eq!(SystemAction::MuteMicrophone, read.tap.system);
        assert_eq!(ActionKind::System, read.tap.kind);

        let old = AppConfig::from_json(br#"{ "Tap": { "Kind": "MenuKey" } }"#).unwrap();
        assert_eq!(SystemAction::PlayPause, old.tap.system);
        assert!(AppConfig::from_json(br#"{ "Tap": { "Kind": "System", "System": "Reboot" } }"#).is_err());
    }

    #[test]
    fn long_press_round_trips_and_is_clamped() {
        let config = AppConfig {
            long_press: KeyAction { hotkey: "Ctrl+Alt+L".to_owned(), ..KeyAction::of(ActionKind::Hotkey) },
            long_press_enabled: true,
            long_press_ms: 700,
            ..AppConfig::default()
        };

        let read = AppConfig::from_json(config.to_json().as_bytes()).unwrap();
        assert_eq!(config.long_press, read.long_press);
        assert!(read.long_press_enabled);
        assert_eq!(700, read.long_press_ms);

        // A config written before long press existed has none of the keys.
        let old = AppConfig::from_json(br#"{ "Schema": 2 }"#).unwrap();
        assert!(!old.long_press_enabled);
        assert_eq!(AppConfig::DEFAULT_LONG_PRESS_MS, old.long_press_ms);
        assert_eq!(AppConfig::MIN_LONG_PRESS_MS, AppConfig::from_json(br#"{ "LongPressMs": 1 }"#).unwrap().long_press_ms);
        assert_eq!(AppConfig::MAX_LONG_PRESS_MS, AppConfig::from_json(br#"{ "LongPressMs": 99999 }"#).unwrap().long_press_ms);
    }

    #[test]
    fn clamps_a_hand_edited_double_press_window() {
        let low = AppConfig::from_json(br#"{ "DoubleTapWindowMs": 5 }"#).unwrap();
        let high = AppConfig::from_json(br#"{ "DoubleTapWindowMs": 99999 }"#).unwrap();
        assert_eq!(AppConfig::MIN_DOUBLE_TAP_WINDOW_MS, low.double_tap_window_ms);
        assert_eq!(AppConfig::MAX_DOUBLE_TAP_WINDOW_MS, high.double_tap_window_ms);
    }

    #[test]
    fn reads_enums_by_name_in_any_case_or_by_number() {
        let by_name = AppConfig::from_json(br#"{ "Tap": { "Kind": "menukey", "Behaviour": "TOGGLE" } }"#).unwrap();
        let by_number = AppConfig::from_json(br#"{ "Tap": { "Kind": 3, "Behaviour": 2 } }"#).unwrap();
        for config in [by_name, by_number] {
            assert_eq!(ActionKind::MenuKey, config.tap.kind);
            assert_eq!(LaunchBehaviour::Toggle, config.tap.behaviour);
        }
    }

    #[test]
    fn member_names_are_case_sensitive() {
        // A lower-case "tap" is an unknown member and is ignored.
        let config = AppConfig::from_json(br#"{ "tap": { "Kind": "MenuKey" } }"#).unwrap();
        assert_eq!(ActionKind::None, config.tap.kind);
    }

    #[test]
    fn null_rules_are_dropped_not_fatal() {
        let config = AppConfig::from_json(
            br#"{ "AppRules": [ null, { "ProcessName": "x", "Action": { "Kind": "MenuKey" } } ], "Palette": [ null ] }"#,
        )
        .unwrap();
        assert_eq!(1, config.app_rules.len());
        assert!(config.palette.is_empty());
    }

    // ---- writing ------------------------------------------------------------------

    fn fully_populated() -> AppConfig {
        AppConfig {
            tap: KeyAction {
                aumid: "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App".to_owned(),
                display_name: "Calculator".to_owned(),
                behaviour: LaunchBehaviour::Toggle,
                ..KeyAction::of(ActionKind::ShellApp)
            },
            double_tap: KeyAction { hotkey: "Ctrl+Shift+Escape".to_owned(), ..KeyAction::of(ActionKind::Hotkey) },
            double_tap_enabled: true,
            double_tap_window_ms: 400,
            app_rules: vec![rule("chrome", KeyAction::of(ActionKind::MenuKey))],
            palette: vec![KeyAction {
                path: "C:\\Tools\\notes \"quoted\".txt".to_owned(),
                arguments: "--flag".to_owned(),
                working_directory: r"C:\Tools".to_owned(),
                label: "Notes \u{e9}\u{4e2d}".to_owned(),
                ..KeyAction::of(ActionKind::File)
            }],
            tray_intro_shown: true,
            language: "el".to_owned(),
            has_been_saved: true,
            ..AppConfig::default()
        }
    }

    #[test]
    fn what_is_written_reads_back_the_same() {
        let original = fully_populated();
        assert_eq!(Ok(original.clone()), AppConfig::from_json(original.to_json().as_bytes()));
    }

    #[test]
    fn writes_the_shape_earlier_versions_wrote() {
        // Nulls for unset strings, two-space indent, a space after the colon, an empty list on
        // one line: a file saved here still reads as one of its own to an older build.
        let text = AppConfig::default().to_json();
        assert!(text.starts_with("{\n  \"Schema\": 2,\n  \"Tap\": {\n    \"Kind\": \"None\",\n    \"Aumid\": null,"), "{text}");
        assert!(text.contains("\"Behaviour\": \"Always\""));
        assert!(text.contains("\"AppRules\": [],"));
        assert!(text.contains("\"Palette\": [],"));
        assert!(text.contains("\"Language\": null\n}"));
        assert!(text.contains("\"DoubleTapWindowMs\": 350"));
    }

    #[test]
    fn escapes_what_json_requires_and_nothing_else() {
        let text = fully_populated().to_json();
        assert!(text.contains(r#""Path": "C:\\Tools\\notes \"quoted\".txt""#));

        // Non-ASCII goes out as UTF-8, not as \u escapes.
        assert!(text.contains("Notes \u{e9}\u{4e2d}"));
    }

    #[test]
    fn saving_replaces_the_file_and_marks_the_config_saved() {
        let directory = std::env::temp_dir().join(format!("antipilot-test-{}", std::process::id()));
        let path = directory.join("nested").join("config.json");

        let mut config = AppConfig { tap: KeyAction::of(ActionKind::MenuKey), ..AppConfig::default() };
        config.save_to(&path).unwrap();
        config.double_tap_enabled = true;
        config.save_to(&path).unwrap();

        assert!(config.has_been_saved);
        assert_eq!(Some(config), AppConfig::load_from(&path));
        assert!(!path.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(directory);
    }
    #[test]
    fn how_a_file_is_started_survives_a_round_trip() {
        let action = KeyAction { path: "backup.cmd".to_owned(), hidden: true, elevated: true, ..KeyAction::of(ActionKind::File) };
        let config = AppConfig { tap: action.clone(), palette_most_used_first: true, ..AppConfig::default() };
        let read = AppConfig::from_json(config.to_json().as_bytes()).unwrap();
        assert_eq!(action, read.tap);
        assert!(read.palette_most_used_first);

        let old = AppConfig::from_json(br#"{"Tap":{"Kind":"File","Path":"a.exe"}}"#).unwrap();
        assert!(!old.tap.hidden && !old.tap.elevated && !old.palette_most_used_first);
    }
    #[test]
    fn the_theme_survives_a_round_trip_and_defaults_to_windows_own() {
        let config = AppConfig { theme: Theme::Dark, ..AppConfig::default() };
        assert_eq!(Theme::Dark, AppConfig::from_json(config.to_json().as_bytes()).unwrap().theme);
        assert_eq!(Theme::System, AppConfig::from_json(b"{}").unwrap().theme);
        assert_eq!(Theme::Light, AppConfig::from_json(br#"{"Theme":"light"}"#).unwrap().theme);
    }
}
