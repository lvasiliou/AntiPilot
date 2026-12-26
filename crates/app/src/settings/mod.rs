//! The settings window.
//!
//! One component owns the config being edited and everything the pages show. The window edits
//! that config in place and writes it on Save; Cancel discards; closing with edits asks.

mod close_guard;
mod dialogs;
mod editor;
mod pages;
mod widgets;

use crate::startup::{self, Availability};
use crate::strings::{self, S, tr};
use crate::{apps, file_dialog, key_status, validate};
use antipilot_core::config::{ActionKind, AppConfig, AppRule, KeyAction, LaunchBehaviour, Theme};
use antipilot_core::hotkey::Hotkey;
use antipilot_core::{launch, log, press};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows_reactor::*;

pub use editor::EditMessage;

/// The same list of chords the editor has always offered, in the same order.
pub const PRESETS: [(S, &str); 10] = [
    (S::PresetTaskManager, "Ctrl+Shift+Escape"),
    (S::PresetClipboard, "Win+V"),
    (S::PresetSnip, "Win+Shift+S"),
    (S::PresetExplorer, "Win+E"),
    (S::PresetEmoji, "Win+."),
    (S::PresetPrintScreen, "PrintScreen"),
    (S::PresetLock, "Win+L"),
    (S::PresetShowDesktop, "Win+D"),
    (S::PresetPlayPause, "MediaPlayPause"),
    (S::PresetMute, "VolumeMute"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Single,
    Double,
    Long,
    Rules,
    Palette,
    General,
}

impl Page {
    pub const ALL: [Self; 6] = [Self::Single, Self::Double, Self::Long, Self::Rules, Self::Palette, Self::General];

    pub fn tag(self) -> &'static str {
        match self {
            Self::Single => "single",
            Self::Double => "double",
            Self::Long => "long",
            Self::Rules => "rules",
            Self::Palette => "palette",
            Self::General => "general",
        }
    }
}

/// Which action an editor is editing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Tap,
    DoubleTap,
    LongPress,

    /// The draft in the rule or palette-entry dialog that is open.
    Draft,
}

/// What is being asked of the user, most recent last. Only the last one is on screen.
pub enum Dialog {
    Tell(String),
    ConfirmClose,
    Validation(Vec<String>),
    Rule { index: Option<usize>, rule: AppRule, problem: Option<S> },
    Entry { index: Option<usize>, action: KeyAction },
    Picker { slot: Slot, filter: String, selected: Option<usize> },
    ImportConfirm(Box<AppConfig>),
    About,
}

pub enum Message {
    Navigate(Option<String>),
    OpenWindowsSettings,
    Tick,
    Edit(Slot, EditMessage),
    Test,
    Cancel,
    Save,
    CloseRequested,
    DialogClosed(ContentDialogResult),

    DoubleTapEnabled(bool),
    DoubleTapWindow(f64),
    LongPressEnabled(bool),
    PaletteMostUsedFirst(bool),
    LongPressTime(f64),

    RuleAdd,
    RuleEdit(usize),
    RuleRemove(usize),
    RuleProcess(String),
    RunningApp(Option<usize>),

    EntryAdd,
    EntryEdit(usize),
    EntryRemove(usize),
    EntryMove(usize, isize),

    AppsLoaded(Vec<apps::Entry>),
    IconLoaded(String, Option<Vec<u8>>),
    IconsLoaded(Vec<(String, Option<Vec<u8>>)>),
    PickerFilter(String),
    PickerSelected(Option<usize>),

    Startup(bool),
    Language(Option<usize>),
    Theme(Option<usize>),
    Export,
    Exported(Option<PathBuf>),
    Import,
    Imported(Option<PathBuf>),
    OpenLog,
    About,
    Nothing,
}

pub struct Settings {
    config: AppConfig,
    dirty: bool,
    page: Page,
    status: S,
    dialogs: Vec<Dialog>,
    startup: Availability,

    /// The installed-apps list, read once on first need. `None` while it is being read.
    apps: Option<Arc<[apps::Entry]>>,
    apps_requested: bool,

