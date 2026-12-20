//! Screen capture on macOS and Linux (`xcap`). The screen is taken whole; choosing a region needs the Windows overlay.
// shortcut: Capture Region is refused here, until a GPUI overlay for choosing the region exists.

use super::NativeError;
use super::portable::ScreenRect;
use crate::platform::capture::{Selection, Shot};

fn failed(error: impl std::fmt::Display) -> NativeError {
    NativeError::Io(std::io::Error::other(error.to_string()))
}

/// The main screen: the primary monitor, else the first.
///
/// # Errors
/// No monitor could be listed or measured.
pub(crate) fn main_screen() -> Result<ScreenRect, NativeError> {
    let monitors = xcap::Monitor::all().map_err(failed)?;
    let monitor = monitors.iter().find(|m| m.is_primary().unwrap_or(false)).or_else(|| monitors.first()).ok_or(NativeError::InvalidInput("no screen"))?;
    let (width, height) = (monitor.width().map_err(failed)?, monitor.height().map_err(failed)?);
    Ok(ScreenRect {
        x: monitor.x().map_err(failed)?,
        y: monitor.y().map_err(failed)?,
        width: i32::try_from(width).map_err(|_| NativeError::InvalidInput("screen width"))?,
        height: i32::try_from(height).map_err(|_| NativeError::InvalidInput("screen height"))?,
    })
}

/// The picture of the monitor whose top-left corner is `area`'s, else of the main one.
///
/// # Errors
/// The system refused the capture (on macOS: Screen Recording is not allowed for Note++).
pub(crate) fn grab_screen(area: ScreenRect) -> Result<Shot, NativeError> {
    let monitors = xcap::Monitor::all().map_err(failed)?;
    let at = |m: &&xcap::Monitor| m.x().ok() == Some(area.x) && m.y().ok() == Some(area.y);
    let monitor =
        monitors.iter().find(at).or_else(|| monitors.iter().find(|m| m.is_primary().unwrap_or(false))).ok_or(NativeError::InvalidInput("no screen"))?;
    let picture = monitor.capture_image().map_err(failed)?;
    Ok(Shot { x: area.x, y: area.y, width: picture.width(), height: picture.height(), rgba: picture.into_raw() })
}

/// # Errors
/// Always: choosing a region is only possible with the Windows overlay.
pub(crate) fn select_region(_shot: &Shot) -> Result<Option<Selection>, NativeError> {
    Err(NativeError::Unsupported("Choosing a region is only available on Windows; use Capture Screen"))
}
