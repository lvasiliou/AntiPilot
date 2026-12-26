//! What makes a classic popup menu look at home on Windows 11: following the light or dark app
//! theme, and an icon next to each item.

use antipilot_core::config::Theme;
use std::cell::Cell;
use antipilot_core::text::wide;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, CreateFontW, DIB_RGB_COLORS, DT_CENTER, DT_NOCLIP,
    DT_SINGLELINE, DT_VCENTER, DeleteDC, DeleteObject, DrawTextW, FONT_CHARSET, FW_NORMAL, HBITMAP, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
use windows::core::{PCSTR, w};

thread_local! {
    /// The theme the menu about to open is in, set by [`follow`] and read by [`glyph_bitmap`].
    static DARK: Cell<bool> = const { Cell::new(false) };
}

/// Puts this process's popup menus in the theme the user chose: light, dark, or whichever
/// Windows is in. Left alone they are light whatever anyone chose.
///
/// Windows has no documented switch for this: these are the two uxtheme exports, known only by
/// ordinal, that Explorer and every dark-mode-aware Win32 app use. If a future Windows drops
/// them the menu is simply light again.
pub fn follow(theme: Theme) {
    const SET_PREFERRED_APP_MODE: usize = 135;
    const FLUSH_MENU_THEMES: usize = 136;
    let mode = match crate::showcase::theme(theme) {
        Theme::System => 1,
        Theme::Dark => 2,
        Theme::Light => 3,
    };
    DARK.set(crate::theme::is_dark(theme));

    unsafe {
        let Ok(uxtheme) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        if let Some(set_mode) = GetProcAddress(uxtheme, PCSTR(SET_PREFERRED_APP_MODE as *const u8)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
            set_mode(mode);
        }

        if let Some(flush) = GetProcAddress(uxtheme, PCSTR(FLUSH_MENU_THEMES as *const u8)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            flush();
        }
    }
}

/// Turns what GDI drew in white on black into a premultiplied pixel of `colour`: GDI text
/// leaves the alpha channel empty, so the coverage has to be read back out of the colour.
fn tint(pixel: u32, colour: (u8, u8, u8)) -> u32 {
    let coverage = (pixel & 0xFF).max((pixel >> 8) & 0xFF).max((pixel >> 16) & 0xFF);
    let scale = |channel: u8| u32::from(channel) * coverage / 255;
    (coverage << 24) | (scale(colour.0) << 16) | (scale(colour.1) << 8) | scale(colour.2)
}

/// A menu-sized bitmap of one icon-font glyph, in the colour menu text has under the current
/// theme. The caller deletes it once the menu has closed.
pub fn glyph_bitmap(glyph: &str, enabled: bool) -> Option<HBITMAP> {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16);
    let colour = match (DARK.get(), enabled) {
        (true, true) => (0xFF, 0xFF, 0xFF),
        (false, true) => (0x1B, 0x1B, 0x1B),
        (_, false) => (0x80, 0x80, 0x80),
    };

    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    unsafe {
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            return None;
        }

        let context = CreateCompatibleDC(None);
        // Greyscale smoothing, not ClearType: its coloured fringes are not coverage.
        let font = CreateFontW(-(size * 5 / 6), 0, 0, 0, FW_NORMAL.0 as i32, 0, 0, 0, FONT_CHARSET(1), Default::default(), Default::default(), ANTIALIASED_QUALITY, 0, w!("Segoe Fluent Icons"));
        let previous_bitmap = SelectObject(context, bitmap.into());
        let previous_font = SelectObject(context, font.into());
        SetBkMode(context, TRANSPARENT);
        SetTextColor(context, COLORREF(0x00FF_FFFF));

        let mut text = wide(glyph);
        text.pop();
        let mut bounds = RECT { left: 0, top: 0, right: size, bottom: size };
        DrawTextW(context, &mut text, &mut bounds, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOCLIP);

        SelectObject(context, previous_font);
        SelectObject(context, previous_bitmap);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(context);

        for pixel in std::slice::from_raw_parts_mut(bits.cast::<u32>(), (size * size) as usize) {
            *pixel = tint(*pixel, colour);
        }

        Some(bitmap)
    }
}

#[cfg(test)]
mod tests {
    use super::tint;

    #[test]
    fn empty_pixels_stay_transparent() {
        assert_eq!(tint(0x0000_0000, (0xFF, 0xFF, 0xFF)), 0);
    }

    #[test]
    fn covered_pixels_take_the_colour_premultiplied() {
        assert_eq!(tint(0x00FF_FFFF, (0x1B, 0x1B, 0x1B)), 0xFF1B_1B1B);
        assert_eq!(tint(0x0080_8080, (0xFF, 0xFF, 0xFF)), 0x8080_8080);
    }
}