    /// App icons by parsing name. `None` while one is being drawn, or when the app has none.
    icons: HashMap<String, Option<EncodedImage>>,

    /// Processes with a window right now, offered when adding a rule.
    running: Vec<String>,

    tasks: Vec<ComponentTask>,
    tick: Option<ComponentTimer>,
}

impl Settings {
    fn action(&self, slot: Slot) -> Option<&KeyAction> {
        match slot {
            Slot::Tap => Some(&self.config.tap),
            Slot::DoubleTap => Some(&self.config.double_tap),
            Slot::LongPress => Some(&self.config.long_press),
            Slot::Draft => self.dialogs.iter().rev().find_map(|dialog| match dialog {
                Dialog::Rule { rule, .. } => Some(&rule.action),
                Dialog::Entry { action, .. } => Some(action),
                _ => None,
            }),
        }
    }

    fn action_mut(&mut self, slot: Slot) -> Option<&mut KeyAction> {
        match slot {
            Slot::Tap => Some(&mut self.config.tap),
            Slot::DoubleTap => Some(&mut self.config.double_tap),
            Slot::LongPress => Some(&mut self.config.long_press),
            Slot::Draft => self.dialogs.iter_mut().rev().find_map(|dialog| match dialog {
                Dialog::Rule { rule, .. } => Some(&mut rule.action),
                Dialog::Entry { action, .. } => Some(action),
                _ => None,
            }),
        }
    }

    fn tell(&mut self, text: impl Into<String>) {
        self.dialogs.push(Dialog::Tell(text.into()));
    }

    /// The apps the picker shows for a filter, as indexes into the full list.
    fn picker_matches(&self, filter: &str) -> Vec<usize> {
        let needle = filter.trim().to_lowercase();
        self.apps.iter().flat_map(|apps| apps.iter().enumerate()).filter(|(_, app)| app.name.to_lowercase().contains(&needle)).map(|(index, _)| index).collect()
    }

    /// Starts drawing the icon of every app an editor on screen is showing, once each.
    fn request_icons(&mut self, context: &ComponentContext<Self>) {
        let wanted: Vec<String> = [Slot::Tap, Slot::DoubleTap, Slot::LongPress, Slot::Draft]
            .into_iter()
            .filter_map(|slot| self.action(slot))
            .chain(self.config.app_rules.iter().map(|rule| &rule.action))
            .chain(self.config.palette.iter())
            .filter(|action| action.kind == ActionKind::ShellApp && !action.aumid.is_empty())
            .map(|action| action.aumid.clone())
            .filter(|aumid| !self.icons.contains_key(aumid))
            .collect();

        for aumid in wanted {
            self.icons.insert(aumid.clone(), None);
            self.tasks.push(context.spawn_background(move |_| {
                let png = apps::icon_png(&aumid, 96);
                Message::IconLoaded(aumid, png)
            }));
        }
    }

    /// Draws the picker's icons a handful at a time, so the list is usable while they arrive.
    fn request_picker_icons(&mut self, context: &ComponentContext<Self>) {
        const BATCH: usize = 12;
        let batch: Vec<String> = self
            .apps
            .iter()
            .flat_map(|apps| apps.iter())
            .map(|app| &app.parsing_name)
            .filter(|name| !self.icons.contains_key(*name))
            .take(BATCH)
            .cloned()
            .collect();
        if batch.is_empty() {
            return;
        }

        for name in &batch {
            self.icons.insert(name.clone(), None);
        }

        self.tasks.push(context.spawn_background(move |_| Message::IconsLoaded(batch.into_iter().map(|name| { let png = apps::icon_png(&name, 64); (name, png) }).collect())));
    }

    fn request_apps(&mut self, context: &ComponentContext<Self>) {
        if !self.apps_requested {
            self.apps_requested = true;
            self.tasks.push(context.spawn_background(|_| Message::AppsLoaded(apps::enumerate())));
        }
    }

    fn close(&mut self, context: &ComponentContext<Self>) {
        close_guard::allow();
        let _ = context.close_window();
    }

