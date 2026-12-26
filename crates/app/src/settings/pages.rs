//! The window: title, key status, navigation, the five pages, the commit buttons.

use super::editor::{self, Options};
use super::widgets::{body, card, click, divider, group_header, hint, icon_button, link_card, page_header, settings_card, status_badge, tile, Tone};
use super::{Message, Page, Settings, Slot};
use crate::describe;
use crate::startup::Availability;
use crate::strings::{self, S, tr, tr_with};
use antipilot_core::config::{ActionKind, AppConfig, KeyAction, Theme};
use std::rc::Rc;
use windows_reactor::*;

fn scrolling(content: impl Into<View>) -> View {
    // Room under the last card, so nothing sits against the buttons at the foot of the window.
    let content = Border::new().content(content).padding(Thickness::new(0.0, 0.0, 0.0, 24.0));
    ScrollViewer::new().vertical_scroll_bar_visibility(ScrollBarVisibility::Auto).content(content).into()
}

fn single(settings: &Settings, context: &ViewContext<Settings>) -> View {
    let options = Options { slot: Slot::Tap, allow_palette: true, nothing_hint: S::NothingHintTap, wide: true };
    scrolling(StackPanel::new().spacing(4.0).children((
        page_header(tr(S::TabSinglePress), Some(tr(S::SettingsTagline))),
        editor::view(settings, &settings.config.tap, &options, context),
    )))
}

fn double(settings: &Settings, context: &ViewContext<Settings>) -> View {
    let config = &settings.config;
    let toggle = ToggleSwitch::new()
        .is_on(config.double_tap_enabled)
        .on_content("")
        .off_content("")
        .automation_name(tr(S::DoubleTapEnable))
        .on_toggled(context.callback(Message::DoubleTapEnabled));

    let slider = Slider::new()
        .minimum(f64::from(AppConfig::MIN_DOUBLE_TAP_WINDOW_MS))
        .maximum(f64::from(AppConfig::MAX_DOUBLE_TAP_WINDOW_MS))
        .step_frequency(50.0)
        .value(f64::from(config.double_tap_window_ms))
        .width(240.0)
        .is_enabled(config.double_tap_enabled)
        .automation_name(tr(S::DoubleTapWindow))
        .on_value_changed(context.callback(Message::DoubleTapWindow));

    let window = tr_with(S::DoubleTapMilliseconds, config.double_tap_window_ms);

    // The cost of the feature, stated where it is switched on.
    let cost = if config.double_tap_enabled { tr_with(S::DoubleTapCostWarning, config.double_tap_window_ms) } else { tr(S::DoubleTapDisabledHint).to_owned() };

    let mut rows: Vec<View> = vec![
        page_header(tr(S::TabDoublePress), None),
        settings_card("\u{E916}", tr(S::DoubleTapEnable), Some(tr(S::DoubleTapEnableDescription)), toggle),
        settings_card("\u{E823}", tr(S::DoubleTapWindow), Some(&window), slider),
        hint(cost).margin(Thickness::new(2.0, 8.0, 2.0, 12.0)).into(),
    ];

    if config.double_tap_enabled {
        let options = Options { slot: Slot::DoubleTap, allow_palette: true, nothing_hint: S::NothingHintDouble, wide: true };
        rows.push(editor::view(settings, &config.double_tap, &options, context));
    }

    scrolling(StackPanel::new().spacing(4.0).children(rows))
}

