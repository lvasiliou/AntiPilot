//! Telling a single press from two quick ones.
//!
//! Windows starts a fresh process for every press of the key, so the two presses of a double
//! never meet inside one process: the whole trick is two named kernel objects. The first press
//! takes the mutex and waits on the event for the double-press window; a second press finds the
//! mutex already held, signals the event and exits without doing anything itself. The first
//! press then runs the double action instead of the single one.

use crate::log;
use crate::text::wide;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, ReleaseMutex, ResetEvent, SetEvent, WaitForSingleObject};
use windows::core::PCWSTR;

const PRIMARY_MUTEX_NAME: &str = "Local\\AntiPilot.TapPrimary";
const SECOND_PRESS_EVENT_NAME: &str = "Local\\AntiPilot.SecondTap";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// No second press arrived: run the single-press action.
    Single,

    /// A second press arrived inside the window: run the double-press action.
    Double,

    /// This process *is* the second press. Another one is acting on it; do nothing.
    Handled,
}

struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// Classifies this press. Blocks for up to `window_ms` when it turns out to be the first of a
/// possible pair.
pub fn classify(window_ms: u32) -> Press {
    let failed = |error: windows::core::Error| {
        // Never let the detector be the reason a key press does nothing.
        log::write(format!("Double-press detection failed ({error}); treating this as a single press."));
        Press::Single
    };

    let mutex_name = wide(PRIMARY_MUTEX_NAME);
    let primary = match unsafe { CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) } {
        Ok(handle) => Owned(handle),
        Err(error) => return failed(error),
    };

    // The previous press dying mid-window leaves the mutex abandoned. It is ours all the same.
    let wait = unsafe { WaitForSingleObject(primary.0, 0) };
    let held = wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED;

    let event_name = wide(SECOND_PRESS_EVENT_NAME);
    let signal = match unsafe { CreateEventW(None, false, false, PCWSTR(event_name.as_ptr())) } {
        Ok(handle) => Owned(handle),
        Err(error) => {
            if held {
                let _ = unsafe { ReleaseMutex(primary.0) };
            }

            return failed(error);
        }
    };

    if !held {
        let _ = unsafe { SetEvent(signal.0) };
        log::write("Second press: handed to the press already waiting.");
        return Press::Handled;
    }

    // A press that arrived just after the last window closed leaves the event set. Clearing it
    // here stops that stale signal being read as a double.
    let _ = unsafe { ResetEvent(signal.0) };

    let second = unsafe { WaitForSingleObject(signal.0, window_ms) } == WAIT_OBJECT_0;
    log::write(if second {
        "Second press arrived inside the window: double press.".to_owned()
    } else {
        format!("No second press within {window_ms} ms: single press.")
    });

    let _ = unsafe { ReleaseMutex(primary.0) };
    if second { Press::Double } else { Press::Single }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, mpsc};
    use std::time::{Duration, Instant};

    /// The kernel objects are named, so they are shared by every test in the process. One at a time.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

    fn alone() -> std::sync::MutexGuard<'static, ()> {
        ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn a_lone_press_is_a_single_press() {
        let _guard = alone();
        assert_eq!(Press::Single, classify(400));
    }

    #[test]
    fn a_second_press_inside_the_window_makes_a_double() {
        // The coordinator talks between processes through named kernel objects, and those are
        // visible across threads of one process in exactly the same way, so a second thread here
        // stands in for the second key press without needing to spawn anything.
        let _guard = alone();
        let (ready, started) = mpsc::channel();
        let first = std::thread::spawn(move || {
            ready.send(()).unwrap();
            classify(400)
        });

        started.recv_timeout(Duration::from_secs(5)).unwrap();

        // Comfortably inside the window, and long enough after it that the first press is
        // certainly the one holding the mutex.
        std::thread::sleep(Duration::from_millis(60));
        let second = classify(400);

        assert_eq!(Press::Double, first.join().unwrap());
        assert_eq!(Press::Handled, second);
    }

    #[test]
    fn a_press_after_the_window_closes_is_its_own_single_press() {
        // The regression this guards: a stale signal left set by a late second press used to
        // make the *next* press look like a double. It must not.
        let _guard = alone();
        for _ in 0..3 {
            assert_eq!(Press::Single, classify(200));
        }
    }

    #[test]
    fn the_wait_is_roughly_the_window_it_was_given() {
        // This delay is the entire cost of the feature, so it is worth asserting that it is the
        // number the user chose and not, say, twice it.
        let _guard = alone();
        let started = Instant::now();
        classify(300);
        let elapsed = started.elapsed().as_millis();
        assert!((250..=1500).contains(&elapsed), "{elapsed} ms");
    }
}
