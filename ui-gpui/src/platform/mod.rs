//! Native capabilities absent from GPUI's portable window interface.
//! Handles are borrowed only for the duration of a UI-thread operation.
use crate::contract::{
    error::{Result, UiError},
    geom::Rgb,
    window::State,
};
use gpui::Window;
use raw_window_handle::{HandleError, HasWindowHandle, RawWindowHandle};

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod pick_gtk;
#[cfg(target_os = "macos")]
mod pick_macos;
#[cfg(target_os = "windows")]
mod pick_windows;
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

/// Colour the system's title bar like the theme in use. Elsewhere than on Windows it follows the system.
#[allow(clippy::unnecessary_wraps)]
pub(crate) fn match_title_bar(window: &Window, dark: bool) -> Result<()> {
    #[cfg(target_os = "windows")]
    match handle(window) {
        Ok(handle) => NativeWindow::new(handle, window)?.set_dark_title_bar(dark)?,
        Err(UiError::Unsupported(_)) => {}
        Err(error) => return Err(error),
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (window, dark);
    Ok(())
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

/// The system's color picker, from `initial`; `None` when cancelled. A real OS window is required.
///
/// # Errors
/// `Unsupported` for a headless window or another system; `Backend` when the system dialog fails.
pub(crate) fn pick_colour(window: &Window, cx: &gpui::App, initial: Rgb) -> Result<Picked<Rgb>> {
    // A headless window has no native handle, and so no system dialog.
    let raw = handle(window)?;
    #[cfg(target_os = "windows")]
    {
        let hwnd = win32(raw)?;
        Ok(Box::pin(cx.background_executor().spawn(async move { pick_windows::colour(hwnd, initial) })))
    }
    #[cfg(not(target_os = "windows"))]
    let _ = raw;
    #[cfg(target_os = "macos")]
    return Ok(Box::pin(pick_macos::colour(initial, cx.background_executor().clone())));
    #[cfg(target_os = "linux")]
    return Ok(Box::pin(pick_gtk::colour(initial, cx.background_executor().clone())));
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err(UiError::Unsupported("a system color picker on this operating system"))
}

/// The system's font picker, from `face` at `points`; `None` when cancelled. A real OS window is required.
///
/// # Errors
/// As [`pick_colour`].
pub(crate) fn pick_font(window: &Window, cx: &gpui::App, face: String, points: i32) -> Result<Picked<(String, i32)>> {
    let raw = handle(window)?;
    #[cfg(target_os = "windows")]
    {
        let hwnd = win32(raw)?;
        Ok(Box::pin(cx.background_executor().spawn(async move { pick_windows::font(hwnd, &face, points) })))
    }
    #[cfg(not(target_os = "windows"))]
    let _ = raw;
    #[cfg(target_os = "macos")]
    return Ok(Box::pin(pick_macos::font(face, points, cx.background_executor().clone())));
    #[cfg(target_os = "linux")]
    return Ok(Box::pin(pick_gtk::font(face, points, cx.background_executor().clone())));
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    Err(UiError::Unsupported("a system font picker on this operating system"))
}

/// A system picker's answer, once it closes.
pub(crate) type Picked<T> = std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<T>>>>>;

/// The owner's HWND as a number, which can cross to the dialog's worker thread.
#[cfg(target_os = "windows")]
fn win32(raw: RawWindowHandle) -> Result<isize> {
    match raw {
        RawWindowHandle::Win32(handle) => Ok(handle.hwnd.get()),
        _ => Err(UiError::Unsupported("Win32 dialogs for this native handle")),
    }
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