    /// Writes the config. True when it is on disk.
    fn write(&mut self) -> bool {
        match self.config.save() {
            Ok(()) => {
                self.dirty = false;
                log::write("Settings saved.");
                true
            }
            Err(error) => {
                log::write(format!("Could not save settings: {error}"));
                self.tell(format!("{}\n\n{error}", tr(S::CouldNotSave)));
                false
            }
        }
    }

    /// Runs the single-press action the way the key would, except that synthesised input would
    /// land on this window, so those kinds get an explanation instead of a press.
    fn test(&mut self) {
        let action = self.config.tap.clone();
        if !action.is_configured() {
            return self.tell(tr(S::NothingConfiguredYet));
        }

        match action.kind {
            ActionKind::MenuKey => self.tell(tr(S::MenuKeyTestHint)),
            ActionKind::Hotkey => self.tell(tr(S::HotkeyTestHint)),
            _ => {
                if let Err(failure) = press::perform(&action) {
                    log::write(format!("Test failed: {failure}"));
                    self.tell(format!("{}\n\n{failure}", tr(S::ActionFailedTitle)));
                }
            }
        }
    }

    fn edit(&mut self, slot: Slot, message: EditMessage, context: &ComponentContext<Self>) {
        // Opening another dialog or a system one is not an edit of the action itself.
        match message {
            EditMessage::ChooseApp => {
                self.request_apps(context);
                self.dialogs.push(Dialog::Picker { slot, filter: String::new(), selected: None });
                return;
            }
            EditMessage::Browse => {
                let title = tr(S::FileDialogTitle);
                let filters = tr(S::FileDialogFilter);
                let _ = context.run_window(move |window| {
                    let picked = file_dialog::open(HWND(window.as_raw()), title, &file_dialog::parse_filters(filters));
                    Message::Edit(slot, EditMessage::Browsed(picked))
                });
                return;
            }
            _ => {}
        }

        let Some(action) = self.action_mut(slot) else { return };
        let set_hotkey = |action: &mut KeyAction, hotkey: Option<Hotkey>| {
            action.hotkey = hotkey.map(|hotkey| hotkey.to_string()).unwrap_or_default();
        };

        match message {
            EditMessage::Kind(kind) => action.kind = kind,
            EditMessage::Behaviour(index) => action.behaviour = LaunchBehaviour::ALL[index.unwrap_or(0).min(2)],
            EditMessage::Path(text) => action.path = text,
            EditMessage::Arguments(text) => action.arguments = text,
            EditMessage::WorkingDirectory(text) => action.working_directory = text,
            EditMessage::Hidden(hidden) => action.hidden = hidden,
            EditMessage::Elevated(elevated) => action.elevated = elevated,
            EditMessage::Label(text) => action.label = text,
            EditMessage::Browsed(Some(path)) => action.path = path.to_string_lossy().into_owned(),
            EditMessage::Browsed(None) => return,
            EditMessage::Chord(hotkey) => {
                // The Windows key is a checkbox, because Windows opens Start before any app sees
                // the key itself; a newly pressed chord keeps whatever the box says.
                let windows = Hotkey::parse(&action.hotkey).is_some_and(|current| current.windows);
                set_hotkey(action, Some(Hotkey { windows, ..hotkey }));
            }
            EditMessage::WindowsKey(windows) => match Hotkey::parse(&action.hotkey) {
                Some(current) => set_hotkey(action, Some(Hotkey { windows, ..current })),
                None => return,
            },
            EditMessage::ClearHotkey => set_hotkey(action, None),
            EditMessage::System(index) => action.system = antipilot_core::config::SystemAction::ALL[index.unwrap_or(0).min(antipilot_core::config::SystemAction::ALL.len() - 1)],
            EditMessage::Preset(index) => match index.and_then(|index| index.checked_sub(1)).and_then(|index| PRESETS.get(index)) {
                Some((_, chord)) => set_hotkey(action, Hotkey::parse(chord)),
                None => return,
            },
            EditMessage::ChooseApp | EditMessage::Browse => return,
        }

        if slot != Slot::Draft {
            self.dirty = true;
        }
    }

