//! The private session folder of a `--new-instance`. The first instance keeps the profile's own session; every extra
//! instance gets `<profile>/instances/<pid>-<millis>/` for its session, checkpoints and browser state, so two running
//! copies never write the same file. Preferences and keys stay in the shared profile (read-mostly).
//!
//! The folder is locked while its instance runs. A folder nobody holds is a crashed instance: [`recoverable`] lists
//! them, and [`adopt`] claims one atomically so that two starting instances cannot both recover it.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use super::LaunchError;
use crate::platform::native::NativeError;

/// The folder under the profile that holds every extra instance.
pub(crate) const INSTANCES_DIR: &str = "instances";
const LOCK_FILE: &str = "instance.lock";
static SEQUENCE: AtomicU32 = AtomicU32::new(0);

/// A session folder owned by this process until dropped.
#[derive(Debug)]
pub(crate) struct PrivateDir {
    pub dir: PathBuf,
    _lock: File,
}

fn failed(error: io::Error) -> LaunchError {
    LaunchError::Native(NativeError::Io(error))
}

fn lock(dir: &Path) -> Result<Option<File>, LaunchError> {
    let file = OpenOptions::new().create(true).write(true).truncate(false).open(dir.join(LOCK_FILE)).map_err(failed)?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(failed(error)),
    }
}

/// Create and lock a new private folder for this process.
///
/// # Errors
/// The folder or its lock file could not be created.
pub(crate) fn create(profile: &Path) -> Result<PrivateDir, LaunchError> {
    let millis = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let dir = profile.join(INSTANCES_DIR).join(format!("{}-{millis}-{}", std::process::id(), SEQUENCE.fetch_add(1, Ordering::Relaxed)));
    fs::create_dir_all(&dir).map_err(failed)?;
    match lock(&dir)? {
        Some(lock) => Ok(PrivateDir { dir, _lock: lock }),
        None => Err(failed(io::Error::other("the new instance folder is already in use"))),
    }
}

/// Folders of instances that are no longer running and left something behind. Listing does not claim them.
///
/// # Errors
/// The instances folder exists but cannot be read.
pub(crate) fn recoverable(profile: &Path) -> Result<Vec<PathBuf>, LaunchError> {
    let root = profile.join(INSTANCES_DIR);
    let entries = match fs::read_dir(&root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let dir = entry.map_err(failed)?.path();
        let has_state = fs::read_dir(&dir).map_err(failed)?.filter_map(Result::ok).any(|e| e.file_name() != LOCK_FILE);
        if has_state && lock(&dir)?.is_some() {
            found.push(dir);
        }
    }
    found.sort();
    Ok(found)
}

/// Claim a crashed instance's folder. `None` when another process adopted it first or it is still running.
///
/// # Errors
/// The lock file could not be opened.
pub(crate) fn adopt(dir: &Path) -> Result<Option<PrivateDir>, LaunchError> {
    Ok(lock(dir)?.map(|lock| PrivateDir { dir: dir.to_path_buf(), _lock: lock }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("notepp-private-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extra_instances_get_their_own_folders_and_crashed_ones_are_found_once() {
        let profile = scratch("iso");
        let first = create(&profile).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let second = create(&profile).unwrap();
        assert_ne!(first.dir, second.dir, "two live instances never share a session folder");
        assert!(first.dir.starts_with(profile.join(INSTANCES_DIR)));
        fs::write(first.dir.join("gpui-session.json"), b"{}").unwrap();
        fs::write(second.dir.join("gpui-session.json"), b"{}").unwrap();
        assert_eq!(recoverable(&profile).unwrap(), Vec::<PathBuf>::new(), "running instances are never offered for recovery");
        let crashed = first.dir.clone();
        drop(first);
        assert_eq!(recoverable(&profile).unwrap(), std::slice::from_ref(&crashed));
        let adopted = adopt(&crashed).unwrap().expect("a free folder can be adopted");
        assert!(adopt(&crashed).unwrap().is_none(), "a second adopter is refused");
        assert_eq!(recoverable(&profile).unwrap(), Vec::<PathBuf>::new());
        drop((adopted, second));
        fs::remove_dir_all(profile).unwrap();
    }

    #[test]
    fn a_folder_with_only_its_lock_is_not_a_recovery() {
        let profile = scratch("empty");
        drop(create(&profile).unwrap());
        assert_eq!(recoverable(&profile).unwrap(), Vec::<PathBuf>::new());
        fs::remove_dir_all(profile).unwrap();
    }
}
