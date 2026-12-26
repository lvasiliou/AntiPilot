//! The quick-launch palette: one key press, a short list, and the thing you wanted.
//!
//! Keyboard-first on purpose. The user has just pressed a key, so their hands are already in the
//! right place: 1-9 runs an entry outright, typing searches, Enter takes the selected match and
//! Esc leaves without doing anything. Clicking works too, but nothing here requires the mouse.

use crate::strings::{S, tr};
use crate::{apps, describe, notify, popup};
use antipilot_core::config::{ActionKind, AppConfig, KeyAction};
use antipilot_core::text::is_blank;
use antipilot_core::{log, press};
use std::cell::RefCell;
use std::collections::HashMap;
use windows::Win32::Foundation::HWND;
use windows_reactor::*;

const MAX_NUMBERED: usize = 9;
const MAX_VISIBLE_ROWS: usize = 8;

const WIDTH: f64 = 520.0;
const INSET: f64 = 12.0;
const SEARCH_HEIGHT: f64 = 40.0;
const ROW_HEIGHT: f64 = 48.0;
const ROW_GAP: f64 = 2.0;
const ICON_SIZE: f64 = 24.0;

thread_local! {
    /// What the window is opened with, and what it was closed on. The component has no other
    /// way to hand a result back to the code that ran it.
    static ENTRIES: RefCell<Vec<KeyAction>> = const { RefCell::new(Vec::new()) };
    static CHOSEN: RefCell<Option<KeyAction>> = const { RefCell::new(None) };
}

#[derive(Clone, Debug)]
pub enum Message {
    Nothing,
    Query(String),
    Move(isize),
    RunSelected,
    Run(usize),
    Dismiss,
    IconLoaded(String, Option<Vec<u8>>),
}

pub struct Palette {
    entries: Vec<KeyAction>,
    /// Indices into `entries` that match the query, in order.
    shown: Vec<usize>,
    query: String,
    selected: usize,
    scroll: usize,
    icons: HashMap<String, EncodedImage>,
    _tasks: Vec<ComponentTask>,
}

/// The indices of the entries whose description contains `query`, ignoring case.
fn matching(entries: &[KeyAction], query: &str) -> Vec<usize> {
    let needle = query.trim().to_lowercase();
    (0..entries.len()).filter(|&index| needle.is_empty() || describe::action(&entries[index]).to_lowercase().contains(&needle)).collect()
}

/// Where the first visible row has to be for `selected` to be on screen.
fn scroll_for(selected: usize, scroll: usize) -> usize {
    if selected < scroll {
        selected
    } else if selected >= scroll + MAX_VISIBLE_ROWS {
        selected + 1 - MAX_VISIBLE_ROWS
    } else {
        scroll
    }
}

/// What an entry runs, under its name: only when it has a name that says something else.
fn secondary_line(entry: &KeyAction) -> Option<String> {
    if is_blank(&entry.label) {
        return None;
    }

    let target = describe::target(entry);
    let unnamed = KeyAction { label: String::new(), ..entry.clone() };
    let description = if entry.kind == ActionKind::File && describe::is_url(&entry.path) { target.trim().to_owned() } else { describe::action(&unnamed) };
    (!description.is_empty() && description.to_lowercase() != entry.label.to_lowercase()).then_some(description)
}

impl Palette {
    fn apply_filter(&mut self) {
        self.shown = matching(&self.entries, &self.query);
        self.selected = 0;
        self.scroll = 0;
    }

    fn choose(&mut self, position: usize, context: &ComponentContext<Self>) {
        if let Some(&index) = self.shown.get(position) {
            CHOSEN.set(Some(self.entries[index].clone()));
            let _ = context.close_window();
        }
    }