    fn dialog_closed(&mut self, result: ContentDialogResult, context: &ComponentContext<Self>) {
        let Some(dialog) = self.dialogs.pop() else { return };
        let confirmed = result == ContentDialogResult::Primary;

        match dialog {
            Dialog::Tell(_) | Dialog::About => {}

            Dialog::ConfirmClose => match result {
                ContentDialogResult::Primary => self.save(context),
                ContentDialogResult::Secondary => self.close(context),
                _ => {}
            },

            Dialog::Validation(_) => {
                if confirmed && self.write() {
                    self.close(context);
                }
            }

            Dialog::Rule { index, mut rule, .. } => {
                if !confirmed {
                    return;
                }

                rule.process_name = AppRule::normalise(&rule.process_name).to_owned();
                let duplicate = self.config.app_rules.iter().enumerate().any(|(other, existing)| Some(other) != index && existing.matches(&rule.process_name));
                let problem = if rule.process_name.is_empty() {
                    Some(S::PerAppProcessHint)
                } else if duplicate {
                    Some(S::PerAppDuplicate)
                } else {
                    None
                };

                // An unusable rule goes back on screen with the reason, rather than being lost.
                if problem.is_some() {
                    self.dialogs.push(Dialog::Rule { index, rule, problem });
                    return;
                }

                match index {
                    Some(index) if index < self.config.app_rules.len() => self.config.app_rules[index] = rule,
                    _ => {
                        self.config.app_rules.push(rule);
                    }
                }

                self.dirty = true;
            }

            Dialog::Entry { index, action } => {
                if !confirmed {
                    return;
                }

                match index {
                    Some(index) if index < self.config.palette.len() => self.config.palette[index] = action,
                    _ => {
                        self.config.palette.push(action);
                    }
                }

                self.dirty = true;
            }

            Dialog::Picker { slot, filter, selected } => {
                let picked = selected
                    .filter(|_| confirmed)
                    .and_then(|row| self.picker_matches(&filter).get(row).copied())
                    .and_then(|index| self.apps.as_ref().and_then(|apps| apps.get(index).cloned()));

                if let (Some(app), Some(action)) = (picked, self.action_mut(slot)) {
                    action.aumid = app.parsing_name;
                    action.display_name = app.name;
                    if slot != Slot::Draft {
                        self.dirty = true;
                    }
                }
            }

            Dialog::ImportConfirm(imported) => {
                if confirmed {
                    // The tray introduction is about this machine, not the settings, so it does not travel.
                    let tray_intro_shown = self.config.tray_intro_shown;
                    self.config = AppConfig { tray_intro_shown, ..*imported };
                    self.dirty = true;
                    self.tell(tr(S::ImportDone));
                }
            }
        }
    }

    /// Save, then close. Problems with targets are put to the user first; they may save anyway.
    fn save(&mut self, context: &ComponentContext<Self>) {
        let problems = validate::config(&self.config);
        if !problems.is_empty() {
            self.dialogs.push(Dialog::Validation(problems));
        } else if self.write() {
            self.close(context);
        }
    }
}

/// Has the window's caption buttons match `theme`; see [`crate::caption`].
fn follow_caption(context: &ComponentContext<Settings>, theme: Theme) {
    let _ = context.run_window(move |window| {
        crate::caption::follow(HWND(window.as_raw()), theme);
        Message::Nothing
    });
}

impl Component for Settings {
    type Input = ();
    type Message = Message;

