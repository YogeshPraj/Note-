//! Starting with the system: a per-user Run entry that launches the program with `--tray` so it waits in the tray. The
//! entry is compared first and rewritten only when it differs, so it always names the running program.

use std::path::Path;

use super::LaunchError;
use super::args::TRAY_FLAG;
use crate::platform::native::{delete_run_value, read_run_value, write_run_value};

/// The Run value's name. It is distinct from the shipping wx build's `Note++` value, which this program must never overwrite or delete.
pub(crate) const DEFAULT_ENTRY: &str = "Note++ GPUI";
/// The shipping wx build's value; [`sync`] refuses to touch it.
const WX_ENTRY: &str = "Note++";

/// Where the entry lives; the real one is the registry, tests use memory.
pub(crate) trait RunStore {
    fn read(&mut self, name: &str) -> Result<Option<String>, LaunchError>;
    fn write(&mut self, name: &str, value: &str) -> Result<(), LaunchError>;
    fn delete(&mut self, name: &str) -> Result<bool, LaunchError>;
}

/// `HKCU\...\Run`.
#[derive(Debug, Default)]
pub(crate) struct RegistryRunStore;

impl RunStore for RegistryRunStore {
    fn read(&mut self, name: &str) -> Result<Option<String>, LaunchError> {
        Ok(read_run_value(name)?)
    }

    fn write(&mut self, name: &str, value: &str) -> Result<(), LaunchError> {
        Ok(write_run_value(name, value)?)
    }

    fn delete(&mut self, name: &str) -> Result<bool, LaunchError> {
        Ok(delete_run_value(name)?)
    }
}

/// What a sync did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Unchanged,
    Written,
    Removed,
}

/// The command line the entry holds.
///
/// # Errors
/// The path contains a quote, which no Run value can carry safely.
pub(crate) fn command_line(exe: &Path) -> Result<String, LaunchError> {
    let text = exe.to_string_lossy();
    if text.contains('"') || exe.as_os_str().to_str().is_none() {
        return Err(LaunchError::InvalidExecutablePath(exe.to_path_buf()));
    }
    Ok(format!("\"{text}\" {TRAY_FLAG}"))
}

/// Make the entry match `enabled`.
///
/// # Errors
/// The store refused, or the program's path cannot be written as a command line.
pub(crate) fn sync(store: &mut impl RunStore, name: &str, exe: &Path, enabled: bool) -> Result<Change, LaunchError> {
    if name.trim().eq_ignore_ascii_case(WX_ENTRY) {
        return Err(LaunchError::ReservedEntry(name.to_owned()));
    }
    let current = store.read(name)?;
    if !enabled {
        return Ok(if current.is_some() && store.delete(name)? { Change::Removed } else { Change::Unchanged });
    }
    let wanted = command_line(exe)?;
    if current.as_deref() == Some(wanted.as_str()) {
        return Ok(Change::Unchanged);
    }
    store.write(name, &wanted)?;
    Ok(Change::Written)
}

/// [`sync`] for the running program and the real registry. This changes the user's sign-in programs: call it only when
/// the user changed the setting or when the setting is on at startup.
///
/// # Errors
/// As [`sync`], or the program's own path is unknown.
pub(crate) fn sync_current(name: &str, enabled: bool) -> Result<Change, LaunchError> {
    let exe = std::env::current_exe().map_err(LaunchError::Executable)?;
    sync(&mut RegistryRunStore, name, &exe, enabled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Memory(HashMap<String, String>);

    impl RunStore for Memory {
        fn read(&mut self, name: &str) -> Result<Option<String>, LaunchError> {
            Ok(self.0.get(name).cloned())
        }

        fn write(&mut self, name: &str, value: &str) -> Result<(), LaunchError> {
            self.0.insert(name.into(), value.into());
            Ok(())
        }

        fn delete(&mut self, name: &str) -> Result<bool, LaunchError> {
            Ok(self.0.remove(name).is_some())
        }
    }

    #[test]
    fn the_entry_follows_the_setting_and_the_running_program() {
        let (mut store, one, two) = (Memory::default(), Path::new("C:\\Apps\\Note++\\a.exe"), Path::new("D:\\New place\\b.exe"));
        assert_eq!(sync(&mut store, DEFAULT_ENTRY, one, true).unwrap(), Change::Written);
        assert_eq!(store.0[DEFAULT_ENTRY], "\"C:\\Apps\\Note++\\a.exe\" --tray");
        assert_eq!(sync(&mut store, DEFAULT_ENTRY, one, true).unwrap(), Change::Unchanged);
        assert_eq!(sync(&mut store, DEFAULT_ENTRY, two, true).unwrap(), Change::Written, "moved program is renamed");
        assert_eq!(sync(&mut store, DEFAULT_ENTRY, two, false).unwrap(), Change::Removed);
        assert_eq!(sync(&mut store, DEFAULT_ENTRY, two, false).unwrap(), Change::Unchanged);
        assert!(store.0.is_empty());
    }

    #[test]
    fn a_path_with_a_quote_is_refused_instead_of_written() {
        let mut store = Memory::default();
        assert!(matches!(sync(&mut store, "note++", Path::new("C:\\a.exe"), true), Err(LaunchError::ReservedEntry(_))));
        assert!(matches!(sync(&mut store, "Note++", Path::new("C:\\a.exe"), false), Err(LaunchError::ReservedEntry(_))));
        assert!(matches!(sync(&mut store, DEFAULT_ENTRY, Path::new("C:\\a\"b.exe"), true), Err(LaunchError::InvalidExecutablePath(_))));
        assert!(store.0.is_empty());
    }
}
