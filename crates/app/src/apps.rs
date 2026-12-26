//! The installed-apps list, from `shell:AppsFolder`: what the Start menu shows, Store apps included.

use crate::{package, png};
use antipilot_core::log;
use antipilot_core::text::{expand_environment, is_blank, starts_with_ignore_case, wide};
use std::path::Path;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP, ReleaseDC,
};
use windows::Win32::System::Com::{CoTaskMemFree, COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::Storage::FileSystem::SearchPathW;
use windows::Win32::UI::Shell::{
    ASSOCF_NONE, ASSOCSTR_EXECUTABLE, AssocQueryStringW, BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, IShellItemImageFactory, KF_FLAG_DEFAULT, SHCreateItemFromParsingName,
    SHGetKnownFolderItem, SIGDN, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
};
use windows::core::{Interface, PCWSTR};

/// One entry of the Apps folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,

    /// What the shell calls it: an AUMID for a packaged app, a path-like name for a classic one.
    pub parsing_name: String,
}

/// The names this app's own manifest entries carry. Offering the key its own entry would be a loop.
const OWN_NAMES: [&str; 3] = ["AntiPilot", "AntiPilot Settings", "AntiPilot tray icon"];

/// COM on a thread that does not otherwise have it, for the lifetime of one piece of shell work.
struct Apartment(bool);

impl Apartment {
    fn enter() -> Self {
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

/// A sideload or Store build of this app, whichever the package family: `AntiPilot_<13 chars>!`,
/// at the start of the parsing name or after a publisher prefix and a dot.
fn looks_like_our_family(parsing_name: &str) -> bool {
    const MARKER: &str = "AntiPilot_";
    parsing_name.match_indices(MARKER).any(|(at, _)| {
        let after_prefix = at == 0 || parsing_name.as_bytes()[at - 1] == b'.';
        let rest = &parsing_name.as_bytes()[at + MARKER.len()..];
        after_prefix
            && rest.len() > 13
            && rest[13] == b'!'
            && rest[..13].iter().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    })
}

fn is_self(name: &str, parsing_name: &str, own_family: Option<&str>) -> bool {
    own_family.is_some_and(|family| starts_with_ignore_case(parsing_name, &format!("{family}!")))
        || looks_like_our_family(parsing_name)
        || OWN_NAMES.iter().any(|own| own.eq_ignore_ascii_case(name))
}

fn display_name(item: &IShellItem, kind: SIGDN) -> String {
    unsafe {
        match item.GetDisplayName(kind) {
            Ok(text) => {
                let result = text.to_string().unwrap_or_default();
                CoTaskMemFree(Some(text.0.cast()));
                result
            }
            Err(_) => String::new(),
        }
    }
}

fn item_for(parsing_name: &str) -> Option<IShellItem> {
    let path = wide(&format!("shell:AppsFolder\\{parsing_name}"));
    unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None) }.ok()
}

/// Every installed app, sorted by name. Slow enough (hundreds of shell items) to belong on a
/// background thread.
pub fn enumerate() -> Vec<Entry> {
    let _apartment = Apartment::enter();
    let own_family = package::family_name();

    let items: windows::core::Result<IEnumShellItems> = unsafe {
        SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
            .and_then(|folder| folder.BindToHandler(None, &BHID_EnumItems))
    };

    let Ok(items) = items else {
        log::write("Could not open the Apps folder; cannot list installed apps.");
        return Vec::new();
    };

    let mut result = Vec::new();
    loop {
        let mut slot = [None];
        if unsafe { items.Next(&mut slot, None) }.is_err() {
            break;
        }

        let Some(item) = slot[0].take() else { break };
        let name = display_name(&item, SIGDN_NORMALDISPLAY);
        let parsing_name = display_name(&item, SIGDN_PARENTRELATIVEPARSING);
        if !is_blank(&name) && !is_blank(&parsing_name) && !is_self(&name, &parsing_name, own_family.as_deref()) {
            result.push(Entry { name, parsing_name });
        }
    }

    result.sort_by_cached_key(|entry| entry.name.to_lowercase());
    result
}

/// True when the Apps folder still has an entry by this name.
pub fn exists(parsing_name: &str) -> bool {
    let _apartment = Apartment::enter();
    item_for(parsing_name).is_some()
}

fn bitmap_to_png(bitmap: HBITMAP) -> Option<Vec<u8>> {
    let mut info = BITMAP::default();
    unsafe {
        if GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some((&raw mut info).cast())) == 0 {
            return None;
        }
    }

    if info.bmBitsPixel != 32 || info.bmWidth <= 0 || info.bmHeight <= 0 {
        return None;
    }

    // Ask GDI for the pixels top-down, whichever way the DIB section stores them.
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: info.bmWidth,
            biHeight: -info.bmHeight,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mut pixels = vec![0u8; info.bmWidth as usize * info.bmHeight as usize * 4];
    let lines = unsafe {
        let screen = GetDC(None);
        let lines = GetDIBits(screen, bitmap, 0, info.bmHeight as u32, Some(pixels.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
        ReleaseDC(None, screen);
        lines
    };

    (lines == info.bmHeight).then(|| png::encode_bgra_premultiplied(info.bmWidth as u32, info.bmHeight as u32, &pixels))
}

fn text_from(buffer: &[u16]) -> String {
    String::from_utf16_lossy(&buffer[..buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len())])
}

