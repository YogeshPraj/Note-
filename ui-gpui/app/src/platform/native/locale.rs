//! The user's regional date and time.

use notepp_core::edit::DateTime;

use super::NativeError;
use super::ffi::os_error;

const DATE_SHORTDATE: u32 = 1;
const DATE_LONGDATE: u32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SystemTime {
    year: u16,
    month: u16,
    weekday: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetLocalTime(time: *mut SystemTime);
    fn GetDateFormatEx(locale: *const u16, flags: u32, date: *const SystemTime, format: *const u16, out: *mut u16, len: i32, calendar: *const u16) -> i32;
    fn GetTimeFormatEx(locale: *const u16, flags: u32, time: *const SystemTime, format: *const u16, out: *mut u16, len: i32) -> i32;
}

fn now() -> SystemTime {
    let mut time = SystemTime::default();
    // SAFETY: `time` is a valid out pointer.
    unsafe { GetLocalTime(&raw mut time) };
    time
}

/// The local civil time.
pub(crate) fn local_time() -> DateTime {
    let t = now();
    DateTime {
        year: i32::from(t.year),
        month: u32::from(t.month),
        day: u32::from(t.day),
        weekday: u32::from(t.weekday),
        hour: u32::from(t.hour),
        minute: u32::from(t.minute),
        second: u32::from(t.second),
    }
}

fn text(buffer: &[u16], written: i32, call: &'static str) -> Result<String, NativeError> {
    let count = usize::try_from(written).ok().filter(|&n| n > 0).ok_or_else(|| os_error(call))?;
    Ok(String::from_utf16_lossy(&buffer[..(count - 1).min(buffer.len())]))
}

/// Time then date in the user's regional format (the long date form when `long`).
///
/// # Errors
/// The system could not format the current time.
pub(crate) fn regional_date_time(long: bool) -> Result<String, NativeError> {
    let at = now();
    let (mut date, mut time) = ([0u16; 128], [0u16; 64]);
    let (date_len, time_len) = (i32::try_from(date.len()).unwrap_or(0), i32::try_from(time.len()).unwrap_or(0));
    let flags = if long { DATE_LONGDATE } else { DATE_SHORTDATE };
    // SAFETY: the buffers are valid for the lengths given; null selects the user's locale, format and calendar.
    let (d, t) = unsafe {
        (
            GetDateFormatEx(std::ptr::null(), flags, &raw const at, std::ptr::null(), date.as_mut_ptr(), date_len, std::ptr::null()),
            GetTimeFormatEx(std::ptr::null(), 0, &raw const at, std::ptr::null(), time.as_mut_ptr(), time_len),
        )
    };
    Ok(format!("{} {}", text(&time, t, "GetTimeFormatEx")?, text(&date, d, "GetDateFormatEx")?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_regional_text_and_local_time_are_available() {
        assert_ne!(regional_date_time(false).unwrap().trim(), "");
        assert_ne!(regional_date_time(true).unwrap().trim(), "");
        let t = local_time();
        assert!(t.year >= 2024 && (1..=12).contains(&t.month) && t.weekday < 7 && t.hour < 24);
    }
}
