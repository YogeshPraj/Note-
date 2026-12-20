//! Per-user, per-profile single-instance claim. The name includes a hash of the profile folder, so an isolated review
//! or packaged profile never collides with another one.

use std::path::Path;

use super::{LaunchArgs, LaunchError};
#[cfg(windows)]
use crate::platform::native::{Acquire, NamedMutex, acquire};

/// The name's version prefix; change it if the hand-off format ever becomes incompatible.
const PREFIX: &str = "Local\\NoteppGpui-v1-";
#[cfg(not(windows))]
const LOCK_FILE: &str = "instance.lock";

/// The claim name for `profile` (case-insensitive paths, as on Windows).
pub(crate) fn claim_name(profile: &Path) -> String {
    let text = profile.to_string_lossy().to_lowercase().replace('/', "\\");
    let hash = text.trim_end_matches('\\').bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3));
    format!("{PREFIX}{hash:016x}")
}

/// Keeps the claim for as long as the program runs.
#[derive(Debug)]
pub(crate) struct PrimaryGuard {
    _claim: Option<Claim>,
}

/// Which process this is.
#[derive(Debug)]
pub(crate) enum Role {
    /// The first (or a standalone `--new-instance`): run the application.
    Primary(PrimaryGuard),
    /// Another instance is running: hand the files over and exit.
    Secondary,
}

/// Decide the role. A `--new-instance` never claims the name, so it neither receives hand-offs nor blocks the first.
///
/// # Errors
/// The claim could not be created.
pub(crate) fn claim(profile: &Path, args: &LaunchArgs) -> Result<Role, LaunchError> {
    if args.new_instance {
        return Ok(Role::Primary(PrimaryGuard { _claim: None }));
    }
    Ok(match take(profile)? {
        Some(claim) => Role::Primary(PrimaryGuard { _claim: Some(claim) }),
        None => Role::Secondary,
    })
}

/// The held claim: a named mutex on Windows.
#[cfg(windows)]
type Claim = NamedMutex;

#[cfg(windows)]
fn take(profile: &Path) -> Result<Option<Claim>, LaunchError> {
    Ok(match acquire(&claim_name(profile))? {
        Acquire::Owned(claim) => Some(claim),
        Acquire::Taken => None,
    })
}

/// The held claim elsewhere: an exclusive lock on a file in the profile, released when the file closes or the process ends.
#[cfg(not(windows))]
type Claim = std::fs::File;

#[cfg(not(windows))]
fn take(profile: &Path) -> Result<Option<Claim>, LaunchError> {
    use std::fs::{OpenOptions, TryLockError, create_dir_all};
    let io = |e| LaunchError::Native(crate::platform::native::NativeError::Io(e));
    create_dir_all(profile).map_err(io)?;
    let file = OpenOptions::new().create(true).write(true).truncate(false).open(profile.join(LOCK_FILE)).map_err(io)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(io(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn names_follow_the_profile_not_the_spelling() {
        let a = claim_name(Path::new("C:/Users/A/AppData/Roaming/NotePP-GPUI"));
        assert_eq!(a, claim_name(Path::new("c:\\users\\a\\appdata\\roaming\\notepp-gpui\\")));
        assert_ne!(a, claim_name(Path::new("C:\\Users\\A\\review-profile")));
        assert!(a.starts_with("Local\\NoteppGpui-v1-"));
    }

    #[test]
    fn a_profile_has_one_primary_and_standalone_instances_are_always_primary() {
        let profile = PathBuf::from(format!("Z:\\notepp-test-profile-{}", std::process::id()));
        let args = LaunchArgs::default();
        let first = claim(&profile, &args).unwrap();
        assert!(matches!(first, Role::Primary(_)));
        assert!(matches!(claim(&profile, &args).unwrap(), Role::Secondary));
        let standalone = LaunchArgs { new_instance: true, ..LaunchArgs::default() };
        assert!(matches!(claim(&profile, &standalone).unwrap(), Role::Primary(_)));
    }
}