    fn create(_input: &(), context: &ComponentContext<Self>) -> Self {
        close_guard::install(context);

        let mut settings = Self {
            config: AppConfig::load(),
            dirty: false,
            page: Page::Single,
            status: key_status::describe(),
            dialogs: Vec::new(),
            startup: startup::state(),
            apps: None,
            apps_requested: false,
            icons: HashMap::new(),
            running: Vec::new(),
            tasks: Vec::new(),
            tick: Some(context.set_timeout(Duration::from_secs(2), Message::Tick)),
        };

        settings.request_icons(context);
        follow_caption(context, settings.config.theme);
        settings
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Nothing => {}

            Message::Navigate(tag) => {
                if let Some(page) = Page::ALL.into_iter().find(|page| tag.as_deref() == Some(page.tag())) {
                    self.page = page;
                }
            }

            Message::OpenWindowsSettings => key_status::open_windows_settings(),

            // The status card invites a trip to Windows Settings, so it has to be right when the
            // user comes back; reading it once at start-up leaves it stale exactly when it matters.
            Message::Tick => {
                self.status = key_status::describe();
                self.startup = startup::state();
                self.tick = Some(context.set_timeout(Duration::from_secs(2), Message::Tick));
            }

            Message::Edit(slot, edit) => self.edit(slot, edit, context),
            Message::Test => self.test(),

            // An explicit Cancel means "throw my edits away", so no question; the title bar asks.
            Message::Cancel => self.close(context),
            Message::Save => self.save(context),

            Message::CloseRequested => {
                if !self.dirty {
                    self.close(context);
                } else if !self.dialogs.iter().any(|dialog| matches!(dialog, Dialog::ConfirmClose)) {
                    self.dialogs.push(Dialog::ConfirmClose);
                }
            }

            Message::DialogClosed(result) => self.dialog_closed(result, context),

            Message::DoubleTapEnabled(enabled) => {
                self.config.double_tap_enabled = enabled;
                self.dirty = true;
            }

            Message::DoubleTapWindow(value) => {
                let window = (value.round() as u32).clamp(AppConfig::MIN_DOUBLE_TAP_WINDOW_MS, AppConfig::MAX_DOUBLE_TAP_WINDOW_MS);
                if window != self.config.double_tap_window_ms {
                    self.config.double_tap_window_ms = window;
                    self.dirty = true;
                }
            }

            Message::PaletteMostUsedFirst(enabled) => {
                self.config.palette_most_used_first = enabled;
                self.dirty = true;
            }

            Message::LongPressEnabled(enabled) => {
                self.config.long_press_enabled = enabled;
                self.dirty = true;
            }

            Message::LongPressTime(value) => {
                let held = (value.round() as u32).clamp(AppConfig::MIN_LONG_PRESS_MS, AppConfig::MAX_LONG_PRESS_MS);
                if held != self.config.long_press_ms {
                    self.config.long_press_ms = held;
                    self.dirty = true;
                }
            }

            Message::RuleAdd => {
                self.running = antipilot_core::focus::windowed_process_names();
                self.dialogs.push(Dialog::Rule { index: None, rule: AppRule::default(), problem: None });
            }
            Message::RuleEdit(index) => {
                if let Some(rule) = self.config.app_rules.get(index).cloned() {
                    self.running = antipilot_core::focus::windowed_process_names();
                    self.dialogs.push(Dialog::Rule { index: Some(index), rule, problem: None });
                }
            }
            Message::RuleRemove(index) => {
                if index < self.config.app_rules.len() {
                    self.config.app_rules.remove(index);
                    self.dirty = true;
                }
            }
            Message::RuleProcess(text) => {
                if let Some(Dialog::Rule { rule, problem, .. }) = self.dialogs.last_mut() {
                    rule.process_name = text;
                    *problem = None;
                }
            }
            Message::RunningApp(index) => {
                let picked = index.and_then(|index| index.checked_sub(1)).and_then(|index| self.running.get(index).cloned());
                if let (Some(name), Some(Dialog::Rule { rule, problem, .. })) = (picked, self.dialogs.last_mut()) {
                    rule.process_name = name;
                    *problem = None;
                }
            }

            Message::EntryAdd => self.dialogs.push(Dialog::Entry { index: None, action: KeyAction::of(ActionKind::ShellApp) }),
            Message::EntryEdit(index) => {
                if let Some(action) = self.config.palette.get(index).cloned() {
                    self.dialogs.push(Dialog::Entry { index: Some(index), action });
                }
            }
            Message::EntryRemove(index) => {
                if index < self.config.palette.len() {
                    self.config.palette.remove(index);
                    self.dirty = true;
                }
            }
            Message::EntryMove(from, by) => {
                if let Some(to) = from.checked_add_signed(by).filter(|to| from < self.config.palette.len() && *to < self.config.palette.len()) {
                    self.config.palette.swap(from, to);
                    self.dirty = true;
                }
            }

            Message::AppsLoaded(apps) => {
                self.apps = Some(apps.into());
                self.request_picker_icons(context);
            }
            Message::IconsLoaded(icons) => {
                for (aumid, png) in icons {
                    self.icons.insert(aumid, png.map(EncodedImage::new));
                }

                self.request_picker_icons(context);
            }
            Message::IconLoaded(aumid, png) => {
                self.icons.insert(aumid, png.map(EncodedImage::new));
            }
            Message::PickerFilter(text) => {
                if let Some(Dialog::Picker { filter, selected, .. }) = self.dialogs.last_mut() {
                    *filter = text;
                    *selected = None;
                }
            }
            Message::PickerSelected(row) => {
                if let Some(Dialog::Picker { selected, .. }) = self.dialogs.last_mut() {
                    *selected = row;
                }
            }

            // One switch for both halves: ticking it puts the icon up now and at every sign-in,
            // unticking takes it away now and stops it coming back.
            Message::Startup(on) => {
                if on && self.startup == Availability::Off {
                    self.startup = startup::enable();
                    if !startup::start_tray() {
                        self.tell(tr(S::TrayCouldNotStart));
                    }
                } else if !on && self.startup == Availability::On {
                    self.startup = startup::disable();
                    startup::stop_tray();
                }
            }

            Message::Language(index) => {
                let tag = index.and_then(|index| index.checked_sub(1)).and_then(|index| strings::LANGUAGES.get(index)).map_or("", |(tag, _)| tag);
                if self.config.language != tag {
                    self.config.language = tag.to_owned();
                    self.dirty = true;
                }
            }

            Message::Theme(index) => {
                let theme = Theme::ALL[index.unwrap_or(0).min(Theme::ALL.len() - 1)];
                if self.config.theme != theme {
                    self.config.theme = theme;
                    self.dirty = true;
                    follow_caption(context, theme);
                }
            }

            Message::Export => {
                let (title, filters) = (tr(S::ExportTitle), tr(S::ConfigFilter));
                let _ = context.run_window(move |window| {
                    Message::Exported(file_dialog::save(HWND(window.as_raw()), title, &file_dialog::parse_filters(filters), "antipilot-settings.json"))
                });
            }
            Message::Exported(Some(path)) => {
                // A copy of what is on screen, which is not necessarily what is saved.
                match self.config.clone().save_to(&path) {
                    Ok(()) => self.tell(tr(S::ExportDone)),
                    Err(error) => self.tell(format!("{}\n\n{error}", tr(S::CouldNotSave))),
                }
            }
            Message::Import => {
                let (title, filters) = (tr(S::ImportTitle), tr(S::ConfigFilter));
                let _ = context.run_window(move |window| {
                    Message::Imported(file_dialog::open(HWND(window.as_raw()), title, &file_dialog::parse_filters(filters)))
                });
            }
            Message::Imported(Some(path)) => match AppConfig::load_from(&path) {
                Some(imported) => self.dialogs.push(Dialog::ImportConfirm(Box::new(imported))),
                None => self.tell(tr(S::ImportFailed)),
            },
            Message::Exported(None) | Message::Imported(None) => {}

            Message::OpenLog => {
                // The shell will not open a file that is not there yet.
                log::write("Log opened from the settings window.");
                launch::open(&log::path().to_string_lossy());
            }
            Message::About => self.dialogs.push(Dialog::About),
        }

        self.request_icons(context);
    }

    fn view(&self, _input: &(), context: &mut ViewContext<Self>) -> View {
        context.window_visuals(
            WindowVisuals::new()
                .backdrop(SystemBackdrop::Mica)
                .theme(crate::theme::window(self.config.theme))
                .client_size(940.0, 720.0)
                .constraints(WindowConstraints { min_width: Some(720.0), min_height: Some(560.0), max_width: None, max_height: None }),
        );

        let content = pages::window(self, context);
        let content = match self.dialogs.last() {
            Some(dialog) => content.content_dialog(dialogs::view(self, dialog, context)),
            None => content,
        };

        context.window_frame(tr(S::SettingsTitle), content)
    }
}

/// Runs the settings window until it closes.
pub fn run() -> windows::core::Result<()> {
    App::run_component::<Settings>(())
}
