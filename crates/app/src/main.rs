//! Every window of AntiPilot: settings, the palette, the tray icon and failure notifications.
//!
//! The key itself is `AntiPilot.Key.exe`, which shows nothing and starts this only when a
//! window is needed.

#![windows_subsystem = "windows"]

mod apps;
mod caption;
mod describe;
mod file_dialog;
mod key_status;
mod notify;
mod package;
mod palette;
mod png;
mod popup;
mod registry;
mod settings;
mod shell_icon;
mod showcase;
mod single_instance;
mod startup;
mod strings;
mod theme;
mod menu_look;
mod mirror;
mod tray;
mod validate;

use antipilot_core::config::AppConfig;
use antipilot_core::text::ends_with_ignore_case;
use antipilot_core::{activation, log};

#[derive(Debug, PartialEq, Eq)]
enum Role {
    Settings,
    Tray,
    Palette,
    /// A failure to report, on behalf of the key path.
    Notify(String),
    /// Something that happened and cannot be seen, on behalf of the key path: by its name.
    Say(String),
}

/// Which part of the app this process is. Arguments win over the identity the process was
/// activated under, because the key path starts this as a plain child, and a child inherits the
/// key entry's identity.
fn role(arguments: &[String], aumid: &str) -> Role {
    let has = |name: &str| arguments.iter().any(|argument| argument.eq_ignore_ascii_case(&format!("--{name}")) || argument.eq_ignore_ascii_case(&format!("/{name}")));

    if has("settings") {
        return Role::Settings;
    }

    if has("tray") {
        return Role::Tray;
    }

    if has("palette") {
        return Role::Palette;
    }

    if has("say") {
        let what = arguments.iter().skip_while(|argument| !argument.eq_ignore_ascii_case("--say") && !argument.eq_ignore_ascii_case("/say")).nth(1);
        return Role::Say(what.cloned().unwrap_or_default());
    }

    if has("notify") {
        let text: Vec<&str> = arguments
            .iter()
            .skip_while(|argument| !argument.eq_ignore_ascii_case("--notify") && !argument.eq_ignore_ascii_case("/notify"))
            .skip(1)
            .map(String::as_str)
            .collect();
        return Role::Notify(text.join(" "));
    }

    // The package's <Application> entries share this executable, so the identity says which one
    // the user (or Windows) started.
    if ends_with_ignore_case(aumid, "!Tray") { Role::Tray } else { Role::Settings }
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let config = AppConfig::load();
    strings::select(&config.language);
    match role(&arguments, &activation::current_aumid()) {
        Role::Settings => {
            let Some(_only) = single_instance::claim_or_focus() else { return };
            if let Err(error) = settings::run() {
                log::write(format!("The settings window could not start: {error}"));
            }
        }
        Role::Tray => tray::run(),
        Role::Palette => palette::show(config),
        Role::Notify(text) => notify::failure(&text),
        Role::Say(what) => match what.as_str() {
            "mic-muted" => notify::show(strings::tr(strings::S::AppName), strings::tr(strings::S::MicMuted)),
            "mic-on" => notify::show(strings::tr(strings::S::AppName), strings::tr(strings::S::MicUnmuted)),
            other => log::write(format!("Asked to say '{other}', which is not something this version knows.")),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{Role, role};

    fn arguments(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn no_arguments_and_no_identity_is_settings() {
        assert_eq!(role(&[], ""), Role::Settings);
    }

    #[test]
    fn identity_picks_the_tray() {
        assert_eq!(role(&[], "Family_abc!Tray"), Role::Tray);
        assert_eq!(role(&[], "Family_abc!Settings"), Role::Settings);
    }

    #[test]
    fn arguments_win_over_identity() {
        assert_eq!(role(&arguments(&["--palette"]), "Family_abc!Tray"), Role::Palette);
        assert_eq!(role(&arguments(&["/SETTINGS"]), "Family_abc!Tray"), Role::Settings);
    }

    #[test]
    fn say_takes_the_name_after_the_flag() {
        assert_eq!(role(&arguments(&["--say", "mic-muted"]), "Family_abc!AntiPilot"), Role::Say("mic-muted".to_owned()));
    }

    #[test]
    fn notify_takes_everything_after_the_flag() {
        assert_eq!(role(&arguments(&["--notify", "could", "not start"]), ""), Role::Notify("could not start".to_owned()));
    }
}
