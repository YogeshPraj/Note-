//! Find in Files worker: walks a folder with filter, recursion and hidden-file choices, and searches each text file.
//!
//! It runs off the UI thread, checks the cancellation flag between entries and inside every file, and is bounded by
//! [`MAX_FILE_BYTES`] per file, [`MAX_HITS`] results and [`MAX_FILES`] searched files. Files it cannot search (too large,
//! unreadable, binary, symbolic links) are counted and listed in the summary, never silently dropped.
use super::{
    results::{Entry, Stamp},
    search::{
        engine::{self, hits_from_spans},
        error::SearchError,
    },
};
use notepp_core::{
    doc,
    error::Error as CoreError,
    search::{self, Opts},
};
use std::{
    fmt::Write as _,
    fs,
    io::Read as _,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
};

/// The owner's 8 MiB checkpoint limit: a larger file could not be opened from its result either.
pub(crate) const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub(crate) const MAX_HITS: usize = search::MAX_HITS;
pub(crate) const MAX_FILES: usize = 100_000;
const MAX_LISTED_SKIPS: usize = 20;
const SKIP_DIRS: [&str; 5] = ["node_modules", "target", ".git", ".svn", ".hg"];

#[derive(Clone, Debug)]
pub(crate) struct Query {
    pub root: PathBuf,
    pub filters: String,
    pub recursive: bool,
    pub hidden: bool,
    pub opts: Opts,
}

/// Live counters of a running search; the UI polls them while the worker runs.
#[derive(Debug, Default)]
pub(crate) struct Progress {
    pub files: AtomicUsize,
    pub hits: AtomicUsize,
    pub done: AtomicBool,
    /// Set by the completion handler; a finished worker that never reported was cancelled or failed.
    pub reported: AtomicBool,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SkipReason {
    TooLarge,
    Binary,
    Symlink,
    Unreadable(String),
}

#[derive(Debug)]
pub(crate) struct Skip {
    pub path: PathBuf,
    pub reason: SkipReason,
}

#[derive(Debug, Default)]
pub(crate) struct Outcome {
    pub entries: Vec<Entry>,
    pub searched: usize,
    /// The first few skipped files; see `skipped_total` for the count.
    pub skipped: Vec<Skip>,
    pub skipped_total: usize,
    /// More results or files than the limits allow; the list is incomplete.
    pub truncated: bool,
}

impl Outcome {
    fn skip(&mut self, path: PathBuf, reason: SkipReason) {
        self.skipped_total += 1;
        if self.skipped.len() < MAX_LISTED_SKIPS {
            self.skipped.push(Skip { path, reason });
        }
    }

