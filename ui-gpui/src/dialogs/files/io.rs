use crate::contract::{
    dialog::{FileFilter, FileSelection, Response},
    error::{Result, UiError},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Debug, Clone)]
pub(super) struct Entry {
    pub(super) path: PathBuf,
    pub(super) label: String,
    pub(super) directory: bool,
    pub(super) error: Option<String>,
}

#[derive(Debug)]
pub(super) struct Listing {
    pub(super) directory: PathBuf,
    pub(super) entries: Vec<Entry>,
}

#[derive(Debug, Clone)]
pub(super) struct Cancellation(pub(super) Arc<AtomicBool>, pub(super) Arc<AtomicBool>);

impl Cancellation {
    pub(super) fn cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire) || self.1.load(Ordering::Acquire)
    }
}

#[derive(Debug)]
pub(super) enum Scan {
    Ready(Listing),
    Cancelled,
}

pub(super) fn scan(directory: Option<PathBuf>, filter: &FileFilter, cancel: &Cancellation) -> Result<Scan> {
    if cancel.cancelled() {
        return Ok(Scan::Cancelled);
    }
    let directory = directory.map_or_else(std::env::current_dir, Ok).map_err(|error| io_error("Finding the current folder", &error))?;
    let directory = std::path::absolute(directory).map_err(|error| io_error("Resolving the selected folder", &error))?;
    let mut entries = Vec::new();
    let files = fs::read_dir(&directory).map_err(|error| io_error("Reading the selected folder", &error))?;
    for file in files {
        if cancel.cancelled() {
            return Ok(Scan::Cancelled);
        }
        let file = file.map_err(|error| io_error("Reading a folder entry", &error))?;
        let path = file.path();
        let label = file.file_name().to_string_lossy().into_owned();
        let metadata = fs::metadata(&path);
        let directory = metadata.as_ref().is_ok_and(fs::Metadata::is_dir);
        let error = match metadata {
            Ok(metadata) if metadata.is_file() || metadata.is_dir() => None,
            Ok(_) => Some("Not a regular file or folder".into()),
            Err(error) => Some(error.to_string()),
        };
        if directory || error.is_some() || filter.patterns.iter().any(|pattern| matches(pattern, &label)) {
            entries.push(Entry { path, label, directory, error });
        }
    }
    entries.sort_by(|left, right| right.directory.cmp(&left.directory).then_with(|| left.label.cmp(&right.label)).then_with(|| left.path.cmp(&right.path)));
    if cancel.cancelled() { Ok(Scan::Cancelled) } else { Ok(Scan::Ready(Listing { directory, entries })) }
}

/// Native-style filename wildcards, not extension-only filters. Brackets remain literal.
fn matches(pattern: &str, name: &str) -> bool {
    if pattern == "*.*" {
        return true;
    }
    let pattern: Vec<char> = pattern.chars().collect();
    let name: Vec<char> = name.chars().collect();
    let (mut p, mut n, mut star, mut retry) = (0, 0, None, 0);
    while n < name.len() {
        if p < pattern.len() && (pattern[p] == '?' || (pattern[p] != '*' && same(pattern[p], name[n]))) {
            p += 1;
            n += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            retry = n;
        } else if let Some(start) = star {
            retry += 1;
            n = retry;
            p = start + 1;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

fn same(left: char, right: char) -> bool {
    if cfg!(windows) { left.eq_ignore_ascii_case(&right) } else { left == right }
}

#[derive(Debug)]
pub(super) enum Checked {
    Accepted(Response),
    Replace(PathBuf),
    Cancelled,
}

pub(super) fn check(paths: Vec<PathBuf>, save: bool, filter: usize, replace: Option<&Path>, cancel: &Cancellation) -> Result<Checked> {
    if paths.is_empty() {
        return Err(UiError::InvalidInput("Select a file or enter a file name"));
    }
    if save {
        let [path] = paths.as_slice() else {
            return Err(UiError::InvalidInput("A save picker accepts exactly one destination"));
        };
        if cancel.cancelled() {
            return Ok(Checked::Cancelled);
        }
        check_save(path, filter, replace)
    } else {
        for path in &paths {
            if cancel.cancelled() {
                return Ok(Checked::Cancelled);
            }
            let metadata = fs::metadata(path).map_err(|error| io_error("Checking the selected file", &error))?;
            if !metadata.is_file() {
                return Err(UiError::InvalidInput("Select regular files, not folders or special files"));
            }
        }
        Ok(Checked::Accepted(Response::Files(Some(paths))))
    }
}

fn check_save(path: &Path, filter: usize, replace: Option<&Path>) -> Result<Checked> {
    if path.file_name().is_none() {
        return Err(UiError::InvalidInput("Enter a file name"));
    }
    let parent = path.parent().ok_or(UiError::InvalidInput("The destination must have a parent folder"))?;
    let metadata = fs::metadata(parent).map_err(|error| io_error("Checking the destination folder", &error))?;
    if !metadata.is_dir() {
        return Err(UiError::InvalidInput("The destination parent is not a folder"));
    }
    match fs::metadata(path) {
        Ok(metadata) if !metadata.is_file() => return Err(UiError::InvalidInput("The destination is a folder or special file")),
        Ok(_) if replace != Some(path) => return Ok(Checked::Replace(path.to_path_buf())),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(io_error("Checking the destination file", &error)),
    }
    Ok(Checked::Accepted(Response::Saved(Some(FileSelection { path: path.to_path_buf(), filter }))))
}

fn io_error(operation: &'static str, error: &std::io::Error) -> UiError {
    UiError::Backend { operation, detail: error.to_string() }
}

#[cfg(test)]
#[path = "io_tests.rs"]
mod tests;