    fn row(&self, position: usize, context: &ViewContext<Self>) -> View {
        let entry = &self.entries[self.shown[position]];
        let selected = position == self.selected;

        // The accent pill on the leading edge is how Windows 11 marks the selected item in a list.
        let pill = Border::new()
            .width(3.0)
            .height(18.0)
            .corner_radius(1.5)
            .background(if selected { Brush::Theme(ThemeBrush::Accent) } else { Brush::Solid(Color::transparent()) })
            .vertical_alignment(VerticalAlignment::Center);

        let icon: View = match self.icons.get(&entry.aumid).filter(|_| entry.kind == ActionKind::ShellApp) {
            Some(image) => Image::new().source_data(image.clone()).width(ICON_SIZE).height(ICON_SIZE).into(),
            None => FontIcon::new().glyph(describe::glyph(entry)).font_size(18.0).width(ICON_SIZE).opacity(0.72).into(),
        };

        let mut text: Vec<View> = vec![TextBlock::new().text(describe::action(entry)).text_trimming(TextTrimming::CharacterEllipsis).into()];
        if let Some(secondary) = secondary_line(entry) {
            text.push(TextBlock::new().text(secondary).font_size(12.0).opacity(0.72).text_trimming(TextTrimming::CharacterEllipsis).into());
        }

        // 1-9 only mean anything while nothing has been typed, so the hints go away when they
        // stop being true.
        let badge: View = if position < MAX_NUMBERED && self.query.is_empty() {
            Border::new()
                .width(26.0)
                .height(22.0)
                .corner_radius(4.0)
                .border_thickness(1.0)
                .border_brush(ThemeBrush::CardStroke)
                .background(ThemeBrush::CardBackground)
                .vertical_alignment(VerticalAlignment::Center)
                .content(
                    TextBlock::new()
                        .text((position + 1).to_string())
                        .font_size(12.0)
                        .opacity(0.72)
                        .horizontal_alignment(HorizontalAlignment::Center)
                        .vertical_alignment(VerticalAlignment::Center),
                )
                .into()
        } else {
            StackPanel::new().into()
        };

        let content = Grid::new().columns([GridLength::Auto, GridLength::Auto, GridLength::STAR, GridLength::Auto]).column_spacing(12.0).children((
            pill,
            Border::new().content(icon).grid_column(1).vertical_alignment(VerticalAlignment::Center),
            StackPanel::new().children(text).grid_column(2).vertical_alignment(VerticalAlignment::Center),
            Border::new().content(badge).grid_column(3).vertical_alignment(VerticalAlignment::Center),
        ));

        let button = Button::new()
            .content(content)
            .style(ButtonStyle::Subtle)
            .height(ROW_HEIGHT)
            .padding(Thickness::new(2.0, 0.0, 10.0, 0.0))
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .horizontal_content_alignment(HorizontalAlignment::Stretch)
            .automation_name(describe::action(entry))
            .on_click(context.callback(move |()| Message::Run(position)));

        Border::new()
            .corner_radius(4.0)
            .background(Brush::Solid(if selected { Color::argb(0x2E, 0x80, 0x80, 0x80) } else { Color::transparent() }))
            .content(button)
            .into()
    }
}

impl Component for Palette {
    type Input = ();
    type Message = Message;

    fn create(_input: &(), context: &ComponentContext<Self>) -> Self {
        let entries = ENTRIES.take();
        let sender = context.sender();
        let _ = context.run_window(move |window| {
            popup::dress(HWND(window.as_raw()), move || {
                let _ = sender.send(Message::Dismiss);
            });
            Message::Nothing
        });

        let mut wanted: Vec<String> = entries.iter().filter(|entry| entry.kind == ActionKind::ShellApp).map(|entry| entry.aumid.clone()).collect();
        wanted.sort();
        wanted.dedup();
        let tasks = wanted
            .into_iter()
            .map(|aumid| {
                context.spawn_background(move |_| {
                    let png = apps::icon_png(&aumid, 48);
                    Message::IconLoaded(aumid, png)
                })
            })
            .collect();

        let shown = matching(&entries, "");
        Self { entries, shown, query: String::new(), selected: 0, scroll: 0, icons: HashMap::new(), _tasks: tasks }
    }

    fn update(&mut self, message: Message, context: &ComponentContext<Self>) {
        match message {
            Message::Nothing => {}
            Message::Query(query) => {
                if query != self.query {
                    self.query = query;
                    self.apply_filter();
                }
            }
            Message::Move(delta) => {
                if !self.shown.is_empty() {
                    self.selected = self.selected.saturating_add_signed(delta).min(self.shown.len() - 1);
                    self.scroll = scroll_for(self.selected, self.scroll);
                }
            }
            Message::RunSelected => self.choose(self.selected, context),
            Message::Run(position) => self.choose(position, context),
            Message::Dismiss => {
                let _ = context.close_window();
            }
            Message::IconLoaded(aumid, png) => {
                if let Some(png) = png {
                    self.icons.insert(aumid, EncodedImage::new(png));
                }
            }
        }
    }

