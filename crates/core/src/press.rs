//! One press of the key, from "which state is this" to "done".

use crate::config::{ActionKind, AppConfig, KeyAction, KeyPressOutcome, LaunchBehaviour};
use crate::hotkey::Hotkey;
use crate::tap::{self, Press};
use crate::text::{ends_with_ignore_case, expand_environment};
use crate::hold::{self, Hold};
use crate::{activation, focus, input, launch, log, system};

/// Carries out a configured action. `Err` is what went wrong, in words fit to show the user.
pub fn perform(action: &KeyAction) -> Result<(), String> {
    match action.kind {
        ActionKind::None => Ok(()),

        ActionKind::MenuKey => {
            input::send_menu_key();
            Ok(())
        }

        ActionKind::Hotkey => {
            match Hotkey::parse(&action.hotkey) {
                Some(hotkey) => input::send_hotkey(&hotkey),
                None => log::write(format!("Cannot parse the shortcut '{}'.", action.hotkey)),
            }

            Ok(())
        }

        ActionKind::System => system::perform(action.system),

        ActionKind::Palette => {
            log::write("Handing the palette to the app executable.");
            launch::app(&["--palette"]);
            Ok(())
        }

        ActionKind::ShellApp => {
            input::release_stuck_modifiers();
            if action.behaviour != LaunchBehaviour::Always
                && focus::try_focus(&action.aumid, "", action.behaviour == LaunchBehaviour::Toggle)
            {
                return Ok(());
            }

            launch::apps_folder_item(&action.aumid)
        }

        ActionKind::File => {
            input::release_stuck_modifiers();

            // Focusing only makes sense for a program. A folder or a URL has no window of its own
            // that could be brought forward, so those always go to the shell.
            let file_name = expand_environment(&action.path);
            if action.behaviour != LaunchBehaviour::Always
                && ends_with_ignore_case(&file_name, ".exe")
                && focus::try_focus("", &file_name, action.behaviour == LaunchBehaviour::Toggle)
            {
                return Ok(());
            }

            launch::file(action)
        }
    }
}

/// Carries out an action the way the key does: a failure is logged and shown as a notification,
/// because a silent failure just looks like a dead key.
pub fn run(action: &KeyAction) {
    if let Err(failure) = perform(action) {
        log::write(format!("Action '{}' failed: {failure}", action.kind.name()));
        launch::app(&["--notify", &failure]);
    }
}

fn run_outcome(config: &AppConfig, action: &KeyAction) {
    match config.outcome_for(action) {
        KeyPressOutcome::OpenSettings => {
            // Nothing set up yet: the friendliest thing to do is show the settings window.
            log::write("Nothing has been set up yet; opening settings.");
            launch::app(&["--settings"]);
        }
        KeyPressOutcome::DoNothing => log::write("The key is set to do nothing."),
        KeyPressOutcome::RunAction => run(action),
    }
}

/// Handles one press of the key, given the arguments the process was started with.
pub fn handle(arguments: &[String]) {
    let state = activation::state(arguments);
    let aumid = activation::current_aumid();
    log::write(format!("Key press: state={state}, aumid={}", if aumid.is_empty() { "(unpackaged)" } else { &aumid }));

    // A long press arrives as Down then Up when Windows uses URI activation, so act on Down and
    // ignore Up to avoid running twice.
    if state.eq_ignore_ascii_case("Up") {
        return;
    }

    // A press that lasts more than a moment starts this process a second time as the key
    // comes up. That is not a press.
    if hold::is_release_echo() {
        log::write("The key came up after a press already handled: ignored.");
        return;
    }

    let seen_down = hold::mark_key_seen_down();
    act();
    if let Some(seen_down) = seen_down {
        seen_down.outlast_the_release();
    }
}

fn act() {
    let config = AppConfig::load();

    // Read who is in front before anything else: the waits below take no focus, but the answer
    // belongs to the moment the key was pressed.
    let foreground = focus::foreground_process_name();
    log::write(format!("Foreground app: {}", if foreground.is_empty() { "(none)" } else { &foreground }));

    // The same bargain as the double press below: a short press now acts when the key comes
    // up rather than when it goes down, so this too stays off until it has somewhere to go.
    if config.long_press_enabled && config.long_press.is_configured() {
        match hold::classify(config.long_press_ms) {
            (Hold::Repeat, _) => return,
            (Hold::Long, watching) => {
                run_outcome(&config, &config.long_press);
                if let Some(watching) = watching {
                    watching.until_released();
                }

                return;
            }
            (Hold::Short, _) => {}
        }
    }

    // Nothing to detect unless a double press has somewhere to go, and detecting costs every
    // single press the width of the window, so this stays switched off until it is asked for.
    if config.double_tap_enabled && config.double_tap.is_configured() {
        match tap::classify(config.double_tap_window_ms) {
            Press::Handled => return,
            Press::Double => return run_outcome(&config, &config.double_tap),
            Press::Single => {}
        }
    }

    run_outcome(&config, config.resolve_tap(&foreground));
}
