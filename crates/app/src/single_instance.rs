//! One settings window at a time.
//!
//! A key press with nothing configured opens settings; without this, holding the key down would
//! stack up windows.

use antipilot_core::text::wide;
use antipilot_core::{focus, log, paths};
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::PCWSTR;

const MUTEX: &str = "Local\\AntiPilot.Settings";

/// Held by the process that owns the settings window, for as long as it runs.
pub struct Claim(HANDLE);

impl Drop for Claim {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// The claim when this is the only settings process. Otherwise the existing window is brought
/// forward and there is nothing to return.
pub fn claim_or_focus() -> Option<Claim> {
    let name = wide(MUTEX);
    let mutex = match unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) } {
        Ok(mutex) => mutex,
        // Not being able to tell is no reason to refuse to open.
        Err(_) => return Some(Claim(HANDLE::default())),
    };

    if unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        return Some(Claim(mutex));
    }

    let _ = unsafe { CloseHandle(mutex) };
    let own_path = paths::sibling(antipilot_core::launch::APP_EXE);
    let own_path = std::env::current_exe().unwrap_or(own_path);
    if !focus::try_focus("", &own_path.to_string_lossy(), false) {
        log::write("The settings window is already open, but could not be brought forward.");
    }

    None
}
