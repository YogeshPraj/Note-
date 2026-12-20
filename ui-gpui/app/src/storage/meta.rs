//! Tab metadata and file lists persisted with recovery. Additive, defaulted fields: older checkpoints still load.
use notepp_core::doc::Eol;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::PathBuf;

pub(super) const RECENT_LIMIT: usize = 10;
pub(super) const CLOSED_LIMIT: usize = 20;
pub(super) const FAVOURITE_LIMIT: usize = 500;

/// Per-document tab state. `protected` documents are persisted only as their encrypted envelope.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct TabMeta {
    pub(crate) pinned: bool,
    pub(crate) favourite: bool,
    pub(crate) color: Option<[u8; 3]>,
    /// Stable `Eol::key()`; empty means "as detected".
    pub(crate) eol: String,
    pub(crate) protected: bool,
}

impl TabMeta {
    pub(super) fn validate(&self) -> io::Result<()> {
        if !self.eol.is_empty() && Eol::from_key(&self.eol).key() != self.eol {
            return Err(super::invalid("Unknown recovery line-ending key"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Entry {
    #[serde(with = "super::native_path")]
    pub(crate) path: Option<PathBuf>,
}

/// Recent, favourite and recently-closed files, most recent first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub(crate) struct Lists {
    pub(crate) recent: Vec<Entry>,
    pub(crate) favourites: Vec<Entry>,
    pub(crate) closed: Vec<Entry>,
}

impl Lists {
    pub(crate) fn from_paths(recent: &[PathBuf], favourites: &[PathBuf], closed: &[PathBuf]) -> Self {
        let wrap = |paths: &[PathBuf]| paths.iter().map(|path| Entry { path: Some(path.clone()) }).collect();
        Self { recent: wrap(recent), favourites: wrap(favourites), closed: wrap(closed) }
    }

    pub(crate) fn paths(entries: &[Entry]) -> Vec<PathBuf> {
        entries.iter().filter_map(|entry| entry.path.clone()).collect()
    }

    /// Returns the native path bytes held, for the aggregate metadata budget.
    pub(super) fn validate(&self) -> io::Result<usize> {
        if self.recent.len() > RECENT_LIMIT || self.closed.len() > CLOSED_LIMIT || self.favourites.len() > FAVOURITE_LIMIT {
            return Err(super::invalid("Recovery file lists exceed their limits"));
        }
        let mut bytes = 0usize;
        for entry in self.recent.iter().chain(&self.favourites).chain(&self.closed) {
            let path = entry.path.as_ref().ok_or_else(|| super::invalid("A recovery list entry has no path"))?;
            let length = path.as_os_str().as_encoded_bytes().len();
            if length > 128 * 1024 {
                return Err(super::invalid("Recovery list path is too long"));
            }
            bytes = bytes.saturating_add(length);
        }
        Ok(bytes)
    }
}
