//! Synthesised keyboard input.

use crate::hotkey::Hotkey;
use crate::log;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput, VIRTUAL_KEY, VK_APPS, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

/// One modifier key as it is sent: its sided virtual key, scan code, and whether it is extended.
#[derive(Clone, Copy)]
struct Modifier(VIRTUAL_KEY, u16, bool);

// Left-hand modifiers are what a chord is built from: the generic VK_CONTROL and friends are
// fine for GetKeyState but some applications test specifically for the sided codes.
const LEFT_CONTROL: Modifier = Modifier(VK_LCONTROL, 0x1D, false);
const LEFT_ALT: Modifier = Modifier(VK_LMENU, 0x38, false);
const LEFT_SHIFT: Modifier = Modifier(VK_LSHIFT, 0x2A, false);
const LEFT_WIN: Modifier = Modifier(VK_LWIN, 0x5B, true);

const EVERY_MODIFIER: [Modifier; 8] = [
    LEFT_WIN,
    Modifier(VK_RWIN, 0x5C, true),
    LEFT_SHIFT,
    Modifier(VK_RSHIFT, 0x36, false),
    LEFT_CONTROL,
    Modifier(VK_RCONTROL, 0x1D, true),
    LEFT_ALT,
    Modifier(VK_RMENU, 0x38, true),
];

fn key_input(virtual_key: VIRTUAL_KEY, scan: u16, extended: bool, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if extended {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }

    if up {
        flags |= KEYEVENTF_KEYUP;
    }

    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: virtual_key, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

fn modifier_input(modifier: Modifier, up: bool) -> INPUT {
    key_input(modifier.0, modifier.1, modifier.2, up)
}

fn is_down(virtual_key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(i32::from(virtual_key.0)) < 0 }
}

fn send(events: &[INPUT]) -> usize {
    if events.is_empty() { 0 } else { unsafe { SendInput(events, size_of::<INPUT>() as i32) as usize } }
}

/// Acts as the Menu / context-menu key.
pub fn send_menu_key() {
    send_hotkey(&Hotkey::key(VK_APPS.0));
}

/// Lets go of any modifier the user is still holding. The key that started this process is
/// often Win+C, and a chord or a launch that arrives with Win still down means something else.
pub fn release_stuck_modifiers() {
    let mut events = Vec::new();
    if is_down(VK_LWIN) || is_down(VK_RWIN) {
        // Releasing Win on its own pops the Start menu. Tapping a harmless key while it is still
        // held makes Windows treat it as a chord and swallow the Start menu.
        events.push(key_input(VK_CONTROL, 0x1D, false, false));
        events.push(key_input(VK_CONTROL, 0x1D, false, true));
    }

    events.extend(EVERY_MODIFIER.into_iter().filter(|modifier| is_down(modifier.0)).map(|modifier| modifier_input(modifier, true)));
    send(&events);
}

/// Sends a chord into whatever has focus.
pub fn send_hotkey(hotkey: &Hotkey) {
    release_stuck_modifiers();

    let held: Vec<Modifier> =
        [(hotkey.control, LEFT_CONTROL), (hotkey.alt, LEFT_ALT), (hotkey.shift, LEFT_SHIFT), (hotkey.windows, LEFT_WIN)]
            .into_iter()
            .filter_map(|(wanted, modifier)| wanted.then_some(modifier))
            .collect();

    let key = VIRTUAL_KEY(hotkey.virtual_key);
    let scan = unsafe { MapVirtualKeyW(u32::from(hotkey.virtual_key), MAPVK_VK_TO_VSC) } as u16;

    let mut events: Vec<INPUT> = held.iter().map(|modifier| modifier_input(*modifier, false)).collect();
    events.push(key_input(key, scan, hotkey.is_extended(), false));
    events.push(key_input(key, scan, hotkey.is_extended(), true));

    // Released in the reverse order they went down, so the chord unwinds cleanly.
    events.extend(held.iter().rev().map(|modifier| modifier_input(*modifier, true)));

    let sent = send(&events);
    if sent != events.len() {
        log::write(format!(
            "SendInput sent {sent}/{} events for {hotkey}: {}. The focused window is probably running elevated \
             (UIPI blocks input from a normal process).",
            events.len(),
            crate::text::describe_last_error()
        ));
        return;
    }

    let target = unsafe { GetForegroundWindow() };
    log::write(if target.is_invalid() {
        format!("Sent {hotkey}, but no window has focus (locked session?), so nothing will react.")
    } else {
        format!("Sent {hotkey} to window {:#X}.", target.0 as usize)
    });
}
