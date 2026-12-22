//! Read-only Markdown library snapshots. Run discovery and search on a worker; editor services own all writes.

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

use crate::error::Error;

mod metadata;
mod scan;
#[cfg(test)]
mod tests;

/// Existing editor checkpoint limits, applied before retaining a note.
pub const MAX_FILE_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_LINE_BYTES: usize = 64 * 1024;
/// Maximum source bytes retained in a snapshot, not a whole-process memory limit.
pub const MAX_LIBRARY_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_NOTES: usize = crate::files::INDEX_LIMIT;

/// One operation's progress. Use a fresh value for each scan; cancellation also works during search.
#[derive(Debug, Default)]
pub struct Progress {
    pub entries: AtomicUsize,
    pub notes: AtomicUsize,
    pub cancel: AtomicBool,
}

impl Progress {
    pub(super) fn check(&self) -> Result<(), Error> {
        if self.cancel.load(Ordering::Relaxed) { Err(Error::Cancelled) } else { Ok(()) }
    }
}

/// A library root, independent of the UI, settings, cache locations and document buffers.
#[derive(Debug, Clone)]
pub struct Library {
    root: PathBuf,
}

/// Windows `canonicalize` answers `\\?\C:\…`, which then shows in titles and recent files. Keep the ordinary
/// drive form when it means the same file: a drive path short enough to need no long-path prefix.
pub fn plain(path: PathBuf) -> PathBuf {
    if cfg!(windows)
        && let Some(rest) = path.to_str().and_then(|text| text.strip_prefix(r"\\?\"))
        && rest.as_bytes().get(1..3) == Some(b":\\".as_slice())
        && rest.len() < 248
    {
        return PathBuf::from(rest);
    }
    path
}

impl Library {
    /// Resolve a chosen root, retaining its native filesystem spelling.
    ///
    /// # Errors
    /// Reports an inaccessible root or a path that is not a directory.
    pub fn open(root: &Path) -> Result<Self, Error> {
        let root = plain(std::fs::canonicalize(root).map_err(|error| io_error(root, &error))?);
        if !root.is_dir() {
            return Err(Error::InvalidRequest(format!("Library root is not a directory: {}", root.display())));
        }
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Read a new, complete snapshot. No cached text is substituted on failure and no files are written.
    ///
    /// # Errors
    /// Reports cancellation, traversal/read failures, invalid UTF-8 or exceeded limits, with the affected path.
    /// Dot-prefixed entries and symbolic links are excluded by policy. Previously returned snapshots remain caller-owned.
    pub fn snapshot(&self, progress: &Progress) -> Result<Snapshot, Error> {
        scan::snapshot(&self.root, progress)
    }
}

/// One Markdown note, identified by its exact root-relative path rather than a case-folded name.
#[derive(Debug, Clone)]
pub struct Note {
    pub path: PathBuf,
    pub title: String,
    /// Lowercase inline hashtags, sorted and deduplicated. Code and frontmatter are not interpreted as tags.
    pub tags: Vec<String>,
    text: String,
}

/// A point-in-time view. Refresh after editor saves or external changes; search never rereads the filesystem.
#[derive(Debug)]
pub struct Snapshot {
    root: PathBuf,
    folders: Vec<PathBuf>,
    notes: Vec<Note>,
}

impl Snapshot {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Root-relative folders, including empty folders. The root itself is not listed.
    pub fn folders(&self) -> &[PathBuf] {
        &self.folders
    }

    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// Match all whitespace-separated literal words across title, relative path or content, and every selected tag.
    /// Matching is Unicode-lowercased; tags are exact, with an optional leading `#`. An empty query lists all notes.
    ///
    /// # Errors
    /// Returns [`Error::Cancelled`] when requested. A cancelled search never returns partial results.
    pub fn search(&self, query: &str, tags: &[String], progress: &Progress) -> Result<Vec<&Note>, Error> {
        progress.check()?;
        let words: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
        let tags: Vec<_> = tags.iter().map(|tag| tag.trim().trim_start_matches('#').to_lowercase()).collect();
        let mut found = Vec::new();
        for note in &self.notes {
            progress.check()?;
            if !tags.iter().all(|tag| note.tags.contains(tag)) {
                continue;
            }
            if words.is_empty() || matches_words(note, &words) {
                found.push(note);
            }
        }
        progress.check()?;
        Ok(found)
    }
}

fn matches_words(note: &Note, words: &[String]) -> bool {
    let title = note.title.to_lowercase();
    let path = note.path.to_string_lossy().to_lowercase();
    let body = note.text.to_lowercase();
    words.iter().all(|word| title.contains(word) || path.contains(word) || body.contains(word))
}

fn io_error(path: &Path, error: &std::io::Error) -> Error {
    Error::Io(format!("Cannot read library path {}: {error}", path.display()))
}

fn limit_error(path: &Path, limit: &str) -> Error {
    Error::InvalidRequest(format!("Library limit exceeded at {}: {limit}", path.display()))
}
