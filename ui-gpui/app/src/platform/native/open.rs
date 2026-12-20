//! Opening a file with a named program through the shell, so registered programs such as `chrome.exe` are found
//! without a command line that would parse the file's name.

use std::ffi::OsStr;
use std::path::Path;

use notepp_core::files::system_program;

use super::NativeError;
use super::ffi::wide;

const SW_SHOWNORMAL: i32 = 1;
/// `ShellExecuteW` reports success with any value above this.
const LAST_ERROR_CODE: isize = 32;

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(hwnd: isize, verb: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
}

/// Open `path` with `program` (a name the shell can resolve, for example `msedge.exe`).
///
/// # Errors
/// The path does not exist, or the shell could not start the program (its code is kept).
pub(crate) fn open_with(program: &str, path: &Path) -> Result<(), NativeError> {
    if std::fs::symlink_metadata(path).is_err() {
        return Err(NativeError::InvalidInput("the file to open does not exist"));
    }
    let (verb, file) = (wide(OsStr::new("open"))?, wide(OsStr::new(program))?);
    let params = wide(OsStr::new(&format!("\"{}\"", path.display())))?;
    // The folder is given so that the program search does not start in the current one.
    let dir = wide(system_program("System32").as_os_str())?;
    // SAFETY: every string is NUL-terminated and outlives the call; no owner window is used.
    let result = unsafe { ShellExecuteW(0, verb.as_ptr(), file.as_ptr(), params.as_ptr(), dir.as_ptr(), SW_SHOWNORMAL) };
    if result > LAST_ERROR_CODE { Ok(()) } else { Err(NativeError::Os { call: "ShellExecuteW", code: u32::try_from(result).unwrap_or_default() }) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_file_is_refused_before_the_shell_is_asked() {
        assert!(matches!(open_with("msedge.exe", Path::new("Z:\\no\\such\\file.html")), Err(NativeError::InvalidInput(_))));
    }
}
