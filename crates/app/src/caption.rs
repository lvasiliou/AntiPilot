//! The colour of the minimise, maximise and close buttons of a window whose theme is not
//! Windows' own.
//!
//! WinUI draws those three in the colours of the system's app theme whatever theme the window's
//! content has been given, so a light window on a dark system gets white glyphs on a near-white
//! title bar. The title bar can be told the colours outright, which is what this does; for
//! "same as Windows" it takes them back, and WinUI's own choice is right again.
//!
//! Reached by vtable slot, as in `mirror.rs` and for the same reason.

use crate::mirror::{method, query, statics};
use antipilot_core::config::Theme;
use core::ffi::c_void;
use windows::Foundation::IReference;
use windows::UI::Color;
use windows::Win32::Foundation::HWND;
use windows::core::{GUID, HRESULT, IUnknown, Interface};

const APP_WINDOW: &str = "Microsoft.UI.Windowing.AppWindow";
const APP_WINDOW_STATICS: GUID = GUID::from_u128(0x3c315c24_d540_5d72_b518_b226b83627cb);
const GET_FROM_WINDOW_ID: usize = 9;

const APP_WINDOW_INTERFACE: GUID = GUID::from_u128(0xcfa788b3_643b_5c5e_ad4e_321d48a82acd);
const GET_TITLE_BAR: usize = 16;

const TITLE_BAR: GUID = GUID::from_u128(0x5574efa2_c91c_5700_a363_539c71a7aaf4);
const SET_BUTTON_FOREGROUND: usize = 11;
const SET_BUTTON_HOVER_FOREGROUND: usize = 15;
const SET_BUTTON_INACTIVE_FOREGROUND: usize = 19;
const SET_BUTTON_PRESSED_FOREGROUND: usize = 23;

/// `Microsoft.UI.WindowId`, which for a top-level window is its handle.
#[repr(C)]
#[derive(Clone, Copy)]
struct WindowId(u64);

const fn grey(level: u8) -> Color {
    Color { A: 0xFF, R: level, G: level, B: level }
}

fn title_bar_of(window: HWND) -> Option<IUnknown> {
    let windows = statics(APP_WINDOW, &APP_WINDOW_STATICS)?;
    let mut app_window = std::ptr::null_mut();
    let app_window = unsafe {
        let get = method::<unsafe extern "system" fn(*mut c_void, WindowId, *mut *mut c_void) -> HRESULT>(&windows, GET_FROM_WINDOW_ID);
        get(windows.as_raw(), WindowId(window.0 as usize as u64), &mut app_window).ok().ok()?;
        (!app_window.is_null()).then(|| IUnknown::from_raw(app_window))?
    };

    let app_window = query(&app_window, &APP_WINDOW_INTERFACE)?;
    let mut title_bar = std::ptr::null_mut();
    let title_bar = unsafe {
        let get = method::<unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT>(&app_window, GET_TITLE_BAR);
        get(app_window.as_raw(), &mut title_bar).ok().ok()?;
        (!title_bar.is_null()).then(|| IUnknown::from_raw(title_bar))?
    };

    query(&title_bar, &TITLE_BAR)
}

/// Gives `window`'s caption buttons the colours of `theme`, or for [`Theme::System`] hands the
/// choice back to WinUI. Call on the window's own thread.
pub fn follow(window: HWND, theme: Theme) {
    let Some(title_bar) = title_bar_of(window) else { return };

    // Resting and hovered, pressed, and in a window that is not the active one: the greys
    // Windows itself uses for each.
    let colours = match crate::showcase::theme(theme) {
        Theme::System => None,
        Theme::Light => Some((grey(0x1B), grey(0x5E), grey(0x9B))),
        Theme::Dark => Some((grey(0xFF), grey(0xC8), grey(0x71))),
    };

    let set = |slot: usize, colour: Option<Color>| {
        let boxed = colour.map(IReference::<Color>::from);
        let raw = boxed.as_ref().map_or(std::ptr::null_mut(), |boxed| boxed.as_raw());
        unsafe {
            let set = method::<unsafe extern "system" fn(*mut c_void, *mut c_void) -> HRESULT>(&title_bar, slot);
            let _ = set(title_bar.as_raw(), raw);
        }
    };

    set(SET_BUTTON_FOREGROUND, colours.map(|(resting, _, _)| resting));
    set(SET_BUTTON_HOVER_FOREGROUND, colours.map(|(resting, _, _)| resting));
    set(SET_BUTTON_PRESSED_FOREGROUND, colours.map(|(_, pressed, _)| pressed));
    set(SET_BUTTON_INACTIVE_FOREGROUND, colours.map(|(_, _, inactive)| inactive));
}