fn long(settings: &Settings, context: &ViewContext<Settings>) -> View {
    let config = &settings.config;
    let toggle = ToggleSwitch::new()
        .is_on(config.long_press_enabled)
        .on_content("")
        .off_content("")
        .automation_name(tr(S::LongPressEnable))
        .on_toggled(context.callback(Message::LongPressEnabled));

    let slider = Slider::new()
        .minimum(f64::from(AppConfig::MIN_LONG_PRESS_MS))
        .maximum(f64::from(AppConfig::MAX_LONG_PRESS_MS))
        .step_frequency(50.0)
        .value(f64::from(config.long_press_ms))
        .width(240.0)
        .is_enabled(config.long_press_enabled)
        .automation_name(tr(S::LongPressThreshold))
        .on_value_changed(context.callback(Message::LongPressTime));

    let held = tr_with(S::DoubleTapMilliseconds, config.long_press_ms);

    // The cost of the feature, stated where it is switched on.
    let cost = tr(if config.long_press_enabled { S::LongPressCostWarning } else { S::LongPressDisabledHint });

    let mut rows: Vec<View> = vec![
        page_header(tr(S::TabLongPress), None),
        settings_card("\u{E7C9}", tr(S::LongPressEnable), Some(tr(S::LongPressEnableDescription)), toggle),
        settings_card("\u{E823}", tr(S::LongPressThreshold), Some(&held), slider),
        hint(cost).margin(Thickness::new(2.0, 8.0, 2.0, 12.0)).into(),
    ];

    if config.long_press_enabled {
        let options = Options { slot: Slot::LongPress, allow_palette: true, nothing_hint: S::NothingHintLong, wide: true };
        rows.push(editor::view(settings, &config.long_press, &options, context));
    }

    scrolling(StackPanel::new().spacing(4.0).children(rows))
}

/// A card for a list that has nothing in it yet: what that means, and the way to change it.
fn empty_state(glyph: &str, text: &str, add: View) -> View {
    card(
        StackPanel::new().spacing(14.0).horizontal_alignment(HorizontalAlignment::Center).vertical_alignment(VerticalAlignment::Center).children((
            FontIcon::new().glyph(glyph).font_size(36.0).opacity(0.5).horizontal_alignment(HorizontalAlignment::Center),
            body(text).opacity(0.72).text_alignment(TextAlignment::Center),
            Border::new().content(add).horizontal_alignment(HorizontalAlignment::Center),
        )),
    )
    .padding(Thickness::xy(24.0, 40.0))
    .into()
}

fn add_button(text: &str, accent: bool, on_click: Callback<()>) -> View {
    let content = StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((FontIcon::new().glyph("\u{E710}").font_size(12.0), text));
    let button = Button::new().content(content).automation_name(text).on_click(on_click);
    if accent { button.style(ButtonStyle::Accent).into() } else { button.into() }
}

/// One thing in a list, as a card: what it is on the left, what can be done to it on the right.
fn item_card(leading: Vec<View>, title: &str, subtitle: &str, actions: Vec<View>) -> View {
    let mut text: Vec<View> = vec![TextBlock::new().text(title).text_trimming(TextTrimming::CharacterEllipsis).into()];
    if !subtitle.is_empty() && subtitle != title {
        text.push(TextBlock::new().text(subtitle).font_size(12.0).opacity(0.72).text_trimming(TextTrimming::CharacterEllipsis).into());
    }

    card(Grid::new().columns([GridLength::Auto, GridLength::STAR, GridLength::Auto]).column_spacing(14.0).children((
        StackPanel::new().orientation(Orientation::Horizontal).spacing(12.0).vertical_alignment(VerticalAlignment::Center).children(leading),
        StackPanel::new().spacing(2.0).grid_column(1).vertical_alignment(VerticalAlignment::Center).children(text),
        StackPanel::new().orientation(Orientation::Horizontal).spacing(2.0).grid_column(2).vertical_alignment(VerticalAlignment::Center).children(actions),
    )))
    .padding(Thickness::new(16.0, 10.0, 8.0, 10.0))
    .min_height(60.0)
    .into()
}

fn action_tile(settings: &Settings, action: &KeyAction) -> View {
    let icon = Some(action).filter(|action| action.kind == ActionKind::ShellApp).and_then(|action| settings.icons.get(&action.aumid)).and_then(Option::as_ref);
    tile(icon, describe::glyph(action), 32.0)
}

