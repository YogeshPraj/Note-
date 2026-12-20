//! A named mutex: the per-user single-instance claim. The first process keeps its handle until it ends.

use std::ffi::{OsStr, c_void};

use super::NativeError;
use super::ffi::{OwnedHandle, last_error, os_error, wide};

const ERROR_ALREADY_EXISTS: u32 = 183;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attributes: *const c_void, initial_owner: i32, name: *const u16) -> isize;
}

/// The claim on a name; released when dropped or when the process ends.
#[derive(Debug)]
pub(crate) struct NamedMutex(#[allow(dead_code, reason = "held only so that the name stays claimed")] OwnedHandle);

/// Who got the name.
#[derive(Debug)]
pub(crate) enum Acquire {
    /// This process is the first; keep the value alive for as long as the program runs.
    Owned(NamedMutex),
    /// Another process already holds the name.
    Taken,
}

/// Claim `name` (use the `Local\` prefix for one claim per sign-in session).
///
/// # Errors
/// The name contains a NUL or `CreateMutexW` failed.
pub(crate) fn acquire(name: &str) -> Result<Acquire, NativeError> {
    let name = wide(OsStr::new(name))?;
    // SAFETY: the name is NUL-terminated and outlives the call; default security attributes are requested with null.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle == 0 {
        return Err(os_error("CreateMutexW"));
    }
    let exists = last_error() == ERROR_ALREADY_EXISTS;
    let owned = OwnedHandle(handle);
    Ok(if exists { Acquire::Taken } else { Acquire::Owned(NamedMutex(owned)) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_claim_on_the_same_name_is_taken() {
        let name = format!("Local\\NoteppGpuiTest-{}", std::process::id());
        let first = acquire(&name).unwrap();
        assert!(matches!(first, Acquire::Owned(_)));
        assert!(matches!(acquire(&name).unwrap(), Acquire::Taken));
        drop(first);
        assert!(matches!(acquire(&name).unwrap(), Acquire::Owned(_)), "released names can be claimed again");
        assert!(acquire("bad\0name").is_err());
    }
}
