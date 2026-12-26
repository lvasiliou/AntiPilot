//! This process's package identity, when it has one.

use antipilot_core::text::from_wide;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::Packaging::Appx::{GetCurrentPackageFamilyName, GetCurrentPackageFullName};
use windows::core::PWSTR;

/// The package family name, or nothing when running unpackaged.
pub fn family_name() -> Option<String> {
    let mut length = 0u32;
    unsafe {
        let _ = GetCurrentPackageFamilyName(&mut length, None);
        if length == 0 {
            return None;
        }

        let mut buffer = vec![0u16; length as usize];
        (GetCurrentPackageFamilyName(&mut length, Some(PWSTR(buffer.as_mut_ptr()))) == ERROR_SUCCESS).then(|| from_wide(&buffer))
    }
}

/// The AUMID of one `<Application>` of this package.
pub fn aumid_of(application_id: &str) -> Option<String> {
    family_name().map(|family| format!("{family}!{application_id}"))
}

/// `major.minor.build` of the installed package, or nothing when running unpackaged.
pub fn version() -> Option<String> {
    let mut length = 0u32;
    let full_name = unsafe {
        let _ = GetCurrentPackageFullName(&mut length, None);
        if length == 0 {
            return None;
        }

        let mut buffer = vec![0u16; length as usize];
        if GetCurrentPackageFullName(&mut length, Some(PWSTR(buffer.as_mut_ptr()))) != ERROR_SUCCESS {
            return None;
        }

        from_wide(&buffer)
    };

    // Name_Major.Minor.Build.Revision_Architecture_ResourceId_PublisherId
    let version = full_name.split('_').nth(1)?;
    Some(version.splitn(4, '.').take(3).collect::<Vec<_>>().join("."))
}
