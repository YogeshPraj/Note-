//! Startup-time system dialogs. They run before any application window exists (a failed hand-off, a window that cannot
//! open), which is why they are native message boxes rather than application UI.

use std::ffi::OsStr;

use super::NativeError;
use super::ffi::{os_error, wide};

const MB_RETRYCANCEL: u32 = 0x5;
const MB_ICONWARNING: u32 = 0x30;
const MB_SETFOREGROUND: u32 = 0x10000;
const IDRETRY: i32 = 4;

#[link(name = "user32")]
unsafe extern "system" {
    fn MessageBoxW(owner: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
}

fn show(title: &str, text: &str, kind: u32) -> Result<i32, NativeError> {
    let (title, text) = (wide(OsStr::new(title))?, wide(OsStr::new(text))?);
    // SAFETY: both strings are NUL-terminated and outlive the call; no owner window is used.
    match unsafe { MessageBoxW(0, text.as_ptr(), title.as_ptr(), kind) } {
        0 => Err(os_error("MessageBoxW")),
        answer => Ok(answer),
    }
}

/// Ask whether to try again; false on Cancel.
///
/// # Errors
/// The dialog could not be shown (the caller should treat that as "do not retry").
pub(crate) fn ask_retry(title: &str, text: &str) -> Result<bool, NativeError> {
    show(title, text, MB_RETRYCANCEL | MB_ICONWARNING | MB_SETFOREGROUND).map(|answer| answer == IDRETRY)
}