/// The program Windows opens `scheme:` links with: the default browser, for `https`.
fn handler_of(scheme: &str) -> Option<String> {
    let scheme = wide(scheme);
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let found = unsafe {
        AssocQueryStringW(ASSOCF_NONE, ASSOCSTR_EXECUTABLE, PCWSTR(scheme.as_ptr()), PCWSTR::null(), Some(windows::core::PWSTR(buffer.as_mut_ptr())), &mut length)
    };
    found.is_ok().then(|| text_from(&buffer)).filter(|path| !path.is_empty())
}

/// Where a bare name such as `notepad.exe` is found, the way starting it would find it.
fn on_search_path(name: &str) -> Option<String> {
    let (name, extension) = (wide(name), wide(".exe"));
    let mut buffer = [0u16; 1024];
    let length = unsafe { SearchPathW(PCWSTR::null(), PCWSTR(name.as_ptr()), PCWSTR(extension.as_ptr()), Some(&mut buffer), None) } as usize;
    (length > 0 && length < buffer.len()).then(|| text_from(&buffer))
}

/// The file whose icon stands for `target`, which is whatever a File action can hold: a path, a
/// bare program name, or a link. A link has no file, so it borrows its handler's: for a web
/// address, the default browser.
fn file_standing_for(target: &str) -> Option<String> {
    let target = expand_environment(target.trim().trim_matches('"'));
    if Path::new(&target).exists() {
        return Some(target);
    }

    let scheme_end = target.find(':').filter(|&colon| colon > 1)?;
    let scheme = &target[..scheme_end];
    if scheme.chars().all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter)) {
        return handler_of(scheme);
    }

    None
}

fn image_of(item: IShellItem, size: i32) -> Option<Vec<u8>> {
    let factory: IShellItemImageFactory = item.cast().ok()?;
    let bitmap = unsafe { factory.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK) }.ok()?;
    let png = bitmap_to_png(bitmap);
    unsafe {
        let _ = DeleteObject(bitmap.into());
    }

    png
}

/// An app's icon as PNG bytes, at least `size` pixels square where the app has one that large.
pub fn icon_png(parsing_name: &str, size: i32) -> Option<Vec<u8>> {
    let _apartment = Apartment::enter();
    image_of(item_for(parsing_name)?, size)
}

/// The icon Explorer would show for what a File action opens: the program's own, the document
/// type's, the folder's, or for a link the icon of the program that opens it.
pub fn file_icon_png(target: &str, size: i32) -> Option<Vec<u8>> {
    let _apartment = Apartment::enter();
    let file = file_standing_for(target).or_else(|| on_search_path(&expand_environment(target.trim())))?;
    let path = wide(&file);
    image_of(unsafe { SHCreateItemFromParsingName(PCWSTR(path.as_ptr()), None) }.ok()?, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_its_own_entries_whatever_the_package_family() {
        assert!(looks_like_our_family("AntiPilot_abcdefgh12345!Tray"));
        assert!(looks_like_our_family("5676LambrosVasiliou.AntiPilot_abcdefgh12345!AntiPilot"));
        assert!(!looks_like_our_family("NotAntiPilot_abcdefgh12345!App"));
        assert!(!looks_like_our_family("AntiPilot_short!App"));
        assert!(!looks_like_our_family("AntiPilot_ABCDEFGH12345!App"));
        assert!(is_self("AntiPilot Settings", "anything", None));
        assert!(is_self("Other", "Family_x!Settings", Some("family_x")));
        assert!(!is_self("Calculator", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", Some("Family_x")));
    }

    #[test]
    fn lists_what_the_start_menu_lists() {
        let apps = enumerate();
        assert!(apps.len() > 5, "only {} apps", apps.len());
        assert!(apps.windows(2).all(|pair| pair[0].name.to_lowercase() <= pair[1].name.to_lowercase()));
        assert!(exists(&apps[0].parsing_name));
        assert!(!exists("NoSuchPublisher.NoSuchApp_0000000000000!App"));
    }

    #[test]
    fn files_folders_programs_and_links_have_icons() {
        for target in ["%WINDIR%", "%WINDIR%\\explorer.exe", "notepad", "https://example.com", "mailto:someone@example.com"] {
            let png = file_icon_png(target, 32);
            // No mail program is no failure; everything else every Windows has.
            if !target.starts_with("mailto") {
                assert_eq!(&png.unwrap_or_else(|| panic!("no icon for {target}"))[1..4], b"PNG");
            }
        }

        assert!(file_icon_png("Z:\\no\\such\\thing.xyz", 32).is_none());
        assert!(file_icon_png("no-such-program-anywhere", 32).is_none());
    }

    #[test]
    fn an_installed_app_has_an_icon() {
        let apps = enumerate();
        let png = apps.iter().take(20).find_map(|app| icon_png(&app.parsing_name, 32)).expect("no icon among the first twenty apps");
        assert_eq!(&png[1..4], b"PNG");
    }
}