    fn view(&self, _input: &(), context: &mut ViewContext<Self>) -> View {
        let visible = self.shown.len().clamp(1, MAX_VISIBLE_ROWS);
        let height = INSET + SEARCH_HEIGHT + 8.0 + visible as f64 * (ROW_HEIGHT + ROW_GAP) - ROW_GAP + INSET;
        context.window_title(tr(S::PaletteWindowTitle));
        context.window_visuals(
            WindowVisuals::new().backdrop(SystemBackdrop::Acrylic).client_size(WIDTH, height).always_on_top(true).minimizable(false).maximizable(false),
        );

        let rows: Vec<View> = if self.shown.is_empty() {
            vec![
                TextBlock::new()
                    .text(tr(S::PaletteNoMatch))
                    .opacity(0.72)
                    .height(ROW_HEIGHT)
                    .padding(Thickness::xy(0.0, 14.0))
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .into(),
            ]
        } else {
            (self.scroll..self.shown.len().min(self.scroll + MAX_VISIBLE_ROWS)).map(|position| self.row(position, context)).collect()
        };

        let search = TextBox::new()
            .text(&self.query)
            .placeholder_text(tr(S::PaletteFilterPlaceholder))
            .height(SEARCH_HEIGHT)
            .automation_name(tr(S::PaletteFilterPlaceholder))
            .on_text_changed(context.callback(|text: std::rc::Rc<str>| Message::Query(text.to_string())));

        // Taken on the way down to the search box, so the box never sees the keys that drive the list.
        let sender = context.sender();
        let numbered = self.query.is_empty();
        let keys = RoutedCallback::new(move |key: KeyEventInfo| {
            let plain = !key.modifiers.contains(InputModifiers::CONTROL) && !key.modifiers.contains(InputModifiers::ALT) && !key.modifiers.contains(InputModifiers::SHIFT);
            let code = key.key.0 as usize;
            let message = match key.key {
                VirtualKey::ESCAPE => Message::Dismiss,
                VirtualKey::ENTER => Message::RunSelected,
                VirtualKey::DOWN => Message::Move(1),
                VirtualKey::UP => Message::Move(-1),
                _ if numbered && plain && (0x31..=0x39).contains(&code) => Message::Run(code - 0x31),
                _ if numbered && plain && (0x61..=0x69).contains(&code) => Message::Run(code - 0x61),
                _ => return false,
            };

            let _ = sender.send(message);
            true
        });

        Border::new()
            .padding(INSET)
            .on_preview_key_down(keys)
            .content(StackPanel::new().spacing(8.0).children((search, StackPanel::new().spacing(ROW_GAP).children(rows))))
            .into()
    }
}

/// Opens the palette for the entries in `config`, and runs whatever is chosen once it has closed.
pub fn show(config: AppConfig) {
    // A palette entry that opens the palette would recurse; drop those rather than police it later.
    let entries: Vec<KeyAction> = config.palette.iter().filter(|action| action.is_configured() && action.kind != ActionKind::Palette).cloned().collect();
    if entries.is_empty() {
        log::write("Palette requested but no entries are configured.");
        notify::show(tr(S::PaletteShort), tr(S::PaletteEmptyWarning));
        return;
    }

    ENTRIES.set(entries);
    if let Err(error) = App::run_component::<Palette>(()) {
        log::write(format!("The palette could not start: {error}"));
        return;
    }

    if let Some(action) = CHOSEN.take() {
        log::write(format!("Palette entry chosen: {}", describe::action(&action)));
        if let Err(failure) = press::perform(&action) {
            log::write(format!("Action '{}' failed: {failure}", action.kind.name()));
            notify::failure(&failure);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(label: &str) -> KeyAction {
        KeyAction { label: label.to_owned(), ..KeyAction::of(ActionKind::MenuKey) }
    }

    #[test]
    fn an_empty_query_shows_everything_in_order() {
        let entries = [named("Mail"), named("Notes")];
        assert_eq!(matching(&entries, "  "), [0, 1]);
    }

    #[test]
    fn filtering_ignores_case() {
        let entries = [named("Mail"), named("Notes"), named("Terminal")];
        assert_eq!(matching(&entries, "NO"), [1]);
        assert_eq!(matching(&entries, "zzz"), Vec::<usize>::new());
    }

    #[test]
    fn the_selection_stays_on_screen() {
        assert_eq!(scroll_for(0, 0), 0);
        assert_eq!(scroll_for(7, 0), 0);
        assert_eq!(scroll_for(8, 0), 1);
        assert_eq!(scroll_for(2, 5), 2);
    }
}
