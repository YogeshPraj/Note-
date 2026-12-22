//! The native services' shared types and the clock on macOS and Linux. The services themselves are in `unix.rs`
//! (shell, start-up, message box), `tray_unix.rs`, `hotkey_unix.rs`, `capture_unix.rs` and the window modules. The
//! single-instance claim does not live here: it is a portable file lock.

use std::time::{SystemTime, UNIX_EPOCH};

use notepp_core::edit::{DateTime, format_date_time};

use super::NativeError;

pub(crate) const SLOTS: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Registration {
    Unset,
    Registered,
    Conflict(u32),
    Rejected,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Activation {
    User,
    Background,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TrayEvent {
    Open,
    Exit,
}

#[derive(Clone, Debug)]
pub(crate) struct TrayImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Lines one mouse-wheel notch scrolls.
// shortcut: assumes GPUI reports one line per notch on macOS and Linux; read the desktop's setting if zoom steps feel off there.
pub(crate) fn wheel_lines_per_notch() -> f32 {
    1.0
}

/// The local date and time from the system; UTC when the system's `date` cannot run.
pub(crate) fn local_time() -> DateTime {
    super::unix::local_time().unwrap_or_else(|| civil(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())))
}

pub(crate) fn regional_date_time(long: bool) -> Result<String, NativeError> {
    let pattern = if long { "dddd, MMMM d, yyyy HH:mm:ss" } else { "yyyy-MM-dd HH:mm:ss" };
    Ok(format_date_time(pattern, &local_time()))
}

/// Days-to-civil conversion (proleptic Gregorian), all values in range by construction.
fn civil(seconds: u64) -> DateTime {
    let (days, rest) = (seconds / 86_400, seconds % 86_400);
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    DateTime {
        year: i32::try_from(year).unwrap_or(i32::MAX),
        month: u32::try_from(month).unwrap_or(1),
        day: u32::try_from(day).unwrap_or(1),
        weekday: u32::try_from((days + 4) % 7).unwrap_or(0),
        hour: u32::try_from(rest / 3_600).unwrap_or(0),
        minute: u32::try_from(rest % 3_600 / 60).unwrap_or(0),
        second: u32::try_from(rest % 60).unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_time_matches_known_instants() {
        let t = civil(0);
        assert_eq!((t.year, t.month, t.day, t.weekday), (1970, 1, 1, 4));
        let t = civil(1_709_210_096); // 2024-02-29 12:34:56 UTC, a Thursday
        assert_eq!((t.year, t.month, t.day, t.weekday, t.hour, t.minute, t.second), (2024, 2, 29, 4, 12, 34, 56));
    }

    #[test]
    fn the_regional_date_is_always_available() {
        assert!(regional_date_time(true).is_ok());
    }
}
