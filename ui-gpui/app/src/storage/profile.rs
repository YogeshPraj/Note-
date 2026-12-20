//! The encryption profile (wrapped keys only; never a password, recovery key or data key) in the isolated app profile.
use super::{invalid, read_bounded};
use notepp_core::crypto::Profile;
use std::io;
use std::path::Path;
use std::sync::atomic::AtomicBool;

const PROFILE_FILE: &str = "gpui-encryption.json";
const PROFILE_LIMIT: usize = 1024 * 1024;

/// Absence is `Ok(None)`; a damaged profile is an error and is never replaced silently.
/// # Errors
/// IO or a file that is not an encryption profile.
pub(crate) fn load_key_profile(dir: &Path) -> io::Result<Option<Profile>> {
    match read_bounded(&dir.join(PROFILE_FILE), PROFILE_LIMIT, &AtomicBool::new(false)) {
        Ok(bytes) => {
            let text = String::from_utf8(bytes).map_err(|_| invalid("The encryption profile is not UTF-8"))?;
            Profile::parse(&text).map(Some).ok_or_else(|| invalid("The encryption profile is damaged"))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Atomically store the wrapped-key profile.
/// # Errors
/// IO failures; the previous profile is unchanged on failure.
pub(crate) fn save_key_profile(dir: &Path, profile: &Profile) -> io::Result<()> {
    std::fs::create_dir_all(dir)?;
    notepp_core::files::atomic_write(&dir.join(PROFILE_FILE), profile.to_json().as_bytes())
}
