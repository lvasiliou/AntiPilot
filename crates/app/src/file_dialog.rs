//! The system's open and save dialogs.

use antipilot_core::text::wide;
use std::path::PathBuf;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FOS_FILEMUSTEXIST, FOS_OVERWRITEPROMPT, FileOpenDialog, FileSaveDialog, IFileDialog, SIGDN_FILESYSPATH};
use windows::core::PCWSTR;

/// What a dialog offers in its file-type list: a name and a pattern such as `*.exe;*.lnk`.
pub type Filter<'a> = (&'a str, &'a str);

fn show(dialog: &IFileDialog, owner: HWND, title: &str, filters: &[Filter], default_name: &str) -> Option<PathBuf> {
    let wide_filters: Vec<(Vec<u16>, Vec<u16>)> = filters.iter().map(|(name, pattern)| (wide(name), wide(pattern))).collect();
    let specs: Vec<COMDLG_FILTERSPEC> = wide_filters
        .iter()
        .map(|(name, pattern)| COMDLG_FILTERSPEC { pszName: PCWSTR(name.as_ptr()), pszSpec: PCWSTR(pattern.as_ptr()) })
        .collect();

    let (title, default_name) = (wide(title), wide(default_name));
    unsafe {
        dialog.SetFileTypes(&specs).ok()?;
        dialog.SetTitle(PCWSTR(title.as_ptr())).ok()?;
        if default_name.len() > 1 {
            dialog.SetFileName(PCWSTR(default_name.as_ptr())).ok()?;
            let _ = dialog.SetDefaultExtension(PCWSTR(wide("json").as_ptr()));
        }

        // Cancelling comes back as an error, which is as much of an answer as is needed.
        dialog.Show(Some(owner)).ok()?;
        let path = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let result = path.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(path.0.cast()));
        result
    }
}

/// Asks for an existing file. Nothing when the user cancels.
pub fn open(owner: HWND, title: &str, filters: &[Filter]) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_FILEMUSTEXIST).ok()?;
        show(&dialog, owner, title, filters, "")
    }
}

/// Asks where to save. Nothing when the user cancels.
pub fn save(owner: HWND, title: &str, filters: &[Filter], default_name: &str) -> Option<PathBuf> {
    unsafe {
        let dialog: IFileDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        dialog.SetOptions(dialog.GetOptions().ok()? | FOS_OVERWRITEPROMPT).ok()?;
        show(&dialog, owner, title, filters, default_name)
    }
}

/// Splits a `Name|pattern|Name|pattern` string, the shape the string tables carry filters in.
pub fn parse_filters(text: &str) -> Vec<Filter<'_>> {
    let parts: Vec<&str> = text.split('|').collect();
    parts.chunks_exact(2).map(|pair| (pair[0], pair[1])).collect()
}
