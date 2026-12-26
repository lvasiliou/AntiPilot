//! Everything the window asks or tells the user, as the one content dialog it shows at a time.

use super::editor::{self, Options};
use super::widgets::{body, caption, hint, tile};
use super::{Dialog, Message, Settings, Slot};
use crate::package;
use crate::strings::{S, tr, tr_with};
use antipilot_core::paths;
use std::rc::Rc;
use windows_reactor::*;

fn scrolling(content: impl Into<View>, height: f64) -> View {
    ScrollViewer::new().vertical_scroll_bar_visibility(ScrollBarVisibility::Auto).max_height(height).content(content).into()
}

fn rule(settings: &Settings, process_name: &str, problem: Option<S>, context: &ViewContext<Settings>) -> View {
    let Some(action) = settings.action(Slot::Draft) else { return StackPanel::new().into() };

    // An empty first entry, so picking a running app is an action rather than a state.
    let running: Vec<String> = std::iter::once(String::new()).chain(settings.running.iter().cloned()).collect();
    let options = Options { slot: Slot::Draft, allow_palette: true, nothing_hint: S::NothingHintTap, wide: false };

    let mut rows: Vec<View> = vec![
        body(tr(S::PerAppProcess)).margin(Thickness::new(0.0, 0.0, 0.0, 4.0)).into(),
        TextBox::new().text(process_name).automation_name(tr(S::PerAppProcess)).on_text_changed(context.callback(|text: Rc<str>| Message::RuleProcess(text.to_string()))).into(),
        hint(tr(problem.unwrap_or(S::PerAppProcessHint))).margin(Thickness::new(0.0, 4.0, 0.0, 0.0)).into(),
        caption(tr(S::PerAppPickRunning)).into(),
        ComboBox::new()
            .items_source(running)
            .selected_index(Some(0))
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .automation_name(tr(S::PerAppPickRunning))
            .on_selection_changed(context.callback(Message::RunningApp))
            .into(),
    ];

    rows.push(Border::new().height(16.0).into());
    rows.push(editor::view(settings, action, &options, context));
    scrolling(StackPanel::new().spacing(0.0).min_width(440.0).margin(Thickness::new(0.0, 0.0, 14.0, 0.0)).children(rows), 480.0)
}

fn entry(settings: &Settings, context: &ViewContext<Settings>) -> View {
    let Some(action) = settings.action(Slot::Draft) else { return StackPanel::new().into() };

    // No palette inside the palette.
    let options = Options { slot: Slot::Draft, allow_palette: false, nothing_hint: S::NothingHintTap, wide: false };
    let label = context.callback(|text: Rc<str>| Message::Edit(Slot::Draft, super::EditMessage::Label(text.to_string())));

    scrolling(
        StackPanel::new().min_width(440.0).margin(Thickness::new(0.0, 0.0, 14.0, 0.0)).children((
            body(tr(S::PaletteLabelCaption)).margin(Thickness::new(0.0, 0.0, 0.0, 4.0)),
            TextBox::new().text(&action.label).automation_name(tr(S::PaletteLabelCaption)).on_text_changed(label),
            Border::new().height(16.0),
            editor::view(settings, action, &options, context),
        )),
        480.0,
    )
}

fn picker(settings: &Settings, filter: &str, selected: Option<usize>, context: &ViewContext<Settings>) -> View {
    let search = TextBox::new()
        .text(filter)
        .placeholder_text(tr(S::PickerSearch))
        .automation_name(tr(S::PickerSearch))
        .on_text_changed(context.callback(|text: Rc<str>| Message::PickerFilter(text.to_string())));

    let Some(apps) = &settings.apps else {
        return StackPanel::new().spacing(12.0).min_width(440.0).children((search, ProgressRing::new().is_active(true), hint(tr(S::PickerLoading)))).into();
    };

    let matches = settings.picker_matches(filter);
    let status = if apps.is_empty() {
        tr(S::PickerFailed).to_owned()
    } else if matches.is_empty() {
        tr(S::PickerNoMatch).to_owned()
    } else {
        tr_with(S::PickerCount, matches.len())
    };

    let list = ListView::new()
        .selection_mode(ListViewSelectionMode::Single)
        .selected_index(selected)
        .items(matches.iter().map(|index| {
            let app = &apps[*index];
            let icon = settings.icons.get(&app.parsing_name).and_then(Option::as_ref);
            DataItem::new(app.parsing_name.as_str(), &app.name).content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(12.0)
                    .children((tile(icon, "\u{ECAA}", 28.0), TextBlock::new().text(&app.name).vertical_alignment(VerticalAlignment::Center))),
            )
        }))
        .height(360.0)
        .automation_name(tr(S::PickerColumnApp))
        .on_selection_changed(context.callback(Message::PickerSelected));

    StackPanel::new().spacing(8.0).min_width(440.0).children((search, list, hint(status))).into()
}

