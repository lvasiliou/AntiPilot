//! One log file, written by every process of the app.

use crate::paths;
use crate::text::wide;
use std::io::Write;
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};
use windows::core::PCWSTR;

/// Every process of the app writes the same file, so writes are serialised across processes.
const GATE_NAME: &str = "Local\\AntiPilot.Log";
const MAX_BYTES: u64 = 256 * 1024;

pub fn path() -> PathBuf {
    paths::config_directory().join("antipilot.log")
}

pub fn previous_path() -> PathBuf {
    paths::config_directory().join("antipilot.log.1")
}

/// Holds the cross-process gate for the lifetime of one write.
struct Gate {
    mutex: HANDLE,
    held: bool,
}

impl Gate {
    fn acquire() -> Option<Self> {
        let name = wide(GATE_NAME);
        let mutex = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.ok()?;

        // A press that died mid-write leaves the mutex abandoned, which still means it is ours
        // now. A wait that times out is not worth stalling a key press over.
        let wait = unsafe { WaitForSingleObject(mutex, 2000) };
        Some(Self { mutex, held: wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED })
    }
}

impl Drop for Gate {
    fn drop(&mut self) {
        unsafe {
            if self.held {
                let _ = ReleaseMutex(self.mutex);
            }

            let _ = CloseHandle(self.mutex);
        }
    }
}

/// Appends one timestamped line. Never fails loudly: a log that cannot be written must not be
/// the reason a key press does nothing.
pub fn write(message: impl AsRef<str>) {
    let now = unsafe { GetLocalTime() };
    let line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}  {}\r\n",
        now.wYear,
        now.wMonth,
        now.wDay,
        now.wHour,
        now.wMinute,
        now.wSecond,
        now.wMilliseconds,
        message.as_ref()
    );

    let Some(gate) = Gate::acquire() else { return };
    if !gate.held || std::fs::create_dir_all(paths::config_directory()).is_err() {
        return;
    }

    let path = path();

    // Moved aside rather than deleted once it gets big: whatever explains the problem being
    // investigated is usually the part that has just scrolled past the limit.
    if std::fs::metadata(&path).is_ok_and(|info| info.len() > MAX_BYTES) {
        let _ = std::fs::rename(&path, previous_path());
    }

    // One write of the whole line, under the mutex, so no other process can land between the
    // timestamp and the newline.
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = file.write_all(line.as_bytes());
    }
}
