//! Asynchronous PDF printing on the web view's UI thread.

use std::ffi::{CString, c_void};
use std::path::Path;

use wxdragon::prelude::*;
use wxdragon_sys as ffi;

type Completion = Box<dyn FnOnce(i32)>;

/// Print to `path`, calling `completed` once on the UI thread.
///
/// Status is 1 on success, 0 on failure and -1 if the view was destroyed.
/// A failed start also calls the completion, without taking ownership of the view.
pub fn start(view: &impl WxWidget, path: &Path, completed: impl FnOnce(i32) + 'static) {
    let Ok(path) = CString::new(path.to_string_lossy().as_bytes()) else {
        completed(0);
        return;
    };
    let callback: Box<Completion> = Box::new(Box::new(completed));
    unsafe {
        ffi::wxd_WebView_PrintToPDF(view.handle_ptr().cast(), path.as_ptr(), Some(complete), Box::into_raw(callback).cast());
    }
}

unsafe extern "C" fn complete(status: i32, userdata: *mut c_void) {
    let completed = unsafe { Box::from_raw(userdata.cast::<Completion>()) };
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| completed(status))).is_err()
        && let Some(sink) = crate::components::form::PROBLEM_SINK.get()
    {
        sink("PDF completion callback panicked.");
    }
}
