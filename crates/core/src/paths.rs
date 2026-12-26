//! Where the settings and the log live, and where this executable's neighbours are.

use std::path::PathBuf;

/// `%LOCALAPPDATA%\AntiPilot`.
pub fn config_directory() -> PathBuf {
    let mut base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
    base.push("AntiPilot");
    base
}

pub fn config_path() -> PathBuf {
    config_directory().join("config.json")
}

/// The folder this executable was started from.
pub fn own_directory() -> PathBuf {
    std::env::current_exe().ok().and_then(|exe| exe.parent().map(PathBuf::from)).unwrap_or_default()
}

/// An executable that ships next to this one.
pub fn sibling(file_name: &str) -> PathBuf {
    own_directory().join(file_name)
}
