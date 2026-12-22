//! Search results (Find All and Find in Files) with identity that survives edits: a result is only opened when the
//! document revision, or the file's size and modification time, still match what the search saw.
use super::search::error::SearchError;
use notepp_core::search::Hit;
use std::{
    io,
    ops::Range,
    path::{Path, PathBuf},
    time::SystemTime,
};

/// Longest match text kept to verify a result before selecting it.
const MATCH_CAP: usize = 4096;

/// Size and modification time of a file when it was searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    pub(crate) fn new(len: u64, modified: Option<SystemTime>) -> Self {
        Self { len, modified }
    }

    pub(crate) fn of(path: &Path) -> io::Result<Self> {
        let meta = std::fs::metadata(path)?;
        Ok(Self::new(meta.len(), meta.modified().ok()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    Document {
        id: u64,
        revision: u64,
    },
    Files {
        root: PathBuf,
    },
    /// Every open tab: each searched document and the revision it had.
    Tabs(Vec<(u64, u64)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub path: Option<PathBuf>,
    /// 1-based.
    pub line: usize,
    pub range: Range<usize>,
    pub preview: String,
    /// The matched text, or `None` when too long to verify (the whole line is selected instead).
    pub matched: Option<String>,
    pub stamp: Option<Stamp>,
    /// The document tab the entry is in, for a search of every open tab.
    pub doc: Option<u64>,
}

impl Entry {
    pub(crate) fn new(hit: Hit, text: &str, stamp: Option<Stamp>) -> Self {
        let matched = text.get(hit.start..hit.end).filter(|matched| matched.len() <= MATCH_CAP).map(str::to_owned);
        Self { path: hit.path, line: hit.line, range: hit.start..hit.end, preview: hit.text, matched, stamp, doc: None }
    }

    pub(crate) fn label(&self) -> String {
        match &self.path {
            Some(path) => format!("{}({}): {}", path.display(), self.line, self.preview),
            None => format!("Line {}: {}", self.line, self.preview),
        }
    }
}

#[derive(Debug)]
pub(crate) struct ResultSet {
    pub origin: Origin,
    pub entries: Vec<Entry>,
    pub cursor: Option<usize>,
    /// What the last search said, including limits and skipped files.
    pub summary: String,
}

impl ResultSet {
    pub(crate) fn new(origin: Origin, entries: Vec<Entry>, summary: String) -> Self {
        Self { origin, entries, cursor: None, summary }
    }

    /// F4 / Shift+F4: the next or previous result, wrapping; `None` when the list is empty.
    pub(crate) fn step(&mut self, forward: bool) -> Option<usize> {
        let count = self.entries.len();
        let next = match (self.cursor, forward) {
            (_, _) if count == 0 => return None,
            (None, true) => 0,
            (None, false) => count - 1,
            (Some(at), true) => (at + 1) % count,
            (Some(at), false) => (at + count - 1) % count,
        };
        self.cursor = Some(next);
        Some(next)
    }

    /// The entry to open, or why it can no longer be trusted. `revision` is the live revision of the searched document.
    pub(crate) fn validate(&self, index: usize, revision: Option<u64>) -> Result<&Entry, SearchError> {
        let entry = self.entries.get(index).ok_or(SearchError::Stale("The result list"))?;
        match &self.origin {
            Origin::Document { revision: searched, .. } if revision != Some(*searched) => Err(SearchError::Stale("The document")),
            Origin::Files { .. } => {
                let path = entry.path.as_deref().ok_or(SearchError::Stale("The result"))?;
                match Stamp::of(path) {
                    Ok(now) if Some(now) == entry.stamp => Ok(entry),
                    Ok(_) => Err(SearchError::Stale("The file")),
                    Err(error) => Err(SearchError::Io(path.to_path_buf(), error)),
                }
            }
            Origin::Tabs(searched) => {
                let at = entry.doc.and_then(|doc| searched.iter().find(|(id, _)| *id == doc)).map(|(_, revision)| *revision);
                if at.is_some() && at == revision { Ok(entry) } else { Err(SearchError::Stale("The document")) }
            }
            Origin::Document { .. } => Ok(entry),
        }
    }
}

/// Where a result lies in the text as it was loaded into an editor: the saved offsets when they still hold the matched
/// text, else the matched text on the same line (decoding can shift offsets, e.g. a byte-order mark), else the line.
pub(crate) fn locate(text: &str, entry: &Entry) -> Result<Range<usize>, SearchError> {
    let Some(matched) = &entry.matched else {
        return line_range(text, entry.line).ok_or(SearchError::Stale("The file"));
    };
    if text.get(entry.range.clone()) == Some(matched.as_str()) {
        return Ok(entry.range.clone());
    }
    let line = line_range(text, entry.line).ok_or(SearchError::Stale("The file"))?;
    let at = text[line.clone()].find(matched.as_str()).ok_or(SearchError::Stale("The file"))?;
    Ok(line.start + at..line.start + at + matched.len())
}

/// The byte range of a 1-based line without its line break; a lone CR separates lines in classic Mac text.
fn line_range(text: &str, line: usize) -> Option<Range<usize>> {
    let brk = if !text.contains('\n') && text.contains('\r') { '\r' } else { '\n' };
    let mut start = 0;
    for _ in 1..line {
        start += text[start..].find(brk)? + 1;
    }
    let end = text[start..].find(['\r', '\n']).map_or(text.len(), |at| start + at);
    Some(start..end)
}

#[cfg(test)]
mod tests;
