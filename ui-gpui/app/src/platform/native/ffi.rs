//! Shared Win32 plumbing: wide strings, last-error codes, owned handles and the window primitives several services use.

use std::ffi::{OsStr, c_void};
use std::os::windows::ffi::OsStrExt;

use super::NativeError;

pub(super) type Hwnd = isize;

pub(super) const WM_NULL: u32 = 0;
pub(super) const WM_APP: u32 = 0x8000;
pub(super) const HWND_MESSAGE: Hwnd = -3;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Debug, Default)]
pub(super) struct Msg {
    pub hwnd: Hwnd,
    pub message: u32,
    pub wparam: usize,
    pub lparam: isize,
    pub time: u32,
    pub pt: Point,
    pub private: u32,
}

pub(super) type WndProc = unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize;

#[repr(C)]
pub(super) struct WndClassExW {
    pub size: u32,
    pub style: u32,
    pub proc_: WndProc,
    pub class_extra: i32,
    pub window_extra: i32,
    pub instance: isize,
    pub icon: isize,
    pub cursor: isize,
    pub background: isize,
    pub menu_name: *const u16,
    pub class_name: *const u16,
    pub icon_small: isize,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLastError() -> u32;
    fn CloseHandle(handle: isize) -> i32;
    fn GetModuleHandleW(name: *const u16) -> isize;
    pub(super) fn GetCurrentThreadId() -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    pub(super) fn RegisterClassExW(class: *const WndClassExW) -> u16;
    pub(super) fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        parent: Hwnd,
        menu: isize,
        instance: isize,
        param: *const c_void,
    ) -> Hwnd;
    pub(super) fn DefWindowProcW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    pub(super) fn DestroyWindow(hwnd: Hwnd) -> i32;
    pub(super) fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    pub(super) fn PeekMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32, remove: u32) -> i32;
    pub(super) fn TranslateMessage(msg: *const Msg) -> i32;
    pub(super) fn DispatchMessageW(msg: *const Msg) -> isize;
    pub(super) fn PostMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> i32;
    pub(super) fn SendMessageW(hwnd: Hwnd, msg: u32, wparam: usize, lparam: isize) -> isize;
    pub(super) fn PostQuitMessage(code: i32);
    pub(super) fn SetForegroundWindow(hwnd: Hwnd) -> i32;
}

/// The calling thread's last Win32 error.
pub(super) fn last_error() -> u32 {
    // SAFETY: a plain call without arguments.
    unsafe { GetLastError() }
}

pub(super) fn os_error(call: &'static str) -> NativeError {
    NativeError::Os { call, code: last_error() }
}

/// NUL-terminated UTF-16; text with an embedded NUL would be silently cut short by Windows, so it is refused.
pub(super) fn wide(text: &OsStr) -> Result<Vec<u16>, NativeError> {
    let mut units: Vec<u16> = text.encode_wide().collect();
    if units.contains(&0) {
        return Err(NativeError::InvalidInput("text contains a NUL character"));
    }
    units.push(0);
    Ok(units)
}

pub(super) fn module_handle() -> isize {
    // SAFETY: a null name asks for the handle of the running executable.
    unsafe { GetModuleHandleW(std::ptr::null()) }
}

/// A kernel handle closed on drop.
#[derive(Debug)]
pub(super) struct OwnedHandle(pub isize);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if self.0 != 0 {
            // SAFETY: the handle is owned by this value and closed exactly once.
            unsafe { CloseHandle(self.0) };
        }
    }
}

/// Register `proc_` for a class named `name` (an already registered class of the same name is reused).
pub(super) fn register_class(name: &[u16], proc_: WndProc) -> Result<(), NativeError> {
    const ERROR_CLASS_ALREADY_EXISTS: u32 = 1410;
    let size = u32::try_from(size_of::<WndClassExW>()).map_err(|_| NativeError::InvalidInput("class size"))?;
    let class = WndClassExW {
        size,
        style: 0,
        proc_,
        class_extra: 0,
        window_extra: 0,
        instance: module_handle(),
        icon: 0,
        cursor: 0,
        background: 0,
        menu_name: std::ptr::null(),
        class_name: name.as_ptr(),
        icon_small: 0,
    };
    // SAFETY: `class` and the name it points to outlive the call; the window procedure is a valid `extern "system"` fn.
    if unsafe { RegisterClassExW(&raw const class) } == 0 && last_error() != ERROR_CLASS_ALREADY_EXISTS {
        return Err(os_error("RegisterClassExW"));
    }
    Ok(())
}
