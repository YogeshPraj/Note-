//! Bounded, cancellable disk reads for the workspace tree. These run on worker threads only.
use super::tree::{Entry, Kind, Listing, MAX_ENTRIES_PER_DIR, Slot};
use std::{
    fmt, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// Raw directory entries examined per folder; a folder of millions of names must not stall the worker.
const MAX_SCAN: usize = 100_000;
/// Version-control metadata that is never shown (as in the original tree).
const HIDDEN: [&str; 1] = [".git"];

#[derive(Debug)]
pub(crate) enum WorkspaceError {
    Cancelled,
    Read { path: PathBuf, source: io::Error },
}

impl fmt::Display for WorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("The folder read was cancelled"),
            Self::Read { path, source } => write!(f, "Cannot read {}: {source}", path.display()),
        }
    }
}

impl std::error::Error for WorkspaceError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Cancelled => None,
            Self::Read { source, .. } => Some(source),
        }
    }
}

impl WorkspaceError {
    /// The slot a failed read leaves in the tree; a cancellation leaves none.
    pub(crate) fn into_slot(self) -> Option<Slot> {
        match self {
            Self::Cancelled => None,
            Self::Read { source, .. } => Some(Slot::Failed { kind: source.kind(), text: source.to_string() }),
        }
    }
}

fn check(cancel: &AtomicBool) -> Result<(), WorkspaceError> {
    if cancel.load(Ordering::Acquire) { Err(WorkspaceError::Cancelled) } else { Ok(()) }
}

/// Folders first, then files, each in case-insensitive name order. Symbolic links are listed as files and never
/// followed, so a link cycle cannot grow the tree.
///
/// # Errors
/// `Cancelled` when `cancel` is raised; `Read` when the folder or an entry cannot be read.
pub(crate) fn list_dir(dir: &Path, cancel: &AtomicBool) -> Result<Listing, WorkspaceError> {
    let read = |source| WorkspaceError::Read { path: dir.to_path_buf(), source };
    let mut found: Vec<(bool, String, PathBuf)> = Vec::new();
    let mut omitted = false;
    for (seen, entry) in std::fs::read_dir(dir).map_err(read)?.enumerate() {
        check(cancel)?;
        if seen >= MAX_SCAN {
            omitted = true;
            break;
        }
        let entry = entry.map_err(read)?;
        let is_dir = entry.file_type().map_err(read)?.is_dir();
        let name = entry.file_name().to_string_lossy().into_owned();
        if !(is_dir && HIDDEN.contains(&name.as_str())) {
            found.push((is_dir, name.to_lowercase(), entry.path()));
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
    omitted |= found.len() > MAX_ENTRIES_PER_DIR;
    let entries =
        found.into_iter().take(MAX_ENTRIES_PER_DIR).map(|(is_dir, _, path)| Entry { path, kind: if is_dir { Kind::Dir } else { Kind::File } }).collect();
    Ok(Listing { entries, omitted })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("notepp_workspace_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn folders_come_first_git_is_hidden_and_order_ignores_case() {
        let root = scratch("order");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        std::fs::create_dir_all(root.join("Zeta")).unwrap();
        std::fs::write(root.join("b.txt"), "").unwrap();
        std::fs::write(root.join("A.txt"), "").unwrap();
        let listing = list_dir(&root, &AtomicBool::new(false)).unwrap();
        let names: Vec<_> = listing.entries.iter().map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Zeta", "A.txt", "b.txt"]);
        assert!(!listing.omitted);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_cancelled_read_stops_and_a_missing_folder_is_an_error() {
        let root = scratch("cancel");
        std::fs::write(root.join("a"), "").unwrap();
        assert!(matches!(list_dir(&root, &AtomicBool::new(true)), Err(WorkspaceError::Cancelled)));
        let missing = root.join("nope");
        let error = list_dir(&missing, &AtomicBool::new(false)).unwrap_err();
        assert!(matches!(error.into_slot(), Some(Slot::Failed { kind: io::ErrorKind::NotFound, .. })));
        std::fs::remove_dir_all(root).unwrap();
    }
}
