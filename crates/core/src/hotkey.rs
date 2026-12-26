//! Keyboard chords as text.

use crate::text::{eq_ignore_case, is_blank, starts_with_ignore_case};
use std::fmt;

/// A keyboard chord, stored in the config as text (`Ctrl+Shift+Escape`) so the file stays
/// readable and hand-editable.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hotkey {
    pub virtual_key: u16,
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub windows: bool,
}

const EXTENDED_KEYS: &[u16] = &[
    0x21, 0x22, 0x23, 0x24, // PageUp, PageDown, End, Home
    0x25, 0x26, 0x27, 0x28, // Left, Up, Right, Down
    0x2C, 0x2D, 0x2E, // PrintScreen, Insert, Delete
    0x5B, 0x5C, 0x5D, // LWin, RWin, Apps
    0x6F, // Divide (keypad)
    0x90, // NumLock
    0xA3, 0xA5, // RControl, RMenu
    0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xAB, 0xAC, // browser keys
    0xAD, 0xAE, 0xAF, // volume mute / down / up
    0xB0, 0xB1, 0xB2, 0xB3, // media next / previous / stop / play-pause
    0xB4, 0xB5, 0xB6, 0xB7, // launch mail / media select / app1 / app2
];

/// The first name per key is canonical; the rest are aliases so a hand-typed `Esc` or `PgDn`
/// still parses.
const KEY_NAMES: &[(u16, &[&str])] = &[
    (0x08, &["Backspace", "Back"]),
    (0x09, &["Tab"]),
    (0x0D, &["Enter", "Return"]),
    (0x13, &["Pause", "Break"]),
    (0x14, &["CapsLock", "Capital"]),
    (0x1B, &["Escape", "Esc"]),
    (0x20, &["Space", "Spacebar"]),
    (0x21, &["PageUp", "PgUp", "Prior"]),
    (0x22, &["PageDown", "PgDn", "Next"]),
    (0x23, &["End"]),
    (0x24, &["Home"]),
    (0x25, &["Left", "LeftArrow"]),
    (0x26, &["Up", "UpArrow"]),
    (0x27, &["Right", "RightArrow"]),
    (0x28, &["Down", "DownArrow"]),
    (0x2C, &["PrintScreen", "PrtScn", "Snapshot"]),
    (0x2D, &["Insert", "Ins"]),
    (0x2E, &["Delete", "Del"]),
    (0x5D, &["Menu", "Apps", "ContextMenu"]),
    (0x90, &["NumLock"]),
    (0x91, &["ScrollLock", "Scroll"]),
    (0x6A, &["Multiply"]),
    (0x6B, &["Add"]),
    (0x6D, &["Subtract"]),
    (0x6E, &["Decimal"]),
    (0x6F, &["Divide"]),
    (0xAD, &["VolumeMute"]),
    (0xAE, &["VolumeDown"]),
    (0xAF, &["VolumeUp"]),
    (0xB0, &["MediaNext"]),
    (0xB1, &["MediaPrevious"]),
    (0xB2, &["MediaStop"]),
    (0xB3, &["MediaPlayPause"]),
    (0xBA, &[";", "Semicolon"]),
    (0xBB, &["=", "Equals"]),
    (0xBC, &[",", "Comma"]),
    (0xBD, &["-", "Minus"]),
    (0xBE, &[".", "Period"]),
    (0xBF, &["/", "Slash"]),
    (0xC0, &["`", "Backtick"]),
    (0xDB, &["[", "LeftBracket"]),
    (0xDC, &["\\", "Backslash"]),
    (0xDD, &["]", "RightBracket"]),
    (0xDE, &["'", "Quote"]),
];

/// The virtual key a name stands for. Letters, digits, F-keys and Num0-9 are generated rather
/// than listed.
fn key_from_name(name: &str) -> Option<u16> {
    if let Some((key, _)) = KEY_NAMES.iter().find(|(_, names)| names.iter().any(|alias| eq_ignore_case(name, alias))) {
        return Some(*key);
    }

    if let [byte] = name.as_bytes() {
        return match byte {
            b'a'..=b'z' => Some(0x41 + u16::from(byte - b'a')),
            b'A'..=b'Z' => Some(0x41 + u16::from(byte - b'A')),
            b'0'..=b'9' => Some(0x30 + u16::from(byte - b'0')),
            _ => None,
        };
    }

    let number = |digits: &str| -> Option<u16> {
        if digits.is_empty() || digits.len() > 2 || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }

        digits.parse().ok()
    };

    if name.len() >= 2 && starts_with_ignore_case(name, "F") {
        if let Some(n @ 1..=24) = name.get(1..).and_then(number) {
            return Some(0x6F + n);
        }
    }

    if name.len() == 4 && starts_with_ignore_case(name, "Num") {
        if let Some(n @ 0..=9) = name.get(3..).and_then(number) {
            return Some(0x60 + n);
        }
    }

    None
}

/// Splits on `+` but keeps a trailing `+` key, which would otherwise vanish into the separators:
/// `Ctrl++` is Ctrl plus the `+` key.
fn split_parts(text: &str) -> Vec<&str> {
    let mut parts: Vec<&str> = text.split('+').collect();
    let count = parts.len();
    if count >= 2 && parts[count - 1].is_empty() && parts[count - 2].is_empty() {
        parts.truncate(count - 2);
        parts.push("Add");
    }

    parts
}

