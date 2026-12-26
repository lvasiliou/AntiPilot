//! The tray icon's process and the sign-in shortcut that starts it.
//!
//! `Windows.ApplicationModel.StartupTask` is unusable here: it resolves a task id against the
//! `<Application>` that is running, so a task declared on the hidden `Tray` entry is invisible
//! to the settings window. A Startup-folder shortcut does the same job and lands in the same
//! Task Manager list.

use crate::{package, registry};
use antipilot_core::text::wide;
use antipilot_core::{launch, log, paths};
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE, SetEvent,
};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{Interface, PCWSTR};

const SHORTCUT_NAME: &str = "AntiPilot tray icon.lnk";
const APPROVAL_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\StartupFolder";
const TRAY_MUTEX: &str = "Local\\AntiPilot.TrayIcon";
const TRAY_EXIT_EVENT: &str = "Local\\AntiPilot.TrayExit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    /// Running unpackaged: there is no AUMID for a shortcut to point at.
    Unavailable,
    Off,
    On,

    /// The shortcut exists, but the user switched it off in Task Manager and only they can undo that.
    BlockedByUser,
}

fn shortcut_path() -> Option<PathBuf> {
    let roaming = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(roaming).join("Microsoft\\Windows\\Start Menu\\Programs\\Startup").join(SHORTCUT_NAME))
}

/// Task Manager records its own verdict next to the shortcut: an even first byte means enabled,
/// odd means the user switched it off there and Explorer will ignore the shortcut. No entry
/// means Explorer has not been told to disable it.
fn is_approved_by_user() -> bool {
    registry::read_first_byte(APPROVAL_KEY, SHORTCUT_NAME).is_none_or(|first| first & 1 == 0)
}

pub fn state() -> Availability {
    if package::family_name().is_none() {
        return Availability::Unavailable;
    }

    match shortcut_path() {
        Some(path) if path.exists() => {
            if is_approved_by_user() { Availability::On } else { Availability::BlockedByUser }
        }
        _ => Availability::Off,
    }
}

fn write_shortcut(path: &std::path::Path, target: &str, arguments: &str, icon: &str) -> windows::core::Result<()> {
    let (target, arguments, icon) = (wide(target), wide(arguments), wide(icon));
    let description = wide("Starts the AntiPilot notification-area icon.");
    let path = wide(&path.to_string_lossy());
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(target.as_ptr()))?;
        link.SetArguments(PCWSTR(arguments.as_ptr()))?;
        link.SetDescription(PCWSTR(description.as_ptr()))?;
        link.SetIconLocation(PCWSTR(icon.as_ptr()), 0)?;
        link.cast::<IPersistFile>()?.Save(PCWSTR(path.as_ptr()), true)
    }
}

/// Writes the sign-in shortcut. It points at `explorer.exe shell:AppsFolder\<family>!Tray`, an
/// AUMID rather than a path, because the install directory carries the package version and a
/// direct path would break on every update.
pub fn enable() -> Availability {
    let (Some(aumid), Some(path)) = (package::aumid_of("Tray"), shortcut_path()) else { return Availability::Unavailable };

    let explorer = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("explorer.exe");
    let icon = paths::sibling(launch::APP_EXE);
    match write_shortcut(&path, &explorer.to_string_lossy(), &format!("shell:AppsFolder\\{aumid}"), &icon.to_string_lossy()) {
        Ok(()) => log::write(format!("Startup shortcut written to {}", path.display())),
        Err(error) => {
            log::write(format!("Could not create the startup shortcut: {error}"));
            return Availability::Off;
        }
    }

    state()
}

pub fn disable() -> Availability {
    if let Some(path) = shortcut_path().filter(|path| path.exists()) {
        match std::fs::remove_file(&path) {
            Ok(()) => log::write("Startup shortcut removed."),
            Err(error) => log::write(format!("Could not remove the startup shortcut: {error}")),
        }
    }

    state()
}

pub fn is_tray_running() -> bool {
    let name = wide(TRAY_MUTEX);
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, PCWSTR(name.as_ptr())) } {
        Ok(handle) => {
            let _ = unsafe { CloseHandle(handle) };
            true
        }
        Err(_) => false,
    }
}

pub fn start_tray() -> bool {
    if is_tray_running() {
        return true;
    }

    let started = launch::app(&["--tray"]);
    log::write(if started { "Tray icon started from the settings window." } else { "Could not start the tray icon." });
    started
}

/// Asks the tray process to exit. The icon lives in its own process, so "take it away" is a
/// named event that process waits on.
pub fn stop_tray() {
    let name = wide(TRAY_EXIT_EVENT);
    if let Ok(signal) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) } {
        unsafe {
            let _ = SetEvent(signal);
            let _ = CloseHandle(signal);
        }

        log::write("Asked the tray icon process to exit.");
    }
}

/// What the tray process holds for as long as it runs: the mutex that says it is running, and
/// the event that tells it to stop.
pub struct TrayPresence {
    _mutex: HANDLE,
    pub exit_signal: HANDLE,
}

// SAFETY: kernel handles are process-wide and may be waited on from any thread.
unsafe impl Send for TrayPresence {}

impl TrayPresence {
    /// Nothing when another tray process already holds it.
    pub fn claim() -> Option<Self> {
        if is_tray_running() {
            return None;
        }

        let (mutex_name, event_name) = (wide(TRAY_MUTEX), wide(TRAY_EXIT_EVENT));
        unsafe {
            let mutex = CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())).ok()?;
            let exit_signal = CreateEventW(None, true, false, PCWSTR(event_name.as_ptr())).ok()?;
            Some(Self { _mutex: mutex, exit_signal })
        }
    }
}
