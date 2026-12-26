//! Starting things: apps, files, and the other executable of this package.

use crate::config::KeyAction;
use crate::text::{describe_last_error, directory_name, expand_environment, is_blank, is_path_rooted, wide};
use crate::{log, paths};
use std::path::Path;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    AO_NONE, ApplicationActivationManager, IApplicationActivationManager, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};
use windows::core::{PCWSTR, w};

/// The executable that owns every window: settings, the palette, the tray icon, failure balloons.
pub const APP_EXE: &str = "AntiPilot.exe";

/// COM for the lifetime of one launch. The key path pays for it only when it needs it.
struct ComScope(bool);

impl ComScope {
    fn enter() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
    }
}

impl Drop for ComScope {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// How the shell should start something, beyond what to start.
#[derive(Clone, Copy, Default)]
struct Manner {
    /// With no window at all.
    hidden: bool,

    /// Elevated: the shell's `runas` verb, which has Windows ask for consent first.
    elevated: bool,
}

fn run_shell(file: &str, parameters: &str, directory: &str) -> bool {
    run_shell_in(file, parameters, directory, Manner::default())
}

fn run_shell_in(file: &str, parameters: &str, directory: &str, manner: Manner) -> bool {
    let (file, parameters, directory) = (wide(file), wide(parameters), wide(directory));
    let optional = |text: &[u16]| if text.len() > 1 { PCWSTR(text.as_ptr()) } else { PCWSTR::null() };

    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: if manner.elevated { w!("runas") } else { PCWSTR::null() },
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: optional(&parameters),
        lpDirectory: optional(&directory),
        nShow: if manner.hidden { SW_HIDE.0 } else { SW_SHOWNORMAL.0 },
        ..Default::default()
    };

    unsafe { ShellExecuteExW(&mut info) }.is_ok()
}

fn activate_packaged(aumid: &str) -> windows::core::Result<u32> {
    let name = wide(aumid);
    unsafe {
        let manager: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        manager.ActivateApplication(PCWSTR(name.as_ptr()), PCWSTR::null(), AO_NONE)
    }
}

/// Launches an entry of the Apps folder. Packaged apps (AUMIDs, which contain `!`) go through
/// the activation manager; everything else is handed to the shell as `shell:AppsFolder\...`.
pub fn apps_folder_item(parsing_name: &str) -> Result<(), String> {
    let _com = ComScope::enter();

    if parsing_name.contains('!') {
        match activate_packaged(parsing_name) {
            Ok(process_id) => {
                log::write(format!("Activated '{parsing_name}' (pid {process_id})."));
                return Ok(());
            }
            Err(error) => log::write(format!("Activating '{parsing_name}' failed ({error}); falling back to the shell.")),
        }
    }

    // Works for both packaged and classic Start-menu entries.
    if run_shell("explorer.exe", &format!("shell:AppsFolder\\{parsing_name}"), "") {
        Ok(())
    } else {
        Err(format!("Could not open '{parsing_name}': {}", describe_last_error()))
    }
}

/// Hands a File action to the shell: a program, a document, a folder or a URL, with its
/// arguments and start-in folder, hidden or elevated when the action asks for that.
pub fn file(action: &KeyAction) -> Result<(), String> {
    let _com = ComScope::enter();

    let file_name = expand_environment(&action.path);
    let arguments = if is_blank(&action.arguments) { String::new() } else { expand_environment(&action.arguments) };

    let directory = if !is_blank(&action.working_directory) {
        expand_environment(&action.working_directory)
    } else if is_path_rooted(&file_name) && Path::new(directory_name(&file_name)).is_dir() {
        directory_name(&file_name).to_owned()
    } else {
        String::new()
    };

    let manner = Manner { hidden: action.hidden, elevated: action.elevated };
    log::write(format!(
        "Launching '{file_name}' {arguments}{}{}",
        if manner.hidden { " (hidden)" } else { "" },
        if manner.elevated { " (as administrator)" } else { "" }
    ));
    if run_shell_in(&file_name, &arguments, &directory, manner) {
        Ok(())
    } else {
        Err(format!("Could not start '{file_name}': {}", describe_last_error()))
    }
}

/// Starts an executable that ships next to this one, with arguments, without waiting.
pub fn sibling(exe_name: &str, arguments: &[&str]) -> bool {
    let exe = paths::sibling(exe_name);
    match std::process::Command::new(&exe).args(arguments).spawn() {
        Ok(_) => true,
        Err(error) => {
            log::write(format!("Could not start '{}': {error}", exe.display()));
            false
        }
    }
}

/// Starts the app executable with the given arguments. This is how the parts that need a window
/// are reached from the key path, which deliberately has none.
pub fn app(arguments: &[&str]) -> bool {
    sibling(APP_EXE, arguments)
}

/// Hands anything the shell understands to the shell: a path, a URL, an `ms-settings:` link.
pub fn open(target: &str) -> bool {
    let _com = ComScope::enter();
    run_shell(target, "", "")
}
