//! Finding the window of an app that is already running, and who is in front.

use crate::log;
use crate::text::{ends_with_ignore_case, eq_ignore_case, expand_environment, file_name_without_extension, from_wide, is_blank};
use windows::Win32::Foundation::{CloseHandle, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HANDLE, HWND, LPARAM};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowLongPtrW,
    GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_MINIMIZE, SW_RESTORE, SetForegroundWindow,
    ShowWindow, WS_EX_TOOLWINDOW,
};
use windows::core::{BOOL, PWSTR};

/// UWP and packaged-desktop apps get their top-level window from this process rather than their
/// own, so a bare process lookup reports the host for half the Store. Everything below steps
/// through it to the window's real owner.
const FRAME_HOST: &str = "ApplicationFrameHost";

/// A window plus the process that really owns it.
struct TopLevelWindow {
    handle: HWND,
    process_name: String,
    aumid: String,
}

struct Process(HANDLE);

impl Process {
    /// Nothing when the process has gone since the enumeration, or is not ours to look at.
    fn open(process_id: u32) -> Option<Self> {
        if process_id == 0 {
            return None;
        }

        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id) }.ok().map(Self)
    }

    fn name(&self) -> String {
        let mut buffer = [0u16; 520];
        let mut length = buffer.len() as u32;
        match unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length) } {
            Ok(()) => file_name_without_extension(&from_wide(&buffer[..length as usize])).to_owned(),
            Err(_) => String::new(),
        }
    }

    /// The AUMID, or empty when the process has no package identity.
    fn aumid(&self) -> String {
        let mut length = 0u32;
        if unsafe { GetApplicationUserModelId(self.0, &mut length, None) } != ERROR_INSUFFICIENT_BUFFER || length == 0 {
            return String::new();
        }

        let mut buffer = vec![0u16; length as usize];
        if unsafe { GetApplicationUserModelId(self.0, &mut length, Some(PWSTR(buffer.as_mut_ptr()))) } != ERROR_SUCCESS {
            return String::new();
        }

        from_wide(&buffer)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn process_of(window: HWND) -> u32 {
    let mut process_id = 0u32;
    unsafe { GetWindowThreadProcessId(window, Some(&mut process_id)) };
    process_id
}

/// The real app behind an `ApplicationFrameHost` window: its CoreWindow child belongs to a
/// different process, which is the one the user thinks of as the app.
fn find_hosted_process(frame: HWND, frame_process: u32) -> Option<u32> {
    struct Search {
        frame_process: u32,
        found: Option<u32>,
    }

    unsafe extern "system" fn visit(child: HWND, parameter: LPARAM) -> BOOL {
        let search = unsafe { &mut *(parameter.0 as *mut Search) };
        let child_process = process_of(child);
        if child_process != 0 && child_process != search.frame_process {
            search.found = Some(child_process);
            return false.into();
        }

        true.into()
    }

    let mut search = Search { frame_process, found: None };
    let _ = unsafe { EnumChildWindows(Some(frame), Some(visit), LPARAM(&raw mut search as isize)) };
    search.found
}

fn describe_window(handle: HWND) -> TopLevelWindow {
    let mut process = Process::open(process_of(handle));
    let mut process_name = process.as_ref().map(Process::name).unwrap_or_default();

    if eq_ignore_case(&process_name, FRAME_HOST) {
        if let Some(hosted) = find_hosted_process(handle, process_of(handle)) {
            process = Process::open(hosted);
            process_name = process.as_ref().map(Process::name).unwrap_or_default();
        }
    }

    let aumid = process.as_ref().map(Process::aumid).unwrap_or_default();
    TopLevelWindow { handle, process_name, aumid }
}

/// Filters out the invisible, the owned and the tool windows nobody means by "the window".
fn is_candidate_window(handle: HWND) -> bool {
    unsafe {
        IsWindowVisible(handle).as_bool()
            && GetWindowTextLengthW(handle) != 0
            && GetWindow(handle, GW_OWNER).is_err()
            && (GetWindowLongPtrW(handle, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0) == 0
    }
}

/// Brings a window to the front. Windows only lets the foreground process hand focus away, so
/// `SetForegroundWindow` alone is unreliable from here; attaching to the current foreground
/// thread's input queue first is the long-standing way round it.
pub fn activate(window: HWND) {
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }

        let foreground = GetForegroundWindow();
        let us = GetCurrentThreadId();
        let them = if foreground.is_invalid() { us } else { GetWindowThreadProcessId(foreground, None) };
        let attached = them != us && AttachThreadInput(us, them, true).as_bool();

        let _ = BringWindowToTop(window);
        let _ = SetForegroundWindow(window);

        if attached {
            let _ = AttachThreadInput(us, them, false);
        }
    }
}

