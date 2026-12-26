//! What the Copilot key currently points at, and the way to the Windows setting that decides it.

use crate::strings::S;
use crate::{package, registry};
use antipilot_core::{launch, log};

const BRANDED_KEY: &str = "Software\\Microsoft\\Windows\\Shell\\BrandedKey";

/// The one line the status card shows.
pub fn describe() -> S {
    if crate::showcase::on() {
        return S::StatusActive;
    }

    let Some(own) = package::aumid_of("AntiPilot") else { return S::StatusUnpackaged };

    let choice = registry::read_string(BRANDED_KEY, "BrandedKeyChoiceType").unwrap_or_default();
    let points_at_an_app = choice.eq_ignore_ascii_case("App") || choice.eq_ignore_ascii_case("AppEnforcedByPolicy");
    let chosen = registry::read_string(BRANDED_KEY, "AppAumid").unwrap_or_default();

    if points_at_an_app && chosen.eq_ignore_ascii_case(&own) {
        S::StatusActive
    } else if choice.eq_ignore_ascii_case("Search") {
        S::StatusSearch
    } else if points_at_an_app {
        S::StatusOtherApp
    } else {
        S::StatusDefault
    }
}

/// Opens Windows Settings on the Copilot key dropdown: the deep link straight to it, then the
/// page it sits on, then where it used to live.
pub fn open_windows_settings() {
    for uri in ["ms-settings:personalization-textinput-copilot-hardwarekey", "ms-settings:keyboard", "ms-settings:personalization-textinput"] {
        if launch::open(uri) {
            return;
        }

        log::write(format!("Could not open {uri}"));
    }
}
