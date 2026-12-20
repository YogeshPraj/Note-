//! Native helpers of the application services: opening links and folders in the system, and the clock.
use notepp_core::edit::DateTime;
use std::{io, path::Path, process::Command};

/// Only web and mail links leave the application; anything else (a program, a file, a script) is refused.
pub(crate) fn is_safe_link(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")) && !target.chars().any(char::is_control)
}

/// Open a web or mail link with the program the system associates with it.
///
/// # Errors
/// `InvalidInput` for any other kind of target; the spawn failure otherwise.
pub(crate) fn open_link(target: &str) -> io::Result<()> {
    if !is_safe_link(target) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "Only http, https and mailto links can be opened."));
    }
    spawn(link_command(target))
}

/// Show a folder in the system file manager.
///
/// # Errors
/// The spawn failure.
pub(crate) fn open_folder(folder: &Path) -> io::Result<()> {
    spawn(folder_command(folder))
}

fn spawn(mut command: Command) -> io::Result<()> {
    command.spawn().map(drop)
}

#[cfg(windows)]
fn link_command(target: &str) -> Command {
    // Not `cmd /c start`: that would parse `&` and friends in an address.
    let mut command = Command::new(notepp_core::files::system_program("System32\\rundll32.exe"));
    command.arg("url.dll,FileProtocolHandler").arg(target);
    command
}

#[cfg(windows)]
fn folder_command(folder: &Path) -> Command {
    let mut command = Command::new(notepp_core::files::system_program("explorer.exe"));
    command.arg(folder);
    command
}

#[cfg(not(windows))]
fn link_command(target: &str) -> Command {
    let mut command = Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
    command.arg(target);
    command
}

#[cfg(not(windows))]
fn folder_command(folder: &Path) -> Command {
    let mut command = Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
    command.arg(folder);
    command
}

/// The current UTC date and time. A local-time adapter needs `Win32_System_SystemInformation`, which the manifest lacks.
pub(crate) fn utc_now() -> DateTime {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |elapsed| elapsed.as_secs());
    from_unix(seconds)
}

/// Civil date and time of `seconds` since 1970-01-01 UTC (Howard Hinnant's algorithm).
pub(crate) fn from_unix(seconds: u64) -> DateTime {
    let days = i64::try_from(seconds / 86_400).unwrap_or(0);
    let rest = seconds % 86_400;
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let small = |value: i64| u32::try_from(value).unwrap_or(0);
    DateTime {
        year: i32::try_from(year).unwrap_or(1970),
        month: small(month),
        day: small(day),
        weekday: small((days + 4).rem_euclid(7)),
        hour: u32::try_from(rest / 3600).unwrap_or(0),
        minute: u32::try_from(rest % 3600 / 60).unwrap_or(0),
        second: u32::try_from(rest % 60).unwrap_or(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unix_time_becomes_a_civil_date() {
        let when = from_unix(1_709_210_096);
        assert_eq!((when.year, when.month, when.day, when.weekday), (2024, 2, 29, 4));
        assert_eq!((when.hour, when.minute, when.second), (12, 34, 56));
        assert_eq!(from_unix(0).weekday, 4);
    }

    #[test]
    fn only_web_and_mail_links_are_opened() {
        assert!(is_safe_link("https://example.com/a?b=c&d"));
        assert!(is_safe_link("mailto:a@example.com"));
        assert!(!is_safe_link("file:///C:/Windows/notepad.exe"));
        assert!(!is_safe_link("calc.exe"));
        assert!(!is_safe_link("https://example.com/\nx"));
        assert!(open_link("javascript:alert(1)").is_err());
    }
}