fn find_target_window(aumid: &str, path: &str) -> Option<TopLevelWindow> {
    let wanted_aumid = if !is_blank(aumid) && aumid.contains('!') { aumid } else { "" };

    // A classic Start-menu entry parses to a path, and so does a File action; either way the
    // executable name is what a running window can be matched on.
    let candidate = if wanted_aumid.is_empty() && !aumid.is_empty() { aumid } else { path };
    let expanded = expand_environment(candidate);
    let wanted_process = if ends_with_ignore_case(&expanded, ".exe") { file_name_without_extension(&expanded) } else { "" };

    if wanted_aumid.is_empty() && wanted_process.is_empty() {
        return None;
    }

    struct Search<'a> {
        wanted_aumid: &'a str,
        wanted_process: &'a str,
        best: Option<TopLevelWindow>,
    }

    unsafe extern "system" fn visit(handle: HWND, parameter: LPARAM) -> BOOL {
        let search = unsafe { &mut *(parameter.0 as *mut Search) };
        if !is_candidate_window(handle) {
            return true.into();
        }

        let window = describe_window(handle);
        let matches = (!search.wanted_aumid.is_empty() && eq_ignore_case(&window.aumid, search.wanted_aumid))
            || (!search.wanted_process.is_empty() && eq_ignore_case(&window.process_name, search.wanted_process));
        if !matches {
            return true.into();
        }

        search.best = Some(window);

        // Prefer whatever is already on screen over a minimised window of the same app.
        unsafe { IsIconic(handle) }
    }

    let mut search = Search { wanted_aumid, wanted_process, best: None };
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut search as isize)) };
    search.best
}

/// The name of the process whose window is in front, without its extension. Empty when nothing is.
pub fn foreground_process_name() -> String {
    let window = unsafe { GetForegroundWindow() };
    if window.is_invalid() { String::new() } else { describe_window(window).process_name }
}

/// Brings an existing window of the target to the front, or minimises it when it is already
/// there and `allow_minimise` is set. False when the target has no window to act on.
pub fn try_focus(aumid: &str, path: &str, allow_minimise: bool) -> bool {
    let Some(target) = find_target_window(aumid, path) else { return false };

    unsafe {
        if allow_minimise && GetForegroundWindow() == target.handle && !IsIconic(target.handle).as_bool() {
            let _ = ShowWindow(target.handle, SW_MINIMIZE);
            log::write(format!("Minimised the already-focused window of '{}'.", target.process_name));
            return true;
        }
    }

    activate(target.handle);
    log::write(format!("Focused the existing window of '{}'.", target.process_name));
    true
}

/// The name of every process that has a window right now, sorted, for picking one from a list.
pub fn windowed_process_names() -> Vec<String> {
    unsafe extern "system" fn visit(handle: HWND, parameter: LPARAM) -> BOOL {
        let names = unsafe { &mut *(parameter.0 as *mut Vec<String>) };
        if is_candidate_window(handle) {
            let name = describe_window(handle).process_name;
            if !name.is_empty() && !names.iter().any(|known| eq_ignore_case(known, &name)) {
                names.push(name);
            }
        }

        true.into()
    }

    let mut names: Vec<String> = Vec::new();
    let _ = unsafe { EnumWindows(Some(visit), LPARAM(&raw mut names as isize)) };
    names.sort_by_key(|name| name.to_lowercase());
    names
}
