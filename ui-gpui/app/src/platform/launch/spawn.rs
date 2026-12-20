//! Starting a second, standalone copy (View > Move/Open in New Instance).

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;

use super::LaunchError;
use super::args::NEW_INSTANCE_FLAG;

/// The arguments of a new instance: the flag, then `--` so that no file name can be read as a flag.
pub(crate) fn new_instance_args(files: &[PathBuf]) -> Vec<OsString> {
    [OsString::from(NEW_INSTANCE_FLAG), OsString::from("--")].into_iter().chain(files.iter().map(OsString::from)).collect()
}

/// Start this program again as a standalone instance that opens `files`.
///
/// # Errors
/// The program's own path is unknown or the process could not start.
pub(crate) fn spawn_new_instance(files: &[PathBuf]) -> Result<(), LaunchError> {
    let exe = std::env::current_exe().map_err(LaunchError::Executable)?;
    Command::new(exe).args(new_instance_args(files)).spawn().map_err(LaunchError::Spawn)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::launch::LaunchArgs;

    #[test]
    fn a_new_instance_round_trips_through_the_parser() {
        let files = vec![PathBuf::from("--tray"), PathBuf::from("C:\\a b\\c.txt")];
        let parsed = LaunchArgs::parse(new_instance_args(&files));
        assert!(parsed.new_instance && !parsed.tray);
        assert_eq!(parsed.files, files);
    }
}