impl Hotkey {
    /// A chord of one key and no modifiers.
    pub fn key(virtual_key: u16) -> Self {
        Self { virtual_key, ..Self::default() }
    }

    /// True for keys Windows expects the E0 prefix on. Getting this wrong is not cosmetic: the
    /// arrows and the numeric keypad share virtual-key codes and are told apart by this flag alone.
    pub fn is_extended(&self) -> bool {
        EXTENDED_KEYS.contains(&self.virtual_key)
    }

    /// True for the modifier keys themselves, which cannot be the tail of a chord.
    pub fn is_modifier_key(virtual_key: u16) -> bool {
        matches!(virtual_key, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C)
    }

    /// The canonical name of a key on its own: 0x1B becomes `Escape`.
    pub fn name_of(virtual_key: u16) -> String {
        if let Some((_, names)) = KEY_NAMES.iter().find(|(key, _)| *key == virtual_key) {
            return names[0].to_owned();
        }

        match virtual_key {
            0x41..=0x5A | 0x30..=0x39 => char::from(virtual_key as u8).to_string(),
            0x70..=0x87 => format!("F{}", virtual_key - 0x6F),
            0x60..=0x69 => format!("Num{}", virtual_key - 0x60),
            other => format!("0x{other:02X}"),
        }
    }

    /// Reads a chord. Nothing when it names no key, more than one, or only modifiers.
    pub fn parse(text: &str) -> Option<Self> {
        if is_blank(text) {
            return None;
        }

        let mut result = Self::default();
        let mut key = None;

        for part in split_parts(text).into_iter().map(str::trim).filter(|part| !part.is_empty()) {
            match part.to_lowercase().as_str() {
                "ctrl" | "control" | "ctl" => result.control = true,
                "alt" | "menu" => result.alt = true,
                "shift" => result.shift = true,
                "win" | "windows" | "meta" | "super" | "cmd" => result.windows = true,
                _ => {
                    if key.is_some() {
                        return None;
                    }

                    key = Some(key_from_name(part)?);
                }
            }
        }

        result.virtual_key = key.filter(|key| !Self::is_modifier_key(*key))?;
        Some(result)
    }
}

/// Round-trips through [`Hotkey::parse`]: `Ctrl+Alt+Shift+Win+Key`, in that order.
impl fmt::Display for Hotkey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (held, name) in [(self.control, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+"), (self.windows, "Win+")] {
            if held {
                f.write_str(name)?;
            }
        }

        f.write_str(&Self::name_of(self.virtual_key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_text() {
        for chord in ["Ctrl+Shift+Escape", "Alt+F4", "Win+V", "PrintScreen", "Ctrl+Alt+Shift+Win+Delete", "MediaPlayPause", "Num5", "F13", "Win+."] {
            let parsed = Hotkey::parse(chord).expect(chord);
            assert_eq!(chord, parsed.to_string());

            // The formatted form has to parse back to something equal, or the config would drift on save.
            assert_eq!(Some(parsed), Hotkey::parse(&parsed.to_string()));
        }
    }

    #[test]
    fn normalises_aliases_and_order() {
        for (input, expected) in [
            ("control+shift+ESCAPE", "Ctrl+Shift+Escape"),
            ("CTRL + ALT + del", "Ctrl+Alt+Delete"),
            ("meta+e", "Win+E"),
            ("Esc", "Escape"),
            ("PgDn", "PageDown"),
            ("Shift+Ctrl+A", "Ctrl+Shift+A"),
            ("Ctrl++", "Ctrl+Add"),
        ] {
            assert_eq!(expected, Hotkey::parse(input).expect(input).to_string());
        }
    }

    #[test]
    fn rejects_what_cannot_be_sent() {
        for input in ["", "   ", "Ctrl", "Ctrl+Shift", "Win", "NotAKey", "Ctrl+A+B", "F25", "Num10", "é"] {
            assert_eq!(None, Hotkey::parse(input), "{input}");
        }
    }

    #[test]
    fn modifiers_alone_are_never_a_shortcut() {
        // A chord whose key is itself a modifier would press and release nothing meaningful.
        assert!(Hotkey::is_modifier_key(0x10));
        assert!(Hotkey::is_modifier_key(0x5B));
        assert!(!Hotkey::is_modifier_key(0x1B));
    }

    #[test]
    fn marks_the_keys_that_need_the_extended_prefix() {
        // Arrows and the keypad share virtual-key codes; only this flag tells them apart, so a
        // regression here would silently send Num4 where Left was meant.
        for (chord, extended) in [("Left", true), ("Delete", true), ("Home", true), ("VolumeUp", true), ("A", false), ("F5", false), ("Num4", false)] {
            assert_eq!(extended, Hotkey::parse(chord).expect(chord).is_extended(), "{chord}");
        }
    }

    #[test]
    fn equality_ignores_nothing() {
        let baseline = Hotkey { virtual_key: 0x41, control: true, ..Hotkey::default() };
        assert_eq!(baseline, baseline.clone());
        assert_ne!(baseline, Hotkey { shift: true, ..baseline });
        assert_ne!(baseline, Hotkey { virtual_key: 0x42, ..baseline });
    }
}
