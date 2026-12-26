//! The look the Store screenshots are taken in, for debug builds only.
//!
//! A screenshot wants two things an unpackaged build on a developer's machine does not give:
//! the light theme whatever the settings say, and the status an installed copy shows once the
//! key points at it, rather than the note that this is a debug build. Setting
//! `ANTIPILOT_SHOWCASE` asks for both. A release build never looks at it.

use antipilot_core::config::Theme;

pub fn on() -> bool {
    cfg!(debug_assertions) && std::env::var_os("ANTIPILOT_SHOWCASE").is_some()
}

/// The theme to use, given the one the settings ask for.
pub fn theme(chosen: Theme) -> Theme {
    if on() { Theme::Light } else { chosen }
}
