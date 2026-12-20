//! The native services on systems without them. Each one reports [`NativeError::Unsupported`] so that the application
//! still starts, edits and saves; only the tray, system-wide keys, screen capture, shell integration and the Windows
//! start-up entry are missing there. The single-instance claim does not live here: it is a portable file lock.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use notepp_core::edit::{DateTime, format_date_time};
use notepp_core::shortcuts::Chord;

use super::NativeError;
use crate::platform::capture::{Selection, Shot};

const NO_TRAY: &str = "The tray icon is only available on Windows";
const NO_KEYS: &str = "System-wide capture keys are only available on Windows";
const NO_CAPTURE: &str = "Screen capture is only available on Windows";
const NO_SHELL: &str = "This shell integration is only available on Windows";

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

/// No window handle can be checked here, so none is ever created.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeWindow(isize);

impl NativeWindow {
    pub fn from_raw(_raw: isize) -> Result<Self, NativeError> {
        Err(NativeError::Unsupported(NO_TRAY))
    }
    #[cfg(test)]
    pub fn unchecked_for_tests(raw: isize) -> Self {
        Self(raw)
    }
    pub fn is_visible(self) -> bool {
        true
    }
    pub fn is_foreground(self) -> bool {
        false
    }
    pub fn hide(self) -> Result<(), NativeError> {
        Err(NativeError::Unsupported(NO_TRAY))
    }
    pub fn restore(self, _how: Activation) -> Result<(), NativeError> {
        Err(NativeError::Unsupported(NO_TRAY))
    }
    pub fn display_bounds(self) -> Result<ScreenRect, NativeError> {
        Err(NativeError::Unsupported(NO_CAPTURE))
    }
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

#[derive(Debug)]
pub(crate) struct Tray;

impl Tray {
    pub fn start(_image: &TrayImage, _tooltip: &str) -> Result<Self, NativeError> {
        Err(NativeError::Unsupported(NO_TRAY))
    }
    pub fn show(&self) -> Result<(), NativeError> {
        Err(NativeError::Unsupported(NO_TRAY))
    }
    pub fn hide(&self) -> Result<(), NativeError> {
        Err(NativeError::Unsupported(NO_TRAY))
    }
    pub fn drain(&self) -> Vec<TrayEvent> {
        Vec::new()
    }
}

#[derive(Debug)]
pub(crate) struct HotkeyService;

impl HotkeyService {
    pub fn start() -> Result<Self, NativeError> {
        Err(NativeError::Unsupported(NO_KEYS))
    }
    pub fn set(&self, _chords: [Option<Chord>; SLOTS]) -> Result<[Registration; SLOTS], NativeError> {
        Err(NativeError::Unsupported(NO_KEYS))
    }
    pub fn drain(&self) -> Vec<usize> {
        Vec::new()
    }
}

pub(crate) fn grab_screen(_area: ScreenRect) -> Result<Shot, NativeError> {
    Err(NativeError::Unsupported(NO_CAPTURE))
}

pub(crate) fn select_region(_shot: &Shot) -> Result<Option<Selection>, NativeError> {
    Err(NativeError::Unsupported(NO_CAPTURE))
}

pub(crate) fn ask_retry(_title: &str, _text: &str) -> Result<bool, NativeError> {
    Err(NativeError::Unsupported("Message boxes are only available on Windows"))
}

pub(crate) fn read_run_value(_name: &str) -> Result<Option<String>, NativeError> {
    Err(NativeError::Unsupported("Start with the system is only available on Windows"))
}

pub(crate) fn write_run_value(_name: &str, _value: &str) -> Result<(), NativeError> {
    Err(NativeError::Unsupported("Start with the system is only available on Windows"))
}

pub(crate) fn delete_run_value(_name: &str) -> Result<bool, NativeError> {
    Err(NativeError::Unsupported("Start with the system is only available on Windows"))
}

pub(crate) fn reveal(_path: &Path) -> Result<(), NativeError> {
    Err(NativeError::Unsupported(NO_SHELL))
}

pub(crate) fn open_default(_target: &str) -> Result<(), NativeError> {
    Err(NativeError::Unsupported(NO_SHELL))
}

pub(crate) fn open_with(_program: &str, _path: &Path) -> Result<(), NativeError> {
    Err(NativeError::Unsupported(NO_SHELL))
}

pub(crate) fn open_terminal(_dir: Option<&Path>) -> Result<(), NativeError> {
    Err(NativeError::Unsupported(NO_SHELL))
}

pub(crate) fn recycle(_path: &Path) -> Result<(), NativeError> {
    Err(NativeError::Unsupported("The recycle bin is only available on Windows"))
}

/// The civil date and time in UTC; the time-zone database is not available without the operating system's API.
pub(crate) fn local_time() -> DateTime {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    civil(seconds)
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
    fn services_report_unsupported_instead_of_failing_startup() {
        assert!(matches!(Tray::start(&TrayImage { width: 1, height: 1, rgba: vec![0; 4] }, "t"), Err(NativeError::Unsupported(_))));
        assert!(matches!(HotkeyService::start(), Err(NativeError::Unsupported(_))));
        assert!(matches!(NativeWindow::from_raw(1), Err(NativeError::Unsupported(_))));
        assert!(regional_date_time(true).is_ok());
    }
}
