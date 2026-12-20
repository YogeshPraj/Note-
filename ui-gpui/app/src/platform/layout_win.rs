#![allow(unsafe_code)]
//! The only unsafe code of the layout service: two user32 calls on a window handle the caller got from the window itself.
use super::LayoutError;
use std::{ffi::c_void, io};

const HWND_TOPMOST: isize = -1;
const HWND_NOTOPMOST: isize = -2;
const SWP_NOSIZE: u32 = 0x1;
const SWP_NOMOVE: u32 = 0x2;
const SWP_NOACTIVATE: u32 = 0x10;

#[link(name = "user32")]
unsafe extern "system" {
    fn SetWindowPos(hwnd: *mut c_void, after: *mut c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    fn IsWindow(hwnd: *mut c_void) -> i32;
}

fn live(hwnd: isize) -> Result<*mut c_void, LayoutError> {
    let ptr = hwnd as *mut c_void;
    // SAFETY: IsWindow accepts any handle value and only reports whether it names a window.
    if unsafe { IsWindow(ptr) } == 0 {
        return Err(LayoutError::NoHandle);
    }
    Ok(ptr)
}

pub(super) fn set_topmost(hwnd: isize, on: bool) -> Result<(), LayoutError> {
    let ptr = live(hwnd)?;
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST } as *mut c_void;
    // SAFETY: `ptr` was just verified to be a window; the flags forbid moving, resizing and activating.
    let done = unsafe { SetWindowPos(ptr, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    if done == 0 { Err(LayoutError::Os(io::Error::last_os_error())) } else { Ok(()) }
}
