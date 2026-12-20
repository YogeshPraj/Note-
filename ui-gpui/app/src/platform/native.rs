//! Checked Windows services for startup, the system tray, global capture keys and the shell.
//!
//! Every module below `native/` that touches Win32 is listed here with `allow(unsafe_code)`: that is the only place
//! unsafe code is permitted for them. Resources are owned by guards that release them on drop, calls return typed
//! errors, and threads are joined on drop. Windows only, like the rest of the GPUI platform layer.
//!
//! Window handles come from `HasWindowHandle::window_handle(window)` (never GPUI's inherent method) and enter through
//! [`NativeWindow::from_raw`], which rejects stale handles.

mod error;
#[allow(clippy::trivially_copy_pass_by_ref)]
mod lifecycle;
// Pure text work, built on Windows too so that its tests run there; only macOS and Linux use it.
#[cfg_attr(windows, allow(dead_code))]
mod autostart_file;
#[cfg(not(windows))]
mod portable;
#[cfg(not(windows))]
mod unix;

#[cfg(windows)]
#[allow(unsafe_code)]
mod ffi;
#[cfg(windows)]
#[allow(unsafe_code, clippy::cast_possible_truncation, clippy::chunks_exact_to_as_chunks)]
mod gdi;
#[cfg(windows)]
#[allow(unsafe_code, clippy::trivially_copy_pass_by_ref)]
mod hotkey;
#[cfg(windows)]
#[allow(unsafe_code)]
mod locale;
#[cfg(windows)]
#[allow(unsafe_code)]
mod message;
#[cfg(windows)]
#[allow(unsafe_code)]
mod mutex;
#[cfg(windows)]
#[allow(unsafe_code)]
mod open;
#[cfg(windows)]
#[allow(unsafe_code, clippy::cast_possible_truncation, clippy::cast_possible_wrap, clippy::cast_sign_loss)]
mod overlay;
#[cfg(windows)]
#[allow(unsafe_code, clippy::chunks_exact_to_as_chunks)]
mod registry;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
#[allow(unsafe_code, clippy::cast_possible_truncation)]
mod tray;
#[cfg(windows)]
#[allow(unsafe_code, clippy::cast_possible_truncation)]
mod window;

pub(crate) use error::NativeError;
#[cfg(windows)]
pub(crate) use gdi::grab_screen;
#[cfg(windows)]
pub(crate) use hotkey::{HotkeyService, Registration, SLOTS};
pub(crate) use lifecycle::{CloseDecision, Lifecycle};
#[cfg(windows)]
pub(crate) use locale::{local_time, regional_date_time};
#[cfg(windows)]
pub(crate) use message::ask_retry;
#[cfg(windows)]
pub(crate) use mutex::{Acquire, NamedMutex, acquire};
#[cfg(windows)]
pub(crate) use open::open_with;
#[cfg(windows)]
pub(crate) use overlay::select_region;
#[cfg(not(windows))]
pub(crate) use portable::{
    Activation, HotkeyService, NativeWindow, Registration, SLOTS, ScreenRect, Tray, TrayEvent, TrayImage, ask_retry, grab_screen, local_time,
    regional_date_time, select_region,
};
#[cfg(windows)]
pub(crate) use registry::{delete_run_value, read_run_value, write_run_value};
#[cfg(windows)]
pub(crate) use shell::{open_default, open_terminal, recycle, reveal};
#[cfg(windows)]
pub(crate) use tray::{Tray, TrayEvent, TrayImage};
#[cfg(not(windows))]
pub(crate) use unix::{delete_run_value, open_default, open_terminal, open_with, read_run_value, recycle, reveal, write_run_value};
#[cfg(windows)]
pub(crate) use window::{Activation, NativeWindow, ScreenRect};
