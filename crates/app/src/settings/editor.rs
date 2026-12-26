//! "Do this:" and the seven things the key can do. One editor, used for the single press, the
//! double press, and the draft in a rule or palette-entry dialog.

use super::widgets::{body, caption, card, click, hint, settings_card};
use super::{Message, PRESETS, Settings, Slot};
use crate::describe;
use crate::strings::{S, tr};
use antipilot_core::config::{ActionKind, KeyAction, SystemAction};
use antipilot_core::hotkey::Hotkey;
use antipilot_core::text::is_blank;
use std::path::PathBuf;
use std::rc::Rc;
use windows_reactor::*;

pub enum EditMessage {
    Kind(ActionKind),
    Behaviour(Option<usize>),
    Path(String),
    Arguments(String),
    WorkingDirectory(String),
    Hidden(bool),
    Elevated(bool),
    Label(String),
    ChooseApp,
    Browse,
    Browsed(Option<PathBuf>),
    Chord(Hotkey),
    WindowsKey(bool),
    ClearHotkey,
    Preset(Option<usize>),
    System(Option<usize>),
}

fn mode_name(kind: ActionKind) -> &'static str {
    tr(match kind {
        ActionKind::None => S::ModeNothing,
        ActionKind::ShellApp => S::ModeShellApp,
        ActionKind::File => S::ModeFile,
        ActionKind::MenuKey => S::ModeMenuKey,
        ActionKind::Hotkey => S::ModeHotkey,
        ActionKind::Palette => S::ModePalette,
        ActionKind::System => S::ModeSystem,
    })
}

fn stretch_combo(name: &str, items: Vec<String>, selected: usize, on_change: Callback<Option<usize>>) -> ComboBox {
    ComboBox::new()
        .items_source(items)
        .selected_index(Some(selected))
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .automation_name(name)
        .on_selection_changed(on_change)
}

/// What the editor needs from whoever hosts it.
pub struct Options {
    pub slot: Slot,

    /// False where a palette inside a palette would make no sense: palette entries themselves.
    pub allow_palette: bool,

    /// What "Nothing" means here: a dead key for a single press, a repeat for a double.
    pub nothing_hint: S,

    /// On a page there is room for the Windows 11 settings row: the choice on its own card, what
    /// it needs on a second one underneath. A dialog is too narrow and stacks everything instead.
    pub wide: bool,
}

