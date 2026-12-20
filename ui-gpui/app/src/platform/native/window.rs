//! The main window as the system sees it: visibility, restoring from the tray and the display it is on.
//!
//! Showing and hiding are posted (`ShowWindowAsync`), so they are safe from any thread and keep their order. Nothing
//! here takes the keyboard focus unless the caller says the user just asked for the window ([`Activation::User`]).

use super::NativeError;
use super::ffi::{Hwnd, Rect, SetForegroundWindow, os_error};

const SW_HIDE: i32 = 0;
const SW_SHOW: i32 = 5;
const SW_SHOWNOACTIVATE: i32 = 4;
const SW_SHOWMINNOACTIVE: i32 = 7;
const SW_RESTORE: i32 = 9;
const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
const FLASHW_ALL: u32 = 3;
const FLASHW_TIMERNOFG: u32 = 12;

#[repr(C)]
struct MonitorInfo {
    size: u32,
    monitor: Rect,
    work: Rect,
    flags: u32,
}

#[repr(C)]
struct FlashInfo {
    size: u32,
    hwnd: Hwnd,
    flags: u32,
    count: u32,
    timeout: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    // Same signature as the layout service's declaration: two different declarations of one symbol are undefined behaviour.
    fn IsWindow(hwnd: *mut std::ffi::c_void) -> i32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn IsIconic(hwnd: Hwnd) -> i32;
    // Same signature as the services declaration: one symbol, one type.
    fn GetForegroundWindow() -> *mut std::ffi::c_void;
    fn ShowWindowAsync(hwnd: Hwnd, command: i32) -> i32;
    fn FlashWindowEx(info: *const FlashInfo) -> i32;
    fn MonitorFromWindow(hwnd: Hwnd, flags: u32) -> isize;
    fn GetMonitorInfoW(monitor: isize, info: *mut MonitorInfo) -> i32;
}

/// Whether the user is waiting for the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Activation {
    /// The user just clicked the tray icon or a command: bring the window forward.
    User,
    /// Something else (a second launch, a finished capture): show it and flash its taskbar button, never steal focus.
    Background,
}

/// A display's rectangle in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// A checked native window handle (`HWND`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeWindow(Hwnd);

impl NativeWindow {
    /// # Errors
    /// The handle is null or does not name an existing window.
    pub fn from_raw(raw: isize) -> Result<Self, NativeError> {
        let pointer = std::ptr::with_exposed_provenance_mut::<std::ffi::c_void>(raw.cast_unsigned());
        // SAFETY: `IsWindow` accepts any value.
        if raw == 0 || unsafe { IsWindow(pointer) } == 0 { Err(NativeError::InvalidWindow) } else { Ok(Self(raw)) }
    }

    #[cfg(test)]
    pub fn unchecked_for_tests(raw: isize) -> Self {
        Self(raw)
    }

    pub fn is_visible(self) -> bool {
        // SAFETY: `IsWindowVisible` accepts any value.
        unsafe { IsWindowVisible(self.0) != 0 }
    }

    pub fn is_minimized(self) -> bool {
        // SAFETY: `IsIconic` accepts any value.
        unsafe { IsIconic(self.0) != 0 }
    }

    pub fn is_foreground(self) -> bool {
        // SAFETY: a plain call without arguments.
        unsafe { GetForegroundWindow() }.expose_provenance() == self.0.cast_unsigned()
    }

    /// Hide the window (it stays alive, for the tray).
    ///
    /// # Errors
    /// The window is gone or the request could not be posted.
    pub fn hide(self) -> Result<(), NativeError> {
        self.show(SW_HIDE)
    }

    /// Show the window again, from the tray or minimized.
    ///
    /// # Errors
    /// The window is gone or the request could not be posted.
    pub fn restore(self, how: Activation) -> Result<(), NativeError> {
        let command = match (how, self.is_minimized()) {
            (Activation::User, true) => SW_RESTORE,
            (Activation::User, false) => SW_SHOW,
            (Activation::Background, true) => SW_SHOWMINNOACTIVE,
            (Activation::Background, false) => SW_SHOWNOACTIVATE,
        };
        self.show(command)?;
        // SAFETY: plain calls with values only. The system may refuse to move the focus; the taskbar flash then tells the
        // user, so a refusal is the intended outcome rather than an error.
        unsafe {
            if how == Activation::Background || SetForegroundWindow(self.0) == 0 {
                self.flash();
            }
        }
        Ok(())
    }

    fn show(self, command: i32) -> Result<(), NativeError> {
        // SAFETY: `ShowWindowAsync` accepts any handle and only posts a message.
        if unsafe { ShowWindowAsync(self.0, command) } == 0 { Err(os_error("ShowWindowAsync")) } else { Ok(()) }
    }

    fn flash(self) {
        let info = FlashInfo { size: size_of::<FlashInfo>() as u32, hwnd: self.0, flags: FLASHW_ALL | FLASHW_TIMERNOFG, count: 3, timeout: 0 };
        // SAFETY: `info` is valid for the call. Flashing is a hint; failing to flash changes nothing else.
        unsafe { FlashWindowEx(&raw const info) };
    }

    /// The display the window is on (the primary one when the window is on none).
    ///
    /// # Errors
    /// The display's size cannot be read or is empty.
    pub fn display_bounds(self) -> Result<ScreenRect, NativeError> {
        let mut info = MonitorInfo { size: size_of::<MonitorInfo>() as u32, monitor: Rect::default(), work: Rect::default(), flags: 0 };
        // SAFETY: `info` is valid and its size field is set.
        let ok = unsafe { GetMonitorInfoW(MonitorFromWindow(self.0, MONITOR_DEFAULTTOPRIMARY), &raw mut info) };
        let (r, width, height) = (info.monitor, info.monitor.right - info.monitor.left, info.monitor.bottom - info.monitor.top);
        if ok == 0 {
            return Err(os_error("GetMonitorInfoW"));
        }
        if width <= 0 || height <= 0 {
            return Err(NativeError::InvalidInput("the display has no size"));
        }
        Ok(ScreenRect { x: r.left, y: r.top, width, height })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_or_null_handles_are_rejected() {
        assert!(matches!(NativeWindow::from_raw(0), Err(NativeError::InvalidWindow)));
        assert!(matches!(NativeWindow::from_raw(0x7fff_fff1), Err(NativeError::InvalidWindow)));
    }
}
