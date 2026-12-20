//! The per-user start-up list: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`. Only values this program names are
//! touched. Nothing here runs unless the caller asks for it.

use std::ffi::OsStr;

use super::NativeError;
use super::ffi::wide;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
// `HKEY_CURRENT_USER` is the sign-extended 32-bit value 0x80000001.
const HKEY_CURRENT_USER: isize = -0x7fff_ffff;
const KEY_QUERY_VALUE: u32 = 0x1;
const KEY_SET_VALUE: u32 = 0x2;
const REG_SZ: u32 = 1;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_MORE_DATA: i32 = 234;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(key: isize, sub_key: *const u16, options: u32, access: u32, result: *mut isize) -> i32;
    fn RegCreateKeyExW(
        key: isize,
        sub_key: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        access: u32,
        attributes: *const std::ffi::c_void,
        result: *mut isize,
        disposition: *mut u32,
    ) -> i32;
    fn RegSetValueExW(key: isize, name: *const u16, reserved: u32, kind: u32, data: *const u8, len: u32) -> i32;
    fn RegQueryValueExW(key: isize, name: *const u16, reserved: *const u32, kind: *mut u32, data: *mut u8, len: *mut u32) -> i32;
    fn RegDeleteValueW(key: isize, name: *const u16) -> i32;
    fn RegCloseKey(key: isize) -> i32;
}

fn status(call: &'static str, code: i32) -> NativeError {
    NativeError::Os { call, code: u32::try_from(code).unwrap_or(u32::MAX) }
}

struct Key(isize);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the key was opened by this value and is closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

fn open(access: u32) -> Result<Option<Key>, NativeError> {
    let sub = wide(OsStr::new(RUN_KEY))?;
    let mut key = 0;
    // SAFETY: the sub-key is NUL-terminated and `key` is a valid out pointer.
    let code = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, access, &raw mut key) };
    match code {
        0 => Ok(Some(Key(key))),
        ERROR_FILE_NOT_FOUND => Ok(None),
        other => Err(status("RegOpenKeyExW", other)),
    }
}

/// The text of the value `name`, or `None` when there is none.
///
/// # Errors
/// The registry refused access or the value is not text.
pub(crate) fn read_run_value(name: &str) -> Result<Option<String>, NativeError> {
    let Some(key) = open(KEY_QUERY_VALUE)? else { return Ok(None) };
    let name = wide(OsStr::new(name))?;
    let (mut kind, mut len) = (0u32, 0u32);
    // SAFETY: a null data pointer asks only for the size; all out pointers are valid.
    let code = unsafe { RegQueryValueExW(key.0, name.as_ptr(), std::ptr::null(), &raw mut kind, std::ptr::null_mut(), &raw mut len) };
    if code == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    if code != 0 && code != ERROR_MORE_DATA {
        return Err(status("RegQueryValueExW", code));
    }
    if kind != REG_SZ {
        return Err(NativeError::InvalidInput("the start-up value is not text"));
    }
    let mut bytes = vec![0u8; usize::try_from(len).map_err(|_| NativeError::InvalidInput("value size"))?];
    // SAFETY: `bytes` holds `len` writable bytes and `len` is updated to the number written.
    let code = unsafe { RegQueryValueExW(key.0, name.as_ptr(), std::ptr::null(), &raw mut kind, bytes.as_mut_ptr(), &raw mut len) };
    if code != 0 {
        return Err(status("RegQueryValueExW", code));
    }
    let units: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|&unit| unit != 0).collect();
    Ok(Some(String::from_utf16_lossy(&units)))
}

/// Create or replace the value `name`.
///
/// # Errors
/// The text contains a NUL or the registry refused the write.
pub(crate) fn write_run_value(name: &str, value: &str) -> Result<(), NativeError> {
    let (sub, name) = (wide(OsStr::new(RUN_KEY))?, wide(OsStr::new(name))?);
    let data = wide(OsStr::new(value))?;
    let bytes: Vec<u8> = data.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    let len = u32::try_from(bytes.len()).map_err(|_| NativeError::InvalidInput("value is too long"))?;
    let mut key = 0;
    // SAFETY: all pointers are valid for the call; the key is closed by `Key`.
    let code = unsafe {
        RegCreateKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, std::ptr::null(), 0, KEY_SET_VALUE, std::ptr::null(), &raw mut key, std::ptr::null_mut())
    };
    if code != 0 {
        return Err(status("RegCreateKeyExW", code));
    }
    let key = Key(key);
    // SAFETY: `bytes` holds `len` readable bytes, including the terminating NUL of a REG_SZ.
    let code = unsafe { RegSetValueExW(key.0, name.as_ptr(), 0, REG_SZ, bytes.as_ptr(), len) };
    if code == 0 { Ok(()) } else { Err(status("RegSetValueExW", code)) }
}

/// Remove the value `name`; true when something was removed.
///
/// # Errors
/// The registry refused access.
pub(crate) fn delete_run_value(name: &str) -> Result<bool, NativeError> {
    let Some(key) = open(KEY_SET_VALUE)? else { return Ok(false) };
    let name = wide(OsStr::new(name))?;
    // SAFETY: the name is NUL-terminated and the key is open for writing.
    match unsafe { RegDeleteValueW(key.0, name.as_ptr()) } {
        0 => Ok(true),
        ERROR_FILE_NOT_FOUND => Ok(false),
        other => Err(status("RegDeleteValueW", other)),
    }
}