fn about() -> View {
    let version = package::version().map_or_else(|| tr(S::AboutVersionUnknown).to_owned(), |version| tr_with(S::AboutVersion, version));
    let identity = package::family_name().unwrap_or_else(|| tr(S::AboutUnpackaged).to_owned());
    let licence = std::fs::read_to_string(paths::sibling("LICENSE")).unwrap_or_default();

    let mut rows: Vec<View> = vec![body(tr(S::AboutTagline)).into(), hint(version).into(), hint(identity).is_text_selection_enabled(true).into()];
    if !licence.is_empty() {
        rows.push(scrolling(hint(licence).margin(Thickness::new(0.0, 0.0, 14.0, 0.0)), 220.0));
    }

    StackPanel::new().spacing(6.0).max_width(460.0).children(rows).into()
}

pub fn view(settings: &Settings, dialog: &Dialog, context: &ViewContext<Settings>) -> ContentDialog {
    let base = ContentDialog::new().is_open(true).on_closed(context.callback(Message::DialogClosed));
    let told = |text: &str| base.clone().title(tr(S::AppName)).content(body(text)).close_button_text(tr(S::Ok)).default_button(ContentDialogButton::Close);

    match dialog {
        Dialog::Tell(text) => told(text),

        Dialog::ConfirmClose => base
            .title(tr(S::AppName))
            .content(body(tr(S::SaveBeforeClosing)))
            .primary_button_text(tr(S::Save))
            .secondary_button_text(tr(S::Close))
            .close_button_text(tr(S::Cancel))
            .default_button(ContentDialogButton::Primary),

        // Advisory, so the safe button is the default and "Save anyway" has to be chosen.
        Dialog::Validation(problems) => base
            .title(tr(S::ValidationTitle))
            .content(body(problems.join("\n")))
            .primary_button_text(tr(S::ValidationContinue))
            .close_button_text(tr(S::Cancel))
            .default_button(ContentDialogButton::Close),

        Dialog::Rule { index, rule: draft, problem } => base
            .title(tr(if index.is_some() { S::PerAppEditAction } else { S::PerAppAdd }).trim_end_matches('…'))
            .content(rule(settings, &draft.process_name, *problem, context))
            .primary_button_text(tr(S::Ok))
            .close_button_text(tr(S::Cancel))
            .default_button(ContentDialogButton::Primary),

        Dialog::Entry { .. } => base
            .title(tr(S::PaletteAdd).trim_end_matches('…'))
            .content(entry(settings, context))
            .primary_button_text(tr(S::Ok))
            .close_button_text(tr(S::Cancel))
            .default_button(ContentDialogButton::Primary),

        Dialog::Picker { filter, selected, .. } => base
            .title(tr(S::PickerTitle))
            .content(picker(settings, filter, *selected, context))
            .primary_button_text(tr(S::PickerSelect))
            .is_primary_button_enabled(selected.is_some())
            .close_button_text(tr(S::Cancel))
            .default_button(ContentDialogButton::Primary),

        Dialog::ImportConfirm(_) => base
            .title(tr(S::ImportTitle))
            .content(body(tr(S::ImportConfirm)))
            .primary_button_text(tr(S::Ok))
            .close_button_text(tr(S::Cancel))
            .default_button(ContentDialogButton::Close),

        Dialog::About => base.title(tr(S::AboutTitle)).content(about()).close_button_text(tr(S::Close)).default_button(ContentDialogButton::Close),
    }
}
