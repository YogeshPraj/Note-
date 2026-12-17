use std::{
    collections::VecDeque,
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// Discover project files with the shared exclusion policy and an explicit error/cancellation result.
///
/// # Errors
/// Returns directory/metadata errors with their path, or `Interrupted` when cancelled.
pub fn scan_files_cancellable(root: &Path, limit: usize, cancel: &AtomicBool) -> io::Result<Vec<PathBuf>> {
    collect(root, limit, cancel, true)
}

pub(super) fn skipping_errors(root: &Path, limit: usize) -> Vec<PathBuf> {
    match collect(root, limit, &AtomicBool::new(false), false) {
        Ok(files) => files,
        Err(error) => {
            eprintln!("Cannot list project files: {error}");
            vec![]
        }
    }
}

fn collect(root: &Path, limit: usize, cancel: &AtomicBool, strict: bool) -> io::Result<Vec<PathBuf>> {
    let mut files = vec![];
    let mut queue = VecDeque::from([root.to_path_buf()]);
    while let Some(directory) = queue.pop_front() {
        check(cancel)?;
        if files.len() == limit {
            break;
        }
        for entry in entries(&directory, strict)? {
            check(cancel)?;
            let path = entry.path();
            let Some(kind) = tolerate(entry.file_type().map_err(|error| at(&path, &error)), strict)? else { continue };
            if kind.is_dir() {
                if !super::SKIP.iter().any(|name| entry.file_name() == *name) {
                    queue.push_back(path);
                }
            } else {
                files.push(path);
                if files.len() == limit {
                    break;
                }
            }
        }
    }
    Ok(files)
}

fn entries(directory: &Path, strict: bool) -> io::Result<Vec<fs::DirEntry>> {
    let Some(read) = tolerate(fs::read_dir(directory).map_err(|error| at(directory, &error)), strict)? else { return Ok(vec![]) };
    let mut entries = vec![];
    for entry in read {
        if let Some(entry) = tolerate(entry.map_err(|error| at(directory, &error)), strict)? {
            entries.push(entry);
        }
    }
    entries.sort_by_key(fs::DirEntry::file_name);
    Ok(entries)
}

fn tolerate<T>(result: io::Result<T>, strict: bool) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(_) if !strict => Ok(None),
        Err(error) => Err(error),
    }
}

fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) { Err(io::Error::new(io::ErrorKind::Interrupted, "Project file discovery cancelled.")) } else { Ok(()) }
}

fn at(path: &Path, error: &io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("Cannot list {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn discovery_reports_missing_roots_and_cancellation() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let files = scan_files_cancellable(&root, 2, &AtomicBool::new(false)).unwrap();
        assert_eq!(files.len(), 2);
        assert!(scan_files_cancellable(&root.join("missing-index-test-root"), 2, &AtomicBool::new(false)).is_err());
        assert_eq!(scan_files_cancellable(&root, 2, &AtomicBool::new(true)).unwrap_err().kind(), io::ErrorKind::Interrupted);
    }
}