    pub(crate) fn summary(&self) -> String {
        let files = self.entries.iter().filter_map(|entry| entry.path.as_ref()).collect::<std::collections::HashSet<_>>().len();
        let plural = super::search::plural;
        let mut text =
            format!("{} in {}; {} searched", plural(self.entries.len(), "hit", "hits"), plural(files, "file", "files"), plural(self.searched, "file", "files"));
        if self.skipped_total > 0 {
            let first = self.skipped.first().map_or_else(String::new, |skip| format!(" (first: {} {})", skip.path.display(), reason_text(&skip.reason)));
            let _ = write!(text, ", {} skipped{first}", self.skipped_total);
        }
        if self.truncated {
            let _ = write!(text, ". Stopped at the limit of {MAX_HITS} hits or {MAX_FILES} files; narrow the search");
        }
        text
    }
}

fn reason_text(reason: &SkipReason) -> String {
    match reason {
        SkipReason::TooLarge => "exceeds the 8 MiB limit".into(),
        SkipReason::Binary => "is binary".into(),
        SkipReason::Symlink => "is a symbolic link".into(),
        SkipReason::Unreadable(error) => format!("cannot be read: {error}"),
    }
}

/// Search the folder without progress reporting.
///
/// # Errors
/// As [`run_with`].
#[cfg(test)]
pub(crate) fn run(query: &Query, cancel: &AtomicBool) -> Result<Outcome, SearchError> {
    run_with(query, cancel, &Progress::default())
}

/// Search the folder, publishing the number of files searched and hits found so far for a live status.
///
/// # Errors
/// The pattern's error, [`SearchError::NotAFolder`] / [`SearchError::Io`] for the root, or [`SearchError::Cancelled`].
pub(crate) fn run_with(query: &Query, cancel: &AtomicBool, progress: &Progress) -> Result<Outcome, SearchError> {
    if query.opts.find.is_empty() {
        return Err(SearchError::Pattern(CoreError::EmptyPattern));
    }
    search::compile(&query.opts)?;
    let root_meta = fs::metadata(&query.root).map_err(|error| SearchError::Io(query.root.clone(), error))?;
    if !root_meta.is_dir() {
        return Err(SearchError::NotAFolder(query.root.clone()));
    }
    let mut outcome = Outcome::default();
    let mut stack = vec![query.root.clone()];
    while let Some(dir) = stack.pop() {
        let listing = match fs::read_dir(&dir) {
            Ok(listing) => listing,
            Err(error) if dir == query.root => return Err(SearchError::Io(dir, error)),
            Err(error) => {
                outcome.skip(dir, SkipReason::Unreadable(error.to_string()));
                continue;
            }
        };
        let mut entries = Vec::new();
        for entry in listing {
            match entry {
                Ok(entry) => entries.push(entry),
                Err(error) => outcome.skip(dir.clone(), SkipReason::Unreadable(error.to_string())),
            }
        }
        entries.sort_by_key(fs::DirEntry::file_name);
        let mut folders = Vec::new();
        for entry in entries {
            if cancel.load(Ordering::Relaxed) {
                return Err(SearchError::Cancelled);
            }
            visit(&entry, query, (cancel, progress), &mut outcome, &mut folders)?;
            if outcome.truncated {
                return Ok(outcome);
            }
        }
        stack.extend(folders.into_iter().rev());
    }
    Ok(outcome)
}

fn visit(
    entry: &fs::DirEntry,
    query: &Query,
    (cancel, progress): (&AtomicBool, &Progress),
    outcome: &mut Outcome,
    folders: &mut Vec<PathBuf>,
) -> Result<(), SearchError> {
    let (path, name) = (entry.path(), entry.file_name().to_string_lossy().into_owned());
    let kind = match entry.file_type() {
        Ok(kind) => kind,
        Err(error) => {
            outcome.skip(path, SkipReason::Unreadable(error.to_string()));
            return Ok(());
        }
    };
    if !query.hidden && is_hidden(entry, &name) {
        return Ok(());
    }
    if kind.is_symlink() {
        // Following links could leave the chosen folder or loop.
        if search::passes_filter(&query.filters, &name) {
            outcome.skip(path, SkipReason::Symlink);
        }
    } else if kind.is_dir() {
        if query.recursive && !SKIP_DIRS.contains(&name.as_str()) && !search::excludes_folder(&query.filters, &name) {
            folders.push(path);
        }
    } else if search::passes_filter(&query.filters, &name) {
        search_file(entry, &path, query, (cancel, progress), outcome)?;
    }
    Ok(())
}

fn is_hidden(entry: &fs::DirEntry, name: &str) -> bool {
    name.starts_with('.') || hidden_attribute(entry)
}

#[cfg(windows)]
fn hidden_attribute(entry: &fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
    entry.metadata().is_ok_and(|meta| meta.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0)
}

#[cfg(not(windows))]
fn hidden_attribute(_: &fs::DirEntry) -> bool {
    false
}

fn read_bounded(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(8000)].contains(&0) && !doc::is_utf16(bytes)
}

/// The decoded text of a file worth searching, with its identity, or the reason it is skipped.
fn load(entry: &fs::DirEntry, path: &Path) -> Result<(Stamp, String), SkipReason> {
    let unreadable = |error: std::io::Error| SkipReason::Unreadable(error.to_string());
    // Taken before reading, so a file changed during the read is reported stale when its result is opened.
    let meta = entry.metadata().map_err(unreadable)?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(SkipReason::TooLarge);
    }
    let stamp = Stamp::new(meta.len(), meta.modified().ok());
    let bytes = read_bounded(path).map_err(unreadable)?;
    if u64::try_from(bytes.len()).is_ok_and(|len| len > MAX_FILE_BYTES) {
        return Err(SkipReason::TooLarge);
    }
    if is_binary(&bytes) {
        return Err(SkipReason::Binary);
    }
    Ok((stamp, doc::decode(&bytes).0))
}

fn search_file(
    entry: &fs::DirEntry,
    path: &Path,
    query: &Query,
    (cancel, progress): (&AtomicBool, &Progress),
    outcome: &mut Outcome,
) -> Result<(), SearchError> {
    if outcome.searched >= MAX_FILES {
        outcome.truncated = true;
        return Ok(());
    }
    let (stamp, text) = match load(entry, path) {
        Ok(loaded) => loaded,
        Err(reason) => {
            outcome.skip(path.to_path_buf(), reason);
            return Ok(());
        }
    };
    let found = engine::scan(&text, &query.opts, MAX_HITS - outcome.entries.len(), cancel)?;
    outcome.searched += 1;
    progress.files.store(outcome.searched, Ordering::Relaxed);
    outcome.truncated |= !found.complete;
    outcome.entries.extend(hits_from_spans(&text, &found.spans).into_iter().map(|mut hit| {
        hit.path = Some(path.to_path_buf());
        Entry::new(hit, &text, Some(stamp))
    }));
    progress.hits.store(outcome.entries.len(), Ordering::Relaxed);
    Ok(())
}

#[cfg(test)]
mod tests;