/// The cards of a list page under their heading, with the way to add another at the end.
fn list_page(title: &str, intro: &str, option: Option<View>, cards: Vec<View>, empty: (&str, &str), add: (&str, Callback<()>)) -> View {
    let mut rows = vec![page_header(title, Some(intro))];
    rows.extend(option);
    if cards.is_empty() {
        rows.push(empty_state(empty.0, empty.1, add_button(add.0, true, add.1)));
    } else {
        rows.extend(cards);
        rows.push(Border::new().content(add_button(add.0, false, add.1)).horizontal_alignment(HorizontalAlignment::Left).margin(Thickness::new(0.0, 8.0, 0.0, 0.0)).into());
    }

    scrolling(StackPanel::new().spacing(4.0).children(rows))
}

fn rules(settings: &Settings, context: &ViewContext<Settings>) -> View {
    let cards = settings
        .config
        .app_rules
        .iter()
        .enumerate()
        .map(|(index, rule)| {
            let actions = vec![
                icon_button("\u{E70F}", &format!("{}: {}", tr(S::Edit), rule.process_name), true, click(context, move || Message::RuleEdit(index))),
                icon_button("\u{E74D}", &format!("{}: {}", tr(S::Remove), rule.process_name), true, click(context, move || Message::RuleRemove(index))),
            ];
            item_card(vec![action_tile(settings, &rule.action)], &rule.process_name, &describe::action(&rule.action), actions)
        })
        .collect();

    list_page(tr(S::TabPerApp), tr(S::PerAppIntro), None, cards, ("\u{ECAA}", tr(S::PerAppNoRules)), (tr(S::PerAppAdd), click(context, || Message::RuleAdd)))
}

fn palette(settings: &Settings, context: &ViewContext<Settings>) -> View {
    let entries = &settings.config.palette;
    let cards = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let name = describe::action(entry);

            // Only the first nine can be run by number, so only they show one.
            let number = TextBlock::new()
                .text(if index < 9 { (index + 1).to_string() } else { String::new() })
                .width(16.0)
                .opacity(0.72)
                .text_alignment(TextAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center);

            let actions = vec![
                icon_button("\u{E70E}", &format!("{}: {name}", tr(S::PaletteMoveUp)), index > 0, click(context, move || Message::EntryMove(index, -1))),
                icon_button("\u{E70D}", &format!("{}: {name}", tr(S::PaletteMoveDown)), index + 1 < entries.len(), click(context, move || Message::EntryMove(index, 1))),
                icon_button("\u{E70F}", &format!("{}: {name}", tr(S::Edit)), true, click(context, move || Message::EntryEdit(index))),
                icon_button("\u{E74D}", &format!("{}: {name}", tr(S::Remove)), true, click(context, move || Message::EntryRemove(index))),
            ];
            item_card(vec![number.into(), action_tile(settings, entry)], &name, &describe::target(entry), actions)
        })
        .collect();

    let most_used = ToggleSwitch::new()
        .is_on(settings.config.palette_most_used_first)
        .on_content("")
        .off_content("")
        .automation_name(tr(S::PaletteMostUsed))
        .on_toggled(context.callback(Message::PaletteMostUsedFirst));
    let option = Border::new()
        .margin(Thickness::new(0.0, 0.0, 0.0, 8.0))
        .content(settings_card("\u{E8CB}", tr(S::PaletteMostUsed), Some(tr(S::PaletteMostUsedDescription)), most_used));

    list_page(tr(S::TabPalette), tr(S::PaletteIntro), Some(option.into()), cards, ("\u{E71D}", tr(S::PaletteNoEntries)), (tr(S::PaletteAdd), click(context, || Message::EntryAdd)))
}

