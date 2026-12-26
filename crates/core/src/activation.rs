//! How this process was started: its arguments and its package identity.

use crate::text::{from_wide, starts_with_ignore_case};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::Storage::Packaging::Appx::GetCurrentApplicationUserModelId;
use windows::core::PWSTR;

const SCHEME: &str = "antipilot-key:";

/// The value of one query-string key, or empty. Enough for `state=Down`; nothing is percent-encoded.
fn query_value<'a>(uri: &'a str, key: &str) -> &'a str {
    let Some((_, query)) = uri.split_once('?') else { return "" };
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .map_or("", |(_, value)| value)
}

/// The press state Windows passed in a URI activation, or `Tap` for a bare launch.
pub fn state(arguments: &[String]) -> &str {
    arguments
        .iter()
        .find(|argument| starts_with_ignore_case(argument, SCHEME))
        .map(|uri| query_value(uri, "state"))
        .filter(|state| !state.is_empty())
        .unwrap_or("Tap")
}

/// This process's AUMID, or empty when it is running unpackaged.
pub fn current_aumid() -> String {
    let mut length = 0u32;
    if unsafe { GetCurrentApplicationUserModelId(&mut length, None) } != ERROR_INSUFFICIENT_BUFFER || length == 0 {
        return String::new();
    }

    let mut buffer = vec![0u16; length as usize];
    if unsafe { GetCurrentApplicationUserModelId(&mut length, Some(PWSTR(buffer.as_mut_ptr()))) } != ERROR_SUCCESS {
        return String::new();
    }

    from_wide(&buffer)
}

/// The part of an AUMID after the `!`: which `<Application>` of the package this process is.
pub fn application_id(aumid: &str) -> &str {
    aumid.rsplit_once('!').map_or("", |(_, id)| id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_owned()).collect()
    }

    #[test]
    fn the_state_comes_from_the_uri_or_defaults_to_tap() {
        assert_eq!("Tap", state(&[]));
        assert_eq!("Tap", state(&args(&["--key"])));
        assert_eq!("Down", state(&args(&["antipilot-key:?state=Down"])));
        assert_eq!("Up", state(&args(&["ANTIPILOT-KEY://?other=1&state=Up"])));
        assert_eq!("Tap", state(&args(&["antipilot-key://?state="])));
        assert_eq!("Tap", state(&args(&["antipilot-key:"])));
    }

    #[test]
    fn the_application_id_is_what_follows_the_bang() {
        assert_eq!("Tray", application_id("Family_abc!Tray"));
        assert_eq!("", application_id(""));
    }
}
