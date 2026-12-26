//! The notification-area presence: a way back to the settings window now that pressing the key
//! launches the configured app instead of opening anything.

use crate::shell_icon::{self, CALLBACK, ShellIcon};
use crate::startup::{self, Availability, TrayPresence};
use crate::strings::{S, tr, tr_with};
use crate::{describe, key_status, menu_look, package};
use antipilot_core::config::{ActionKind, AppConfig};
use antipilot_core::text::wide;
use antipilot_core::{launch, log, press};
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{DeleteObject, HBITMAP};
use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, HMENU, MENUITEMINFOW, MF_CHECKED,
    MF_GRAYED, MF_SEPARATOR, MF_STRING, MIIM_BITMAP, MSG, PostMessageW, PostQuitMessage, RegisterWindowMessageW, SetForegroundWindow,
    SetMenuItemInfoW, TPM_LAYOUTRTL, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY,
    WM_ENDSESSION, WM_LBUTTONUP, WM_NULL, WM_QUERYENDSESSION,
};
use windows::core::{PCWSTR, w};

/// Posted from the thread that watches the cross-process exit event.
const EXIT_REQUEST: u32 = WM_APP + 2;
const ENDSESSION_CLOSEAPP: isize = 1;

const SETTINGS: usize = 1;
const RUN_ACTION: usize = 2;
const CUSTOMISE_KEY: usize = 3;
const START_AT_SIGN_IN: usize = 4;
const ABOUT: usize = 5;
const EXIT: usize = 6;

