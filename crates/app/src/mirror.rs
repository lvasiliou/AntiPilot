//! Mirroring a WinUI window for a right-to-left language.
//!
//! WinUI lays a window out right to left when its root element's `FlowDirection` says so, and
//! windows-reactor has no way to say it. So this goes under the library, to WinUI itself: the
//! focus manager announces every element that takes the focus, and from that element it is a
//! walk up to the top of its tree, where the property is set and everything below inherits it.
//! (A moment later, not then and there: WinUI does not survive a new layout mid focus change.)
//! A dialog or a drop-down is a tree of its own, and is mirrored the same way the moment the
//! focus first lands in it.
//!
//! WinUI is reached by vtable slot, because the `windows` crate carries no bindings for it. The
//! slots are those of the Windows App SDK's published interfaces, which never change once
//! shipped; each call is still made only on an object that answered for that interface's ID.

use core::ffi::c_void;
use std::cell::{Cell, RefCell};
use windows::Foundation::EventHandler;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::{IActivationFactory, RoGetActivationFactory};
use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
use windows::core::{GUID, HRESULT, HSTRING, IInspectable, IInspectable_Vtbl, IUnknown, Interface, RuntimeName, RuntimeType};

const FOCUS_MANAGER: &str = "Microsoft.UI.Xaml.Input.FocusManager";
const FOCUS_MANAGER_STATICS: GUID = GUID::from_u128(0xe73dce04_e23a_5fb3_96ab_7df04c51dff2);
const ADD_GOT_FOCUS: usize = 6;

const VISUAL_TREE_HELPER: &str = "Microsoft.UI.Xaml.Media.VisualTreeHelper";
const VISUAL_TREE_HELPER_STATICS: GUID = GUID::from_u128(0x5aece43c_7651_5bb5_855c_2198496e455e);
const GET_PARENT: usize = 12;

const FRAMEWORK_ELEMENT: GUID = GUID::from_u128(0xfe08f13d_dc6a_5495_ad44_c2d8d21863b0);
const GET_FLOW_DIRECTION: usize = 55;
const SET_FLOW_DIRECTION: usize = 56;
const RIGHT_TO_LEFT: i32 = 1;

const POPUP_CANVAS: &str = "Microsoft.UI.Xaml.Controls.Canvas";

windows::core::imp::define_winrt_interface!(IGotFocusArguments, IGotFocusArguments_Vtbl, 0x50aca341_4519_59cf_83b1_c9c45cfdb816);

#[repr(C)]
#[doc(hidden)]
pub struct IGotFocusArguments_Vtbl {
    base: IInspectable_Vtbl,
    new_focused_element: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT,
    correlation_id: usize,
}

/// `Microsoft.UI.Xaml.Input.FocusManagerGotFocusEventArgs`: what the focus manager hands its
/// listeners. Declared as the class it is so that the handler has the type WinUI expects.
#[repr(transparent)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GotFocusArguments(IUnknown);

impl RuntimeType for GotFocusArguments {
    const SIGNATURE: windows::core::imp::ConstBuffer = windows::core::imp::ConstBuffer::for_class::<Self, IGotFocusArguments>();
}

unsafe impl Interface for GotFocusArguments {
    type Vtable = IGotFocusArguments_Vtbl;
    const IID: GUID = <IGotFocusArguments as Interface>::IID;
}

impl RuntimeName for GotFocusArguments {
    const NAME: &'static str = "Microsoft.UI.Xaml.Input.FocusManagerGotFocusEventArgs";
}

thread_local! {
    static LISTENING: Cell<bool> = const { Cell::new(false) };
    static PENDING: RefCell<Vec<IUnknown>> = const { RefCell::new(Vec::new()) };
}

/// The function in `slot` of a COM object's vtable, as `F`.
pub(crate) unsafe fn method<F: Copy>(object: &IUnknown, slot: usize) -> F {
    unsafe {
        let vtable = *(object.as_raw() as *const *const *const c_void);
        std::mem::transmute_copy(&*vtable.add(slot))
    }
}

/// `object` as the interface with the ID `iid`, when it is one.
pub(crate) fn query(object: &IUnknown, iid: &GUID) -> Option<IUnknown> {
    let mut found = std::ptr::null_mut();
    unsafe {
        object.query(iid, &mut found).ok().ok()?;
        (!found.is_null()).then(|| IUnknown::from_raw(found))
    }
}