fn general(settings: &Settings, context: &ViewContext<Settings>) -> View {
    // Three states share one switch: unavailable and blocked say why in the title instead.
    let startup_title = match settings.startup {
        Availability::Unavailable => S::TrayNeedsInstall,
        Availability::BlockedByUser => S::TrayBlocked,
        Availability::On | Availability::Off => S::ShowTrayAndStart,
    };

    let startup = ToggleSwitch::new()
        .is_on(settings.startup == Availability::On)
        .is_enabled(matches!(settings.startup, Availability::On | Availability::Off))
        .on_content("")
        .off_content("")
        .automation_name(tr(startup_title))
        .on_toggled(context.callback(Message::Startup));

    let languages: Vec<String> = std::iter::once(tr(S::LanguageSystem).to_owned()).chain(strings::LANGUAGES.iter().map(|(_, name)| (*name).to_owned())).collect();
    let pinned = strings::LANGUAGES.iter().position(|(tag, _)| tag.eq_ignore_ascii_case(&settings.config.language)).map_or(0, |index| index + 1);
    let language = ComboBox::new()
        .items_source(languages)
        .selected_index(Some(pinned))
        .min_width(190.0)
        .automation_name(tr(S::Language))
        .on_selection_changed(context.callback(Message::Language));

    let theme = ComboBox::new()
        .items_source(vec![tr(S::LanguageSystem).to_owned(), tr(S::ThemeLight).to_owned(), tr(S::ThemeDark).to_owned()])
        .selected_index(Theme::ALL.iter().position(|theme| *theme == settings.config.theme))
        .min_width(190.0)
        .automation_name(tr(S::Theme))
        .on_selection_changed(context.callback(Message::Theme));

    let spaced = |header: TextBlock| -> View { header.margin(Thickness::new(2.0, 20.0, 0.0, 6.0)).into() };

    scrolling(StackPanel::new().spacing(4.0).children(vec![
        page_header(tr(S::TabGeneral), None),
        group_header(tr(S::GeneralGroupBehaviour)).margin(Thickness::new(2.0, 0.0, 0.0, 6.0)).into(),
        settings_card("\u{EA8F}", tr(startup_title), Some(tr(S::TrayDescription)), startup),
        settings_card("\u{F2B7}", tr(S::Language), Some(tr(S::LanguageRestartHint)), language),
        settings_card("\u{E790}", tr(S::Theme), None, theme),
        spaced(group_header(tr(S::GeneralGroupTransfer))),
        link_card("\u{EDE1}", tr(S::ExportButton), tr(S::ExportTitle), click(context, || Message::Export)),
        link_card("\u{E8B5}", tr(S::ImportButton), tr(S::ImportTitle), click(context, || Message::Import)),
        spaced(group_header(tr(S::GeneralGroupAbout))),
        link_card("\u{E7C3}", tr(S::OpenLog), tr(S::OpenLogDescription), click(context, || Message::OpenLog)),
        link_card("\u{E946}", tr(S::About), tr(S::AboutTagline), click(context, || Message::About)),
    ]))
}

/// Whether the key is pointed here. Good news is a quiet line at the foot of the pane; anything
/// else goes above the page, with the button that fixes it.
fn key_is_ours(status: S) -> bool {
    matches!(status, S::StatusActive)
}

