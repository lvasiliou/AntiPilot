//! What the palette and the tray menu have in common: an ordinary window turned into a light
//! popup with no frame and no taskbar button, which goes away when the user clicks elsewhere.

use crate::shell_icon;
use antipilot_core::focus;
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetClientRect, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, ICON_BIG, ICON_SMALL, GetWindowThreadProcessId, SetTimer, WM_TIMER, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetWindowLongPtrW, SetWindowPos, WM_ACTIVATE, WM_SETICON, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};

const WATCH_TIMER: usize = 7;
const WATCH_INTERVAL_MS: u32 = 250;

/// How many times a popup that has not reached the foreground asks again before giving up.
/// Windows refuses while the key that opened it is still held, so the first tries can fail.
const ACTIVATION_TRIES: u32 = 8;

thread_local! {
    static DISMISS: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };

    /// Whether the popup has been the foreground window yet. Until then, losing activation
    /// means nothing: a new window is "activated" within its own thread even when the system
    /// keeps the foreground somewhere else.
    static REACHED_FRONT: Cell<bool> = const { Cell::new(false) };
    static TRIES: Cell<u32> = const { Cell::new(0) };
}

fn dismiss() {
    DISMISS.with_borrow(|dismiss| {
        if let Some(dismiss) = dismiss {
            dismiss();
        }
    });
}

/// True when the foreground window is the popup or something else of this process, such as an
/// input-method window.
fn foreground_is_ours(window: HWND) -> bool {
    let foreground = unsafe { GetForegroundWindow() };
    if foreground == window {
        return true;
    }

    let mut process = 0u32;
    unsafe { GetWindowThreadProcessId(foreground, Some(&mut process)) };
    !foreground.is_invalid() && process == unsafe { GetCurrentProcessId() }
}

/// Looked at four times a second, because the deactivation message cannot be relied on alone:
/// a popup that never got the foreground is never told it lost it, and would stay on top of
/// everything for good.
fn watch(window: HWND) {
    if foreground_is_ours(window) {
        REACHED_FRONT.set(true);
    } else if REACHED_FRONT.get() {
        dismiss();
    } else if TRIES.get() < ACTIVATION_TRIES {
        TRIES.set(TRIES.get() + 1);
        focus::activate(window);
    } else {
        dismiss();
    }
}

unsafe extern "system" fn window_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if message == WM_ACTIVATE && wparam.0 & 0xFFFF == 0 && REACHED_FRONT.get() {
        // Clicking away is how a popup is dismissed.
        dismiss();
    }

    if message == WM_TIMER && wparam.0 == WATCH_TIMER {
        watch(window);
    }

    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// The top-left corner for a window of `size`: centred across and a third of the way down
/// `work`, since the list grows downwards and dead centre reads as low.
pub fn origin(size: (i32, i32), work: RECT) -> (i32, i32) {
    let (width, height) = size;
    let x = work.left + ((work.right - work.left) - width) / 2;
    let y = work.top + (work.bottom - work.top) / 3 - height / 2;
    (x.max(work.left), y.max(work.top))
}

/// Turns the window into a popup, centres it on the screen the pointer is on and brings it to
/// the front. `dismiss` runs when the user
/// clicks away from it.
pub fn dress(window: HWND, dismiss: impl Fn() + 'static) {
    DISMISS.set(Some(Box::new(dismiss)));

    unsafe {
        // Taking the frame away leaves the outer size alone, which would hand the caption's
        // height to the client area; put the client size back afterwards.
        let mut client = RECT::default();
        let _ = GetClientRect(window, &mut client);

        let style = GetWindowLongPtrW(window, GWL_STYLE) as u32 & !(WS_CAPTION | WS_THICKFRAME | WS_MINIMIZEBOX | WS_MAXIMIZEBOX | WS_SYSMENU).0;
        SetWindowLongPtrW(window, GWL_STYLE, style as isize);
        let extended = (GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 | WS_EX_TOOLWINDOW.0) & !WS_EX_APPWINDOW.0;
        SetWindowLongPtrW(window, GWL_EXSTYLE, extended as isize);

        let corners = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(window, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corners).cast(), size_of_val(&corners) as u32);

        for (which, size) in [(ICON_SMALL, 16), (ICON_BIG, 32)] {
            if let Some(icon) = shell_icon::app_icon(size) {
                SendMessageW(window, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 as isize)));
            }
        }

        let _ = SetWindowSubclass(window, Some(window_procedure), 1, 0);
        let _ = SetWindowPos(window, None, 0, 0, client.right, client.bottom, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);

        let mut anchor = POINT::default();
        let _ = GetCursorPos(&mut anchor);

        let (mut bounds, mut monitor) = (RECT::default(), MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() });
        if GetWindowRect(window, &mut bounds).is_ok() && GetMonitorInfoW(MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST), &mut monitor).as_bool() {
            let (x, y) = origin((bounds.right - bounds.left, bounds.bottom - bounds.top), monitor.rcWork);
            let _ = SetWindowPos(window, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }

        focus::activate(window);
        REACHED_FRONT.set(foreground_is_ours(window));
        let _ = SetTimer(Some(window), WATCH_TIMER, WATCH_INTERVAL_MS, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORK: RECT = RECT { left: 0, top: 0, right: 1920, bottom: 1040 };

    #[test]
    fn the_palette_sits_a_third_of_the_way_down() {
        assert_eq!(origin((520, 100), WORK), (700, 296));
    }
}
