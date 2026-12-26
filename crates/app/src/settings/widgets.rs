//! The few building blocks every page is made of.

use windows_reactor::*;

/// Secondary text: the quieter line under a control that says what it will and will not do.
pub fn hint(text: impl AsRef<str>) -> TextBlock {
    TextBlock::new().text(text).font_size(12.0).opacity(0.72).text_wrapping(TextWrapping::Wrap)
}

pub fn body(text: impl AsRef<str>) -> TextBlock {
    TextBlock::new().text(text).text_wrapping(TextWrapping::Wrap)
}

/// The label above a field.
pub fn caption(text: impl AsRef<str>) -> TextBlock {
    body(text).margin(Thickness::new(0.0, 12.0, 0.0, 4.0))
}

pub fn group_header(text: impl AsRef<str>) -> TextBlock {
    TextBlock::new().text(text).font_weight(FontWeight::SEMI_BOLD)
}

/// The rounded surface Windows 11 Settings puts content on.
pub fn card(content: impl Into<View>) -> Border {
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(1.0)
        .corner_radius(8.0)
        .content(content)
}

fn card_row(glyph: &str, title: impl AsRef<str>, description: Option<&str>, action: impl Into<View>) -> Grid {
    let mut text = vec![body(title).into()];
    if let Some(description) = description {
        text.push(hint(description).into());
    }

    Grid::new().columns([GridLength::Auto, GridLength::STAR, GridLength::Auto]).column_spacing(14.0).children((
        FontIcon::new().glyph(glyph).font_size(18.0).vertical_alignment(VerticalAlignment::Center),
        StackPanel::new().spacing(2.0).children(text).grid_column(1).vertical_alignment(VerticalAlignment::Center),
        Border::new().content(action).grid_column(2).vertical_alignment(VerticalAlignment::Center),
    ))
}

/// The Windows 11 settings row: icon, title, description, and a control on the right.
pub fn settings_card(glyph: &str, title: impl AsRef<str>, description: Option<&str>, action: impl Into<View>) -> View {
    card(card_row(glyph, title, description, action)).padding(Thickness::xy(16.0, 12.0)).min_height(60.0).into()
}

/// A settings row that is a link: the whole card is the button.
pub fn link_card(glyph: &str, title: &str, description: &str, on_click: Callback<()>) -> View {
    let chevron = FontIcon::new().glyph("\u{E76C}").font_size(12.0);
    Button::new()
        .content(card_row(glyph, title, Some(description), chevron))
        .padding(Thickness::xy(16.0, 12.0))
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(HorizontalAlignment::Stretch)
        .automation_name(title)
        .on_click(on_click)
        .into()
}

/// A click handler that sends one message.
pub fn click(context: &ViewContext<super::Settings>, message: impl Fn() -> super::Message + 'static) -> Callback<()> {
    context.callback(move |()| message())
}

/// The title at the top of a page, with the line under it that says what the page is for.
pub fn page_header(title: &str, subtitle: Option<&str>) -> View {
    let mut rows: Vec<View> = vec![TextBlock::new().text(title).font_size(28.0).font_weight(FontWeight::SEMI_BOLD).into()];
    if let Some(subtitle) = subtitle {
        rows.push(body(subtitle).opacity(0.72).into());
    }

    StackPanel::new().spacing(6.0).margin(Thickness::new(2.0, 0.0, 0.0, 16.0)).children(rows).into()
}

/// A button that is only a glyph. The name is what a screen reader says, since there is no text.
pub fn icon_button(glyph: &str, name: &str, enabled: bool, on_click: Callback<()>) -> View {
    Button::new()
        .content(FontIcon::new().glyph(glyph).font_size(14.0))
        .style(ButtonStyle::Subtle)
        .width(36.0)
        .height(32.0)
        .padding(0.0)
        .is_enabled(enabled)
        .automation_name(name)
        .on_click(on_click)
        .into()
}

/// An app's own icon when it has been drawn, otherwise a glyph on a quiet tile of the same size.
pub fn tile(icon: Option<&EncodedImage>, glyph: &str, size: f64) -> View {
    match icon {
        Some(icon) => Image::new().source_data(icon.clone()).width(size).height(size).vertical_alignment(VerticalAlignment::Center).into(),
        None => Border::new()
            .width(size)
            .height(size)
            .corner_radius(6.0)
            .background(ThemeBrush::CardBackground)
            .border_brush(ThemeBrush::CardStroke)
            .border_thickness(1.0)
            .vertical_alignment(VerticalAlignment::Center)
            .content(
                FontIcon::new()
                    .glyph(glyph)
                    .font_size(size * 0.5)
                    .opacity(0.8)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center),
            )
            .into(),
    }
}

/// How the line next to a [`status_badge`] should be read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Neutral,
    Attention,
}

/// A glyph in a filled circle: accent when all is well, the system's critical colour when
/// something wants doing, and no colour at all for a plain fact.
pub fn status_badge(tone: Tone) -> View {
    let (glyph, fill, ink): (&str, ThemeBrush, Option<ThemeBrush>) = match tone {
        Tone::Good => ("\u{E73E}", ThemeBrush::Accent, Some(ThemeBrush::SolidBackground)),
        Tone::Neutral => ("\u{E946}", ThemeBrush::CardBackground, None),
        Tone::Attention => ("\u{E7BA}", ThemeBrush::SystemCriticalBackground, Some(ThemeBrush::SystemCritical)),
    };

    let icon = FontIcon::new().glyph(glyph).font_size(14.0).horizontal_alignment(HorizontalAlignment::Center).vertical_alignment(VerticalAlignment::Center);
    Border::new()
        .width(28.0)
        .height(28.0)
        .corner_radius(14.0)
        .background(fill)
        .vertical_alignment(VerticalAlignment::Center)
        .content(match ink {
            Some(ink) => icon.foreground(ink),
            None => icon,
        })
        .into()
}

/// A hairline between two regions of the window.
pub fn divider() -> Border {
    Border::new().height(1.0).background(ThemeBrush::CardStroke)
}