thread_local! {
    static ICON: RefCell<Option<ShellIcon>> = const { RefCell::new(None) };
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// What the single-press action is called in the tooltip and the menu, when there is one.
fn summary(config: &AppConfig) -> Option<String> {
    config.tap.is_configured().then(|| describe::action(&config.tap))
}

fn tooltip() -> String {
    let config = AppConfig::load();
    tr_with(S::TrayTooltip, summary(&config).unwrap_or_else(|| tr(S::TrayNotSetUp).to_owned()))
}

fn put_icon_up(window: HWND) {
    ICON.set(Some(ShellIcon::add(window, &tooltip())));
}

/// A click on the icon: the palette, which is the quickest thing the icon can offer. Settings
/// are one more click away, in the menu.
fn open_palette() {
    if !launch::app(&["--palette"]) {
        log::write("Could not start the palette from the tray icon.");
    }
}

fn open_settings() {
    if !launch::app(&["--settings"]) {
        log::write("Could not start the settings window from the tray icon.");
    }
}

fn run_configured_action(window: HWND) {
    let config = AppConfig::load();
    if matches!(config.tap.kind, ActionKind::MenuKey | ActionKind::Hotkey) {
        // Pointless from here: synthesised input lands on whatever has focus, which at this
        // moment is the tray menu the user is clicking in.
        shell_icon::tell(Some(window), tr(S::TrayMenuKeyOnly), false);
        return;
    }

    if let Err(failure) = press::perform(&config.tap) {
        log::write(format!("Action '{}' failed from the tray menu: {failure}", config.tap.kind.name()));
        shell_icon::tell(Some(window), &format!("{}\r\n\r\n{failure}", tr(S::ActionFailedTitle)), true);
    }
}

fn toggle_startup(window: HWND) {
    if startup::state() == Availability::On {
        startup::disable();
    } else if startup::enable() == Availability::BlockedByUser {
        shell_icon::tell(Some(window), tr(S::TrayStartupBlockedBody), false);
    }
}

fn show_about(window: HWND) {
    let version = package::version().map_or_else(|| tr(S::AboutVersionUnknown).to_owned(), |version| tr_with(S::AboutVersion, version));
    shell_icon::tell(Some(window), &format!("{}\r\n\r\n{version}", tr(S::AboutTagline)), false);
}

/// Adds an item, with its icon when there is one. The bitmaps go into `icons` because the menu
/// only borrows them: they have to outlive it and be deleted afterwards.
fn append(menu: HMENU, icons: &mut Vec<HBITMAP>, id: usize, glyph: &str, text: &str, checked: bool, enabled: bool) {
    let text = wide(text);
    let mut flags = MF_STRING;
    if checked {
        flags |= MF_CHECKED;
    }

    if !enabled {
        flags |= MF_GRAYED;
    }

    unsafe {
        let _ = AppendMenuW(menu, flags, id, PCWSTR(text.as_ptr()));
        if let Some(icon) = menu_look::glyph_bitmap(glyph, enabled) {
            let item = MENUITEMINFOW { cbSize: size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_BITMAP, hbmpItem: icon, ..Default::default() };
            let _ = SetMenuItemInfoW(menu, id as u32, false, &item);
            icons.push(icon);
        }
    }
}

/// The menu is built each time it opens, so its labels are never stale and its icons are in
/// the colour of the theme as it is now.
fn show_menu(window: HWND) {
    let config = AppConfig::load();
    let summary = summary(&config);
    let startup = startup::state();
    let mut icons = Vec::new();
    menu_look::follow(config.theme);

    let chosen = unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        append(menu, &mut icons, SETTINGS, "\u{E713}", tr(S::TraySettings), false, true);
        match &summary {
            Some(summary) => append(menu, &mut icons, RUN_ACTION, "\u{E768}", &tr_with(S::TrayRunNamed, summary), false, true),
            None => append(menu, &mut icons, RUN_ACTION, "\u{E768}", tr(S::TrayNothingConfigured), false, false),
        }

        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        append(menu, &mut icons, CUSTOMISE_KEY, "\u{E765}", tr(S::TrayCustomiseKey), false, true);
        append(
            menu,
            &mut icons,
            START_AT_SIGN_IN,
            "\u{E7E8}",
            tr(if startup == Availability::BlockedByUser { S::TrayStartBlocked } else { S::TrayStartWithSignIn }),
            startup == Availability::On,
            startup != Availability::Unavailable,
        );
        append(menu, &mut icons, ABOUT, "\u{E946}", tr(S::TrayAbout), false, true);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        append(menu, &mut icons, EXIT, "\u{E8BB}", tr(S::TrayExit), false, true);

        // A menu owned by a window that is not in the foreground does not close when the user
        // clicks elsewhere; the trailing WM_NULL is the other half of the same documented fix.
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let _ = SetForegroundWindow(window);
        let mut flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        if crate::strings::is_right_to_left() {
            flags |= TPM_LAYOUTRTL;
        }

        let chosen = TrackPopupMenu(menu, flags, cursor.x, cursor.y, Some(0), window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        for icon in icons {
            let _ = DeleteObject(icon.into());
        }

        chosen.0 as usize
    };

    match chosen {
        SETTINGS => open_settings(),
        RUN_ACTION => run_configured_action(window),
        CUSTOMISE_KEY => key_status::open_windows_settings(),
        START_AT_SIGN_IN => toggle_startup(window),
        ABOUT => show_about(window),
        EXIT => leave(window),
        _ => {}
    }

    ICON.with_borrow(|icon| {
        if let Some(icon) = icon {
            icon.set_tip(&tooltip());
        }
    });
}

fn leave(window: HWND) {
    if ICON.take().is_some() {
        log::write("Tray icon closed.");
        let _ = unsafe { DestroyWindow(window) };
    }
}

/// Windows 11 drops brand new notification icons into the hidden overflow, so the first run
/// looks like nothing happened. Say where it went, once.
fn introduce_once() {
    let mut config = AppConfig::load();
    if config.tray_intro_shown {
        return;
    }

    let shown = ICON.with_borrow(|icon| icon.as_ref().is_some_and(|icon| icon.balloon(tr(S::TrayIntroTitle), tr(S::TrayIntroBody), false)));
    if !shown {
        log::write("Could not show the tray introduction.");
        return;
    }

    config.tray_intro_shown = true;
    if let Err(error) = config.save() {
        log::write(format!("Could not record that the tray introduction was shown: {error}"));
    }
}

/// Windows talks to a process through its top-level windows: before updating or removing the
/// package, and at sign-out, it asks each one to close and gives the process thirty seconds
/// before killing it and filing a hang report. Default handling answers "fine" and then does
/// nothing, so the icon would sit there until the deadline on every update. This answers by
/// leaving.
unsafe extern "system" fn window_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        CALLBACK => {
            match lparam.0 as u32 & 0xFFFF {
                WM_CONTEXTMENU => show_menu(window),
                WM_LBUTTONUP => open_palette(),
                _ => {}
            }

            LRESULT(0)
        }
        WM_QUERYENDSESSION => {
            log::write(if lparam.0 & ENDSESSION_CLOSEAPP != 0 {
                "Windows is updating or removing the package; the tray icon will close."
            } else {
                "The session is ending; the tray icon will close."
            });
            LRESULT(1)
        }
        WM_ENDSESSION => {
            if wparam.0 != 0 {
                leave(window);
            }

            LRESULT(0)
        }
        WM_CLOSE | EXIT_REQUEST => {
            leave(window);
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // Explorer restarted and took every icon with it.
        _ if message != 0 && message == TASKBAR_CREATED.get() => {
            if ICON.with_borrow(Option::is_some) {
                put_icon_up(window);
            }

            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Runs the tray icon until it is told to go. Returns at once when another process has it.
pub fn run() {
    let Some(presence) = TrayPresence::claim() else {
        log::write("Tray icon is already running; exiting.");
        return;
    };

    let Some(window) = shell_icon::hidden_window("AntiPilot.Tray", window_procedure) else {
        log::write("Could not create the tray icon's window.");
        return;
    };

    TASKBAR_CREATED.set(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    put_icon_up(window);
    log::write("Tray icon started.");
    introduce_once();

    // The settings window lives in another process; this is how it asks the icon to go.
    let (signal, target) = (presence.exit_signal.0 as isize, window.0 as isize);
    std::thread::spawn(move || unsafe {
        WaitForSingleObject(windows::Win32::Foundation::HANDLE(signal as _), INFINITE);
        let _ = PostMessageW(Some(HWND(target as _)), EXIT_REQUEST, WPARAM(0), LPARAM(0));
    });

    unsafe {
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}