pub(crate) fn statics(class: &str, iid: &GUID) -> Option<IUnknown> {
    let factory: IActivationFactory = unsafe { RoGetActivationFactory(&HSTRING::from(class)) }.ok()?;
    query(&factory.cast::<IUnknown>().ok()?, iid)
}

type GetRelated = unsafe extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT;

/// The WinUI class `element` is, or nothing when it will not say.
fn class_of(element: &IUnknown) -> String {
    let Ok(inspectable) = element.cast::<IInspectable>() else { return String::new() };
    inspectable.GetRuntimeClassName().map(|name| name.to_string_lossy()).unwrap_or_default()
}

/// The element to mirror for the tree `element` is in: the top of it, or, where the top is the
/// canvas WinUI floats dialogs on, the dialog itself. Mirroring that canvas would move the
/// dialog off the window and leave only the dimmed layer behind it.
fn root_to_mirror(element: IUnknown) -> Option<IUnknown> {
    let tree = statics(VISUAL_TREE_HELPER, &VISUAL_TREE_HELPER_STATICS)?;
    let mut below = None;
    let mut top = element;
    // A tree deeper than this is not a tree.
    for _ in 0..512 {
        let mut parent = std::ptr::null_mut();
        let found = unsafe { method::<GetRelated>(&tree, GET_PARENT)(tree.as_raw(), top.as_raw(), &mut parent) };
        if found.is_err() || parent.is_null() {
            break;
        }

        below = Some(std::mem::replace(&mut top, unsafe { IUnknown::from_raw(parent) }));
    }

    if class_of(&top) == POPUP_CANVAS { below } else { Some(top) }
}

/// Mirrors the tree `element` is in, unless it already is.
fn mirror_tree_of(element: IUnknown) {
    let Some(root) = root_to_mirror(element).and_then(|root| query(&root, &FRAMEWORK_ELEMENT)) else { return };
    unsafe {
        let mut direction = 0i32;
        let get = method::<unsafe extern "system" fn(*mut c_void, *mut i32) -> HRESULT>(&root, GET_FLOW_DIRECTION);
        if get(root.as_raw(), &mut direction).is_ok() && direction != RIGHT_TO_LEFT {
            let set = method::<unsafe extern "system" fn(*mut c_void, i32) -> HRESULT>(&root, SET_FLOW_DIRECTION);
            let _ = set(root.as_raw(), RIGHT_TO_LEFT);
        }
    }
}

unsafe extern "system" fn mirror_pending(_window: HWND, _message: u32, timer: usize, _time: u32) {
    let _ = unsafe { KillTimer(None, timer) };
    for element in PENDING.take() {
        mirror_tree_of(element);
    }
}

fn listen() -> Option<()> {
    let focus = statics(FOCUS_MANAGER, &FOCUS_MANAGER_STATICS)?;
    let handler = EventHandler::<GotFocusArguments>::new(|_sender, arguments| {
        if let Some(arguments) = arguments.as_ref() {
            let mut element = std::ptr::null_mut();
            unsafe {
                if (arguments.vtable().new_focused_element)(arguments.as_raw(), &mut element).is_ok() && !element.is_null() {
                    // Not from inside the focus change: WinUI is in the middle of opening
                    // whatever took the focus, and a new layout now brings it down.
                    PENDING.with_borrow_mut(|pending| pending.push(IUnknown::from_raw(element)));
                    SetTimer(None, 0, 0, Some(mirror_pending));
                }
            }
        }

        Ok(())
    });

    let mut token = 0i64;
    let add = unsafe { method::<unsafe extern "system" fn(*mut c_void, *mut c_void, *mut i64) -> HRESULT>(&focus, ADD_GOT_FOCUS) };
    unsafe { add(focus.as_raw(), handler.as_raw(), &mut token) }.ok().ok()
}

/// Keeps every window of this thread mirrored, dialogs included, when the language in use is
/// written right to left. Call on the UI thread, before the window takes the focus; the
/// listener stays for the life of the process.
pub fn keep_mirrored() {
    if !crate::strings::is_right_to_left() || LISTENING.get() {
        return;
    }

    if listen().is_some() {
        LISTENING.set(true);
    } else {
        antipilot_core::log::write("Could not listen for focus changes; the window will not be mirrored.");
    }
}
