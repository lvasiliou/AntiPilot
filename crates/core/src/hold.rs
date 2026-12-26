//! Telling a long press from a short one.
//!
//! Windows does not say. Its press-and-hold activations are declared in the manifest, but the
//! machines that matter start the provider the same way however long the key is held. What is
//! left is to look at the keyboard: the Copilot key is Win+Shift+F23, a press starts this
//! process within a few tens of milliseconds, and F23 is still down when it does. So the press
//! waits to see whether the key comes back up before the threshold.
//!
//! The same look at the keyboard answers a second question. When a press lasts more than a
//! moment, Windows starts the provider a second time as the key comes up, with nothing to say
//! that it is not a new press. That second start finds the key up and an earlier press that saw
//! it down a moment ago, and that pair is how it is recognised and dropped.

use crate::log;
use crate::text::wide;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, ReleaseMutex, WaitForSingleObject};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F23};
use windows::core::PCWSTR;

const HOLDING_MUTEX_NAME: &str = "Local\\AntiPilot.Holding";
const KEY_SEEN_DOWN_EVENT_NAME: &str = "Local\\AntiPilot.KeySeenDown";

/// How long after the key comes up a start that finds it up is taken for the echo of that
/// release. The echo has been seen about 100 ms behind; a deliberate second press that is
/// already over by the time its process starts, this soon after the first, is not something
/// a hand does.
const ECHO_GRACE: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(10);

/// However long the key stays down after a long press has been acted on, this process stops
/// watching: it must not outlive a stuck key.
const RELEASE_PATIENCE: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// The key came up before the threshold, or was never seen down.
    Short,

    /// The key was still down at the threshold.
    Long,

    /// Another press is still watching this same hold: the key repeated. Do nothing.
    Repeat,
}

fn key_is_down() -> bool {
    (unsafe { GetAsyncKeyState(i32::from(VK_F23.0)) }) < 0
}

/// Waits until `is_down` says no or `limit` has passed. True when the key was still down at the end.
fn still_down_after(limit: Duration, mut is_down: impl FnMut() -> bool) -> bool {
    let started = Instant::now();
    while is_down() {
        if started.elapsed() >= limit {
            return true;
        }

        std::thread::sleep(POLL);
    }

    false
}

/// True when this process is the echo of a release: the key is up, and a press that saw it down
/// has not finished with it yet.
pub fn is_release_echo() -> bool {
    if key_is_down() {
        return false;
    }

    let name = wide(KEY_SEEN_DOWN_EVENT_NAME);
    match unsafe { OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(name.as_ptr())) } {
        Ok(event) => {
            let _ = unsafe { CloseHandle(event) };
            true
        }
        Err(_) => false,
    }
}

/// The mark a press leaves while the key it saw down is still down, and for a moment after.
pub struct SeenDown(std::thread::JoinHandle<()>);

impl SeenDown {
    /// Stays until the key has been up for the grace period. Call last: by then the action has
    /// run, so nobody is waiting on this.
    pub fn outlast_the_release(self) {
        let _ = self.0.join();
    }
}

/// Leaves the mark, when the key is down. The mark is the existence of a named event, which
/// lasts exactly as long as some press holds it open.
pub fn mark_key_seen_down() -> Option<SeenDown> {
    if !key_is_down() {
        return None;
    }

    let name = wide(KEY_SEEN_DOWN_EVENT_NAME);
    let event = unsafe { CreateEventW(None, true, false, PCWSTR(name.as_ptr())) }.ok()?.0 as isize;
    Some(SeenDown(std::thread::spawn(move || {
        still_down_after(RELEASE_PATIENCE, key_is_down);
        std::thread::sleep(ECHO_GRACE);
        let _ = unsafe { CloseHandle(HANDLE(event as _)) };
    })))
}

/// What keeps a held key from being acted on more than once: held from the moment a press sees
/// the key down until the key comes back up.
pub struct Watching(HANDLE);

impl Watching {
    /// Waits for the key to come up. Call after acting on a long press, so that anything the
    /// keyboard repeats in the meantime finds this process still watching.
    pub fn until_released(self) {
        still_down_after(RELEASE_PATIENCE, key_is_down);
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

/// Classifies this press. Blocks until the key is released, or for `threshold_ms` when it is not.
/// A long press comes with the watch that has to be kept until the key is up.
pub fn classify(threshold_ms: u32) -> (Hold, Option<Watching>) {
    if !key_is_down() {
        // Released already, or started by something other than the key (the Start menu, a test).
        log::write("The key is not down: short press.");
        return (Hold::Short, None);
    }

    let name = wide(HOLDING_MUTEX_NAME);
    let watching = match unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) } {
        Ok(mutex) => {
            let wait = unsafe { WaitForSingleObject(mutex, 0) };
            if wait != WAIT_OBJECT_0 && wait != WAIT_ABANDONED {
                let _ = unsafe { CloseHandle(mutex) };
                log::write("The key is being held and another press is watching it: ignored.");
                return (Hold::Repeat, None);
            }

            Some(Watching(mutex))
        }
        // Never let the detector be the reason a key press does nothing.
        Err(error) => {
            log::write(format!("Long-press detection could not guard against repeats ({error})."));
            None
        }
    };

    let started = Instant::now();
    if still_down_after(Duration::from_millis(u64::from(threshold_ms)), key_is_down) {
        log::write(format!("Still held after {threshold_ms} ms: long press."));
        (Hold::Long, watching)
    } else {
        log::write(format!("Released after {} ms: short press.", started.elapsed().as_millis()));
        (Hold::Short, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_that_comes_up_in_time_is_not_a_long_press() {
        let mut polls = 0;
        assert!(!still_down_after(Duration::from_secs(5), || {
            polls += 1;
            polls < 4
        }));
    }

    #[test]
    fn a_key_that_stays_down_is_a_long_press_at_the_threshold() {
        let started = Instant::now();
        assert!(still_down_after(Duration::from_millis(120), || true));
        let elapsed = started.elapsed().as_millis();
        assert!((120..=1000).contains(&elapsed), "{elapsed} ms");
    }

    #[test]
    fn a_key_that_is_not_down_costs_nothing() {
        let started = Instant::now();
        assert!(!still_down_after(Duration::from_secs(5), || false));
        assert!(started.elapsed() < Duration::from_millis(100));
    }

    #[test]
    fn a_start_with_the_key_up_and_nobody_watching_is_not_an_echo() {
        assert!(!is_release_echo());
        assert!(mark_key_seen_down().is_none());
    }

    #[test]
    fn a_press_nobody_is_holding_is_short() {
        // Nothing presses F23 on a test machine.
        assert_eq!(Hold::Short, classify(300).0);
    }
}
