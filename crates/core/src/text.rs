//! String helpers shared by everything that talks to Win32.

use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::core::PCWSTR;

/// UTF-16 with the terminator Win32 expects.
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// UTF-16 up to the first terminator. Unpaired surrogates become U+FFFD rather than an error.
pub fn from_wide(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

fn folded(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(char::to_lowercase)
}

/// Ordinal and case-insensitive: the comparison the config's process names are matched with.
pub fn eq_ignore_case(left: &str, right: &str) -> bool {
    folded(left).eq(folded(right))
}

pub fn starts_with_ignore_case(text: &str, prefix: &str) -> bool {
    let mut rest = folded(text);
    folded(prefix).all(|expected| rest.next() == Some(expected))
}

pub fn ends_with_ignore_case(text: &str, suffix: &str) -> bool {
    let text: Vec<char> = folded(text).collect();
    let suffix: Vec<char> = folded(suffix).collect();
    text.ends_with(&suffix)
}

/// True for empty-or-whitespace, which is what every "is this set" check means.
pub fn is_blank(text: &str) -> bool {
    text.chars().all(char::is_whitespace)
}

/// `%VAR%` expansion. Unknown variables are left as written, as the shell leaves them.
pub fn expand_environment(text: &str) -> String {
    let source = wide(text);
    let needed = unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), None) };
    if needed == 0 {
        return text.to_owned();
    }

    let mut buffer = vec![0u16; needed as usize];
    let written = unsafe { ExpandEnvironmentStringsW(PCWSTR(source.as_ptr()), Some(&mut buffer)) };
    if written == 0 || written > needed {
        return text.to_owned();
    }

    from_wide(&buffer)
}

/// The file name at the end of a path, without its extension. `C:\x\chrome.exe` gives `chrome`.
pub fn file_name_without_extension(path: &str) -> &str {
    let name = path.rfind(['\\', '/']).map_or(path, |slash| &path[slash + 1..]);
    name.rfind('.').map_or(name, |dot| &name[..dot])
}

/// Everything before the last separator, or empty when there is none.
pub fn directory_name(path: &str) -> &str {
    path.rfind(['\\', '/']).map_or("", |slash| &path[..slash])
}

/// `C:\...` or `\\server\...`.
pub fn is_path_rooted(path: &str) -> bool {
    let mut chars = path.chars();
    match (chars.next(), chars.next()) {
        (Some(_), Some(':')) => true,
        (Some('\\' | '/'), _) => true,
        _ => false,
    }
}

/// The text of a Win32 error code.
pub fn describe_error(code: u32) -> String {
    let text = std::io::Error::from_raw_os_error(code as i32).to_string();
    let message = text.rfind(" (os error").map_or(text.as_str(), |cut| &text[..cut]).trim();
    if message.is_empty() { format!("error {code}") } else { message.to_owned() }
}

/// The text of the calling thread's last Win32 error.
pub fn describe_last_error() -> String {
    describe_error(std::io::Error::last_os_error().raw_os_error().unwrap_or(0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers_behave_like_the_paths_they_are_given() {
        assert_eq!("chrome", file_name_without_extension(r"C:\a\chrome.exe"));
        assert_eq!("foo.bar", file_name_without_extension("foo.bar.exe"));
        assert_eq!(r"C:\a", directory_name(r"C:\a\chrome.exe"));
        assert!(is_path_rooted(r"C:\x") && is_path_rooted(r"\\server\share") && !is_path_rooted("notepad"));
        assert!(is_blank("") && is_blank(" \t") && !is_blank(" x "));
        assert!(eq_ignore_case("CHROME", "chrome") && !eq_ignore_case("chrome", "chrom"));
        assert!(ends_with_ignore_case("a.EXE", ".exe") && starts_with_ignore_case("ANTIPILOT-KEY://", "antipilot-key:"));
    }

    #[test]
    fn expands_known_variables_and_leaves_unknown_ones() {
        // SAFETY: no other test reads or writes this variable.
        unsafe { std::env::set_var("ANTIPILOT_TEST", "expanded") };
        assert_eq!("a expanded b", expand_environment("a %ANTIPILOT_TEST% b"));
        assert_eq!("%NOPE_NOT_SET%", expand_environment("%NOPE_NOT_SET%"));
    }

    #[test]
    fn describes_errors_in_words() {
        assert!(!describe_error(2).contains("os error"));
        assert!(!describe_error(2).is_empty());
    }
}
