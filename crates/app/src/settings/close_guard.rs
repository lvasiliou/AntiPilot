//! Asking before the title bar's close button throws edits away.
//!
//! The window has no closing event to veto, so the window procedure is subclassed: `WM_CLOSE`
//! becomes a message to the component, which either lets the close through or asks first.

use super::{Message, Settings};
use std::cell::{Cell, RefCell};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{ICON_BIG, ICON_SMALL, SendMessageW, WM_CLOSE, WM_SETICON};
use windows_reactor::{ComponentContext, LocalSender};

thread_local! {
    static ALLOWED: Cell<bool> = const { Cell::new(false) };
    static SENDER: RefCell<Option<LocalSender<Message>>> = const { RefCell::new(None) };
}

unsafe extern "system" fn window_procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if message == WM_CLOSE && !ALLOWED.get() {
        let asked = SENDER.with_borrow(|sender| sender.as_ref().is_some_and(|sender| sender.send(Message::CloseRequested)));
        if asked {
            return LRESULT(0);
        }
    }

    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// Routes the window's close button through [`Message::CloseRequested`].
pub fn install(context: &ComponentContext<Settings>) {
    SENDER.set(Some(context.sender()));
    crate::mirror::keep_mirrored();
    let _ = context.run_window(|window| {
        unsafe {
            let window = HWND(window.as_raw());
            let _ = SetWindowSubclass(window, Some(window_procedure), 1, 0);

            // The package's logo, for the title bar, the taskbar and Alt+Tab.
            for (which, size) in [(ICON_SMALL, 16), (ICON_BIG, 32)] {
                if let Some(icon) = crate::shell_icon::app_icon(size) {
                    SendMessageW(window, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.0 as isize)));
                }
            }

        }

        Message::Nothing
    });
}

/// Lets the next close through. Called right before the component closes its own window.
pub fn allow() {
    ALLOWED.set(true);
}
