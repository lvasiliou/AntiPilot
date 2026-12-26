//! The theme the user chose, in the terms each kind of window understands.

use crate::{registry, showcase};
use antipilot_core::config::Theme;
use windows_reactor::WindowTheme;

const PERSONALIZE: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";

/// For a WinUI window.
pub fn window(chosen: Theme) -> WindowTheme {
    match showcase::theme(chosen) {
        Theme::System => WindowTheme::System,
        Theme::Light => WindowTheme::Light,
        Theme::Dark => WindowTheme::Dark,
    }
}

/// Whether `chosen` comes out dark: its own answer, or for "same as Windows" what Windows says
/// apps should be.
pub fn is_dark(chosen: Theme) -> bool {
    match showcase::theme(chosen) {
        Theme::System => registry::read_dword(PERSONALIZE, "AppsUseLightTheme") == Some(0),
        Theme::Light => false,
        Theme::Dark => true,
    }
}