pub fn window(settings: &Settings, context: &ViewContext<Settings>) -> View {
    let item = |page: Page, glyph: &str, title: S| {
        NavigationViewItem::new().tag(page.tag()).content(tr(title)).icon(Icon::font(glyph)).is_selected(settings.page == page)
    };

    let page = match settings.page {
        Page::Single => single(settings, context),
        Page::Double => double(settings, context),
        Page::Long => long(settings, context),
        Page::Rules => rules(settings, context),
        Page::Palette => palette(settings, context),
        Page::General => general(settings, context),
    };

    let open_windows_settings = click(context, || Message::OpenWindowsSettings);
    let good = key_is_ours(settings.status);

    let mut content: Vec<View> = Vec::new();
    if !good {
        content.push(
            card(Grid::new().columns([GridLength::Auto, GridLength::STAR, GridLength::Auto]).column_spacing(14.0).children((
                status_badge(if settings.status == S::StatusUnpackaged { Tone::Neutral } else { Tone::Attention }),
                body(tr(settings.status)).grid_column(1).vertical_alignment(VerticalAlignment::Center),
                Button::new().content(tr(S::OpenWindowsSettings)).grid_column(2).vertical_alignment(VerticalAlignment::Center).on_click(open_windows_settings.clone()),
            )))
            .padding(Thickness::xy(16.0, 12.0))
            .margin(Thickness::new(0.0, 0.0, 24.0, 16.0))
            .into(),
        );
    }

    content.push(Border::new().content(page).padding(Thickness::new(0.0, 0.0, 24.0, 0.0)).grid_row(1).into());

    let test = Button::new()
        .content(StackPanel::new().orientation(Orientation::Horizontal).spacing(8.0).children((FontIcon::new().glyph("\u{E768}").font_size(14.0), tr(S::TestIt))))
        .horizontal_alignment(HorizontalAlignment::Left)
        .automation_name(tr(S::TestIt))
        .on_click(click(context, || Message::Test));

    let footer = StackPanel::new().grid_row(2).children((
        divider(),
        Grid::new().columns([GridLength::STAR, GridLength::Auto, GridLength::Auto]).column_spacing(8.0).margin(Thickness::new(0.0, 14.0, 24.0, 16.0)).children((
            test,
            Button::new().content(tr(S::Cancel)).min_width(96.0).grid_column(1).on_click(click(context, || Message::Cancel)),
            Button::new().content(tr(S::Save)).min_width(96.0).grid_column(2).style(ButtonStyle::Accent).on_click(click(context, || Message::Save)),
        )),
    ));
    content.push(footer.into());

    let brand = StackPanel::new().orientation(Orientation::Horizontal).spacing(12.0).margin(Thickness::new(16.0, 8.0, 12.0, 12.0)).children((
        Image::new().source_data(EncodedImage::new(crate::shell_icon::LOGO_48.to_vec())).width(28.0).height(28.0),
        TextBlock::new().text(tr(S::AppName)).font_size(18.0).font_weight(FontWeight::SEMI_BOLD).vertical_alignment(VerticalAlignment::Center),
    ));

    let mut navigation = NavigationView::new()
        .pane_display_mode(NavigationViewPaneDisplayMode::Left)
        .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
        .is_settings_visible(false)
        .is_pane_toggle_button_visible(false)
        .open_pane_length(240.0)
        .pane_header(brand)
        .menu_items((
            item(Page::Single, "\u{E765}", S::TabSinglePress),
            item(Page::Double, "\u{E916}", S::TabDoublePress),
            item(Page::Long, "\u{E7C9}", S::TabLongPress),
            item(Page::Rules, "\u{ECAA}", S::TabPerApp),
            item(Page::Palette, "\u{E71D}", S::TabPalette),
            item(Page::General, "\u{E713}", S::TabGeneral),
        ))
        .content(Grid::new().rows([GridLength::Auto, GridLength::STAR, GridLength::Auto]).margin(Thickness::new(28.0, 20.0, 0.0, 0.0)).children(content))
        .on_selected_tag_changed(context.callback(|tag: Option<Rc<str>>| Message::Navigate(tag.map(|tag| tag.to_string()))));

    if good {
        navigation = navigation.pane_footer(
            StackPanel::new().spacing(6.0).margin(Thickness::new(16.0, 8.0, 12.0, 16.0)).children((
                Grid::new().columns([GridLength::Auto, GridLength::STAR]).column_spacing(10.0).children((
                    status_badge(Tone::Good),
                    hint(tr(settings.status)).grid_column(1).vertical_alignment(VerticalAlignment::Center),
                )),
                // Wrapped: in half the languages this is wider than the pane.
                HyperlinkButton::new()
                    .content(TextBlock::new().text(tr(S::OpenWindowsSettings)).text_wrapping(TextWrapping::Wrap))
                    .automation_name(tr(S::OpenWindowsSettings))
                    .horizontal_alignment(HorizontalAlignment::Left)
                    .on_click(open_windows_settings),
            )),
        );
    }

    navigation.into()
}
