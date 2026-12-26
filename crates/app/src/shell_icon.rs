//! A notification-area icon and the hidden window Windows talks to it through.

use antipilot_core::text::wide;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_INFO, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NOTIFYICON_VERSION_4, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, CreateWindowExW, HICON, LR_DEFAULTCOLOR, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MESSAGEBOX_STYLE, MessageBoxW,
    RegisterClassW, WINDOW_STYLE, WM_APP, WNDCLASSW, WS_EX_TOOLWINDOW,
};
use windows::core::PCWSTR;

use crate::strings::{S, tr};

/// What the icon posts to its window; the low word of `lparam` says what happened.
pub const CALLBACK: u32 = WM_APP + 1;

const ICON_ID: u32 = 1;
const LOGO_16: &[u8] = include_bytes!("../../../packaging/Images/Square44x44Logo.targetsize-16_altform-unplated.png");
const LOGO_32: &[u8] = include_bytes!("../../../packaging/Images/Square44x44Logo.targetsize-32_altform-unplated.png");
pub const LOGO_48: &[u8] = include_bytes!("../../../packaging/Images/Square44x44Logo.targetsize-48_altform-unplated.png");

pub type WindowProcedure = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// The app's logo at roughly `size` pixels. Windows reads the PNG the package ships directly.
pub fn app_icon(size: i32) -> Option<HICON> {
    let png = match size {
        ..=20 => LOGO_16,
        21..=40 => LOGO_32,
        _ => LOGO_48,
    };

    unsafe { CreateIconFromResourceEx(png, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR).ok() }
}

/// A top-level window that is never shown. Top-level rather than message-only, because session
/// end, package updates and a restarted taskbar are only announced to top-level windows.
pub fn hidden_window(class_name: &str, procedure: WindowProcedure) -> Option<HWND> {
    let (class_name, title) = (wide(class_name), wide(tr(S::AppName)));
    unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
        let class = WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: instance, lpszClassName: PCWSTR(class_name.as_ptr()), ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title.as_ptr()),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )
        .ok()
    }
}

/// Copies `text` into a fixed, null-terminated buffer, ending in an ellipsis when it had to be cut.
fn copy_into(destination: &mut [u16], text: &str) {
    let units: Vec<u16> = text.encode_utf16().collect();
    let room = destination.len() - 1;
    if units.len() <= room {
        destination[..units.len()].copy_from_slice(&units);
        destination[units.len()] = 0;
        return;
    }

    let mut cut = room - 1;
    // Never split a surrogate pair.
    if (0xD800..0xDC00).contains(&units[cut - 1]) {
        cut -= 1;
    }

    destination[..cut].copy_from_slice(&units[..cut]);
    destination[cut] = 0x2026;
    destination[cut + 1] = 0;
}

/// An icon in the notification area, removed when dropped.
pub struct ShellIcon {
    window: HWND,
}

impl ShellIcon {
    fn data(&self) -> NOTIFYICONDATAW {
        NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.window, uID: ICON_ID, ..Default::default() }
    }

    /// Puts the icon up. Its events arrive at `window` as [`CALLBACK`].
    pub fn add(window: HWND, tip: &str) -> Self {
        let icon = Self { window };
        let mut data = icon.data();
        data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        data.uCallbackMessage = CALLBACK;
        data.hIcon = app_icon(32).unwrap_or_default();
        copy_into(&mut data.szTip, tip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_ADD, &data);
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &data);
        }

        icon
    }

    pub fn set_tip(&self, tip: &str) {
        let mut data = self.data();
        data.uFlags = NIF_TIP | NIF_SHOWTIP;
        copy_into(&mut data.szTip, tip);
        unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &data);
        }
    }

    /// Shows a notification from the icon. It takes focus from nobody.
    pub fn balloon(&self, title: &str, body: &str, warning: bool) -> bool {
        let mut data = self.data();
        data.uFlags = NIF_INFO;
        data.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
        copy_into(&mut data.szInfoTitle, title);
        copy_into(&mut data.szInfo, body);
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &data).as_bool() }
    }
}

impl Drop for ShellIcon {
    fn drop(&mut self) {
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.data());
        }
    }
}

/// A plain message box, for the few places that are answering a click and so may take focus.
pub fn tell(owner: Option<HWND>, text: &str, warning: bool) {
    let (text, caption) = (wide(text), wide(tr(S::AppName)));
    let style: MESSAGEBOX_STYLE = MB_OK | if warning { MB_ICONWARNING } else { MB_ICONINFORMATION };
    unsafe {
        MessageBoxW(owner, PCWSTR(text.as_ptr()), PCWSTR(caption.as_ptr()), style);
    }
}

#[cfg(test)]
mod tests {
    use super::copy_into;

    #[test]
    fn short_text_is_copied_whole() {
        let mut buffer = [1u16; 8];
        copy_into(&mut buffer, "abc");
        assert_eq!(&buffer[..4], &[97, 98, 99, 0]);
    }

    #[test]
    fn long_text_ends_in_an_ellipsis() {
        let mut buffer = [1u16; 6];
        copy_into(&mut buffer, "abcdefgh");
        assert_eq!(buffer, [97, 98, 99, 100, 0x2026, 0]);
    }

    #[test]
    fn a_surrogate_pair_is_never_split() {
        let mut buffer = [1u16; 6];
        copy_into(&mut buffer, "abc\u{1F600}efgh");
        assert_eq!(&buffer[..5], &[97, 98, 99, 0x2026, 0]);
    }
}
