//! Native window services GPUI does not offer: always on top. Failures are typed and reported; they never panic.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::{fmt, io};

#[derive(Debug)]
pub(crate) enum LayoutError {
    /// The platform has no such service.
    Unsupported,
    /// The window has no native handle of the kind needed.
    NoHandle,
    Os(io::Error),
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsupported => f.write_str("Keeping a window on top is not supported on this platform"),
            Self::NoHandle => f.write_str("The window has no native handle"),
            Self::Os(source) => write!(f, "The system refused to change the window: {source}"),
        }
    }
}

impl std::error::Error for LayoutError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Os(source) => Some(source),
            _ => None,
        }
    }
}

#[cfg(windows)]
#[path = "layout_win.rs"]
mod native;

#[cfg(not(windows))]
mod native {
    use super::LayoutError;
    pub(super) fn set_topmost(_hwnd: isize, _on: bool) -> Result<(), LayoutError> {
        Err(LayoutError::Unsupported)
    }
}

fn handle(window: &impl HasWindowHandle) -> Result<isize, LayoutError> {
    let handle = window.window_handle().map_err(|_| LayoutError::NoHandle)?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win) => Ok(win.hwnd.get()),
        _ => Err(LayoutError::Unsupported),
    }
}

/// Keep `window` above (or no longer above) other windows without activating it.
///
/// # Errors
/// No native handle, an unsupported platform, or the system refusing the change.
pub(crate) fn set_always_on_top(window: &impl HasWindowHandle, on: bool) -> Result<(), LayoutError> {
    native::set_topmost(handle(window)?, on)
}
