//! Native capabilities absent from GPUI's portable window interface.
//! Handles are borrowed only for the duration of a UI-thread operation.
use crate::contract::{
    error::{Result, UiError},
    window::State,
};
use gpui::Window;
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "linux")]
mod x11;

pub(crate) fn backend(operation: &'static str, detail: impl std::fmt::Display) -> UiError {
    UiError::Backend { operation, detail: detail.to_string() }
}

fn handle(window: &Window) -> Result<RawWindowHandle> {
    HasWindowHandle::window_handle(window).map(|handle| handle.as_raw()).map_err(|error| match error {
        HandleError::NotSupported => UiError::Unsupported("native window capabilities require a real OS window; headless TestWindow has no native handle"),
        HandleError::Unavailable => UiError::Detached,
        other => backend("Read native window handle", other),
    })
}

#[cfg(target_os = "macos")]
use macos::NativeWindow;
#[cfg(target_os = "windows")]
use windows::NativeWindow;
#[cfg(target_os = "linux")]
use x11::NativeWindow;

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub(crate) fn state(window: &Window) -> Result<State> {
    NativeWindow::new(handle(window)?, window)?.state()
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub(crate) fn set_visible(window: &Window, visible: bool) -> Result<()> {
    NativeWindow::new(handle(window)?, window)?.set_visible(visible)
}

#[allow(clippy::unnecessary_wraps)]
pub(crate) fn set_enabled(window: &mut Window, app: &mut gpui::App, enabled: bool) -> Result<()> {
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    match handle(window) {
        Ok(handle) => NativeWindow::new(handle, window)?.set_enabled(enabled)?,
        // The engine gate really processes TestWindow input too. This is not a
        // fabricated native state; only native state/visibility require an OS handle.
        Err(UiError::Unsupported(_)) => {}
        Err(error) => return Err(error),
    }
    window.set_input_enabled(enabled, app);
    Ok(())
}

#[cfg(any(target_os = "windows", target_os = "macos", target_os = "linux"))]
pub(crate) fn check_title(window: &Window, title: &str) -> Result<()> {
    match handle(window) {
        Ok(handle) => NativeWindow::new(handle, window)?.set_title(title),
        // GPUI's test backend implements titles, but not native capabilities.
        Err(UiError::Unsupported(_)) => Ok(()),
        Err(error) => Err(error),
    }
}

#[allow(clippy::unnecessary_wraps)]
pub(crate) fn focus(window: &mut Window) -> Result<()> {
    #[cfg(target_os = "windows")]
    match handle(window) {
        Ok(handle) => return NativeWindow::new(handle, window)?.focus(),
        Err(UiError::Unsupported(_)) => {}
        Err(error) => return Err(error),
    }
    window.activate_window();
    Ok(())
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub(crate) fn state(_: &Window) -> Result<State> {
    Err(UiError::Unsupported("native window state on this operating system"))
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub(crate) fn set_visible(_: &Window, _: bool) -> Result<()> {
    Err(UiError::Unsupported("native window visibility on this operating system"))
}

#[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
pub(crate) fn check_title(_: &Window, _: &str) -> Result<()> {
    Err(UiError::Unsupported("native window title on this operating system"))
}