pub fn view(settings: &Settings, action: &KeyAction, options: &Options, context: &ViewContext<Settings>) -> View {
    let slot = options.slot;
    let edit = move |map: fn(String) -> EditMessage| context.callback(move |text: Rc<str>| Message::Edit(slot, map(text.to_string())));

    let modes: Vec<ActionKind> = ActionKind::ALL.into_iter().filter(|kind| options.allow_palette || *kind != ActionKind::Palette).collect();
    let selected = modes.iter().position(|kind| *kind == action.kind).unwrap_or(0);
    let mode_names = modes.iter().map(|kind| mode_name(*kind).to_owned()).collect();
    let on_mode = context.callback(move |index: Option<usize>| match index.and_then(|index| modes.get(index)) {
        Some(kind) => Message::Edit(slot, EditMessage::Kind(*kind)),
        None => Message::Nothing,
    });

    let behaviour = || -> [View; 2] {
        let names = vec![tr(S::BehaviourAlways).to_owned(), tr(S::BehaviourFocus).to_owned(), tr(S::BehaviourToggle).to_owned()];
        let on_change = context.callback(move |index| Message::Edit(slot, EditMessage::Behaviour(index)));
        [
            caption(tr(S::WhenAlreadyRunning)).into(),
            stretch_combo(tr(S::WhenAlreadyRunning), names, action.behaviour as usize, on_change).into(),
        ]
    };

    let mode = stretch_combo(tr(S::DoThis), mode_names, selected, on_mode);
    let mut rows: Vec<View> = if options.wide {
        Vec::new()
    } else {
        vec![body(tr(S::DoThis)).margin(Thickness::new(0.0, 0.0, 0.0, 4.0)).into(), mode.clone().into()]
    };

    let spaced = |view: TextBlock| -> View { view.margin(Thickness::new(0.0, 10.0, 0.0, 0.0)).into() };

    match action.kind {
        ActionKind::None => rows.push(spaced(hint(tr(options.nothing_hint)))),

        ActionKind::ShellApp => {
            let name = if is_blank(&action.display_name) { tr(S::NoAppChosen) } else { &action.display_name };
            let mut identity: Vec<View> = Vec::new();
            if let Some(Some(icon)) = settings.icons.get(&action.aumid) {
                identity.push(Image::new().source_data(icon.clone()).width(48.0).height(48.0).into());
            }

            identity.push(
                StackPanel::new()
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((TextBlock::new().text(name).font_weight(FontWeight::SEMI_BOLD), hint(&action.aumid)))
                    .into(),
            );

            rows.push(StackPanel::new().orientation(Orientation::Horizontal).spacing(12.0).margin(Thickness::new(0.0, 12.0, 0.0, 0.0)).children(identity).into());
            rows.push(
                Button::new()
                    .content(tr(S::ChooseApp))
                    .margin(Thickness::new(0.0, 12.0, 0.0, 0.0))
                    .on_click(click(context, move || Message::Edit(slot, EditMessage::ChooseApp)))
                    .into(),
            );
            rows.extend(behaviour());
            rows.push(spaced(hint(format!("{} {}", tr(S::AppHint), tr(S::BehaviourHint)))));
        }

        ActionKind::File => {
            rows.push(caption(tr(S::FileCaptionPath)).into());
            rows.push(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto])
                    .column_spacing(8.0)
                    .children((
                        TextBox::new()
                            .text(&action.path)
                            .placeholder_text(tr(S::FilePlaceholder))
                            .automation_name(tr(S::FileCaptionPath))
                            .on_text_changed(edit(EditMessage::Path)),
                        Button::new()
                            .content(tr(S::Browse))
                            .grid_column(1)
                            .on_click(click(context, move || Message::Edit(slot, EditMessage::Browse))),
                    ))
                    .into(),
            );
            rows.push(caption(tr(S::FileCaptionArgs)).into());
            rows.push(TextBox::new().text(&action.arguments).automation_name(tr(S::FileCaptionArgs)).on_text_changed(edit(EditMessage::Arguments)).into());
            rows.push(caption(tr(S::FileCaptionWorkDir)).into());
            rows.push(
                TextBox::new()
                    .text(&action.working_directory)
                    .automation_name(tr(S::FileCaptionWorkDir))
                    .on_text_changed(edit(EditMessage::WorkingDirectory))
                    .into(),
            );
            let tick = |text: &str, checked: bool, map: fn(bool) -> EditMessage| -> View {
                CheckBox::new()
                    .content(text)
                    .is_checked(checked)
                    .on_is_checked_changed(context.callback(move |checked: Option<bool>| Message::Edit(slot, map(checked.unwrap_or(false)))))
                    .into()
            };
            rows.push(
                StackPanel::new()
                    .margin(Thickness::new(0.0, 8.0, 0.0, 0.0))
                    .children((
                        tick(tr(S::FileRunHidden), action.hidden, EditMessage::Hidden),
                        tick(tr(S::FileRunAsAdmin), action.elevated, EditMessage::Elevated),
                    ))
                    .into(),
            );
            rows.extend(behaviour());
            rows.push(spaced(hint(tr(S::FileHint))));
        }

        ActionKind::MenuKey => {
            rows.push(spaced(body(tr(S::MenuKeyBody))));
            rows.push(spaced(hint(tr(S::ElevatedHint))));
        }

        ActionKind::Hotkey => {
            let parsed = Hotkey::parse(&action.hotkey);
            let sender = context.sender();

            // Read-only, and the chord is taken from the key press itself, on its way down to the box.
            let capture = RoutedCallback::new(move |key: KeyEventInfo| {
                let virtual_key = key.key.0 as u16;
                if key.key == VirtualKey::ESCAPE || key.key == VirtualKey::TAB || virtual_key == 0 || Hotkey::is_modifier_key(virtual_key) {
                    return false;
                }

                let chord = Hotkey {
                    virtual_key,
                    control: key.modifiers.contains(InputModifiers::CONTROL),
                    alt: key.modifiers.contains(InputModifiers::ALT),
                    shift: key.modifiers.contains(InputModifiers::SHIFT),
                    windows: false,
                };

                let _ = sender.send(Message::Edit(slot, EditMessage::Chord(chord)));
                true
            });

            let chord_box = TextBox::new()
                .text(parsed.map(|hotkey| hotkey.to_string()).unwrap_or_default())
                .is_read_only(true)
                .text_alignment(TextAlignment::Center)
                .placeholder_text(tr(S::HotkeyPlaceholder))
                .automation_name(tr(S::HotkeyCaption));

            rows.push(caption(tr(S::HotkeyCaption)).into());
            rows.push(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
                    .column_spacing(8.0)
                    .children((
                        Border::new().content(chord_box).on_preview_key_down(capture),
                        CheckBox::new()
                            .content("Win")
                            .is_checked(parsed.is_some_and(|hotkey| hotkey.windows))
                            .grid_column(1)
                            .vertical_alignment(VerticalAlignment::Center)
                            .on_is_checked_changed(context.callback(move |checked: Option<bool>| {
                                Message::Edit(slot, EditMessage::WindowsKey(checked.unwrap_or(false)))
                            })),
                        Button::new()
                            .content(tr(S::HotkeyClear))
                            .grid_column(2)
                            .on_click(click(context, move || Message::Edit(slot, EditMessage::ClearHotkey))),
                    ))
                    .into(),
            );

            // An empty first entry, so picking a preset is an action rather than a state.
            let presets = std::iter::once(String::new()).chain(PRESETS.iter().map(|(name, chord)| format!("{}  ({chord})", tr(*name)))).collect();
            let current = parsed.and_then(|hotkey| PRESETS.iter().position(|(_, chord)| Hotkey::parse(chord) == Some(hotkey))).map_or(0, |index| index + 1);
            rows.push(caption(tr(S::HotkeyPresets)).into());
            rows.push(
                stretch_combo(tr(S::HotkeyPresets), presets, current, context.callback(move |index| Message::Edit(slot, EditMessage::Preset(index)))).into(),
            );
            rows.push(spaced(hint(format!("{} {}", tr(S::HotkeyHint), tr(S::ElevatedHint)))));
        }

        ActionKind::System => {
            let names = SystemAction::ALL.iter().map(|system| describe::system(*system).to_owned()).collect();
            let chosen = SystemAction::ALL.iter().position(|system| *system == action.system).unwrap_or(0);
            rows.push(caption(tr(S::SystemCaption)).into());
            rows.push(stretch_combo(tr(S::SystemCaption), names, chosen, context.callback(move |index| Message::Edit(slot, EditMessage::System(index)))).into());
            rows.push(spaced(hint(tr(S::SystemHint))));
        }

        ActionKind::Palette => {
            rows.push(spaced(body(tr(S::PaletteBody))));
            if settings.config.palette.is_empty() {
                rows.push(spaced(hint(tr(S::PaletteEmptyWarning))));
            }
        }
    }

    if !options.wide {
        return StackPanel::new().spacing(4.0).children(rows).into();
    }

    let title = tr(S::DoThis).trim_end_matches([':', '\u{FF1A}', ' ']);
    let detail = card(StackPanel::new().spacing(4.0).children(rows)).padding(Thickness::new(18.0, 8.0, 18.0, 18.0));
    StackPanel::new().spacing(4.0).children((settings_card("\u{E7C9}", title, None, mode.min_width(340.0)), detail)).into()
}
