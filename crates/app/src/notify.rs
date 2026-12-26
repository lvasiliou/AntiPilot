//! Telling the user something went wrong without stealing focus.
//!
//! The key-press path has no window and is not supposed to create one: the user pressed a key
//! expecting an app to appear, and a dialog landing on top of whatever they were typing into is
//! worse than the failure it reports. A notification says the same thing and takes focus from
//! nobody.

use crate::shell_icon::{self, CALLBACK, ShellIcon};
use crate::strings::{S, tr};
use antipilot_core::log;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{NIN_BALLOONHIDE, NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, MSG, PostQuitMessage, SetTimer, TranslateMessage, WM_DESTROY, WM_TIMER,
};

/// Nothing reports back when Windows never showed the notification at all (do not disturb,
/// notifications switched off), so this timer is the real guarantee that the process ends.
const GIVE_UP_AFTER_MS: u32 = 10_000;

unsafe extern "system" fn window_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        CALLBACK if matches!(lparam.0 as u32 & 0xFFFF, NIN_BALLOONTIMEOUT | NIN_BALLOONUSERCLICK | NIN_BALLOONHIDE) => {
            let _ = unsafe { DestroyWindow(window) };
            LRESULT(0)
        }
        WM_TIMER => {
            let _ = unsafe { DestroyWindow(window) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// Shows `body` under `title` as a warning, and returns once it has been seen or has timed out.
pub fn show(title: &str, body: &str) {
    if body.trim().is_empty() {
        return;
    }

    let Some(window) = shell_icon::hidden_window("AntiPilot.Notify", window_procedure) else {
        log::write(format!("Could not show the notification ('{title}')."));
        return;
    };

    let icon = ShellIcon::add(window, tr(S::AppName));
    if !icon.balloon(title, body, true) {
        log::write(format!("Windows would not show the notification ('{title}')."));
    }

    unsafe {
        SetTimer(Some(window), 1, GIVE_UP_AFTER_MS, None);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }

    drop(icon);
}

/// A failed action, on behalf of the key path, which has already logged the details.
pub fn failure(body: &str) {
    show(tr(S::ActionFailedTitle), body);
}
