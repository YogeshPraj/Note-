//! Gateway for service callers (MCP agents, Brain) that save or refresh documents. It applies the same guards as the
//! user's Save (document id, text revision, read-only, encryption key, baseline identity, atomic commit); the
//! disk-identity check and the commit happen on the worker, so a successful return means the save *started*.
use super::{Application, files::SaveDone};
use crate::application::Page;
use gpui_kit::{Context, Window};
use std::{fmt, path::PathBuf};

/// Why a service save was refused before anything was written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AgentSaveError {
    Busy,
    Missing,
    ReadOnly,
    Locked,
    /// The text changed since the caller read it.
    Stale,
    NoPath,
    /// A different destination was named and a file already exists there.
    Exists(PathBuf),
    BadPath(&'static str),
}

impl fmt::Display for AgentSaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("Another file operation is running; try again when it finishes."),
            Self::Missing => f.write_str("The document was closed."),
            Self::ReadOnly => f.write_str("The document is read-only."),
            Self::Locked => f.write_str("The document is encrypted and encryption is locked; the user must unlock it."),
            Self::Stale => f.write_str("The document changed since it was read; read it again before saving."),
            Self::NoPath => f.write_str("The document has no file yet; name a new absolute path."),
            Self::Exists(path) => write!(f, "{} already exists; a service save never replaces another file.", path.display()),
            Self::BadPath(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for AgentSaveError {}

impl Application {
    /// Current text revision of a document, for callers to pass back to [`Self::agent_save`].
    pub(crate) fn agent_revision(&self, id: u64, cx: &Context<Self>) -> Option<u64> {
        match self.document_index(id).and_then(|index| self.pages.get(index)) {
            Some(Page::Document(doc)) => Some(doc.editor.read(cx).model.revision()),
            _ => None,
        }
    }

    /// Start saving a document to its own file, or create-only to `path`. Success means the worker started; a stale
    /// disk file, cancellation or IO failure is reported by the status line and leaves the document dirty. `then` is
    /// called exactly once with the real outcome (committed, cancelled before commit, or failed) once the save has
    /// started, never after a refusal.
    ///
    /// # Errors
    /// [`AgentSaveError`] for every refusal before the worker starts.
    pub(crate) fn agent_save_notify(
        &mut self,
        id: u64,
        revision: Option<u64>,
        path: Option<PathBuf>,
        then: Option<SaveDone>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<PathBuf, AgentSaveError> {
        if self.busy() || self.closing.is_some() {
            return Err(AgentSaveError::Busy);
        }
        let index = self.document_index(id).ok_or(AgentSaveError::Missing)?;
        let Page::Document(doc) = &self.pages[index] else {
            return Err(AgentSaveError::Missing);
        };
        let editor = doc.editor.read(cx);
        if editor.model.is_read_only() {
            return Err(AgentSaveError::ReadOnly);
        }
        if revision.is_some_and(|expected| expected != editor.model.revision()) {
            return Err(AgentSaveError::Stale);
        }
        if doc.meta.protected && !self.documents.keys.unlocked() {
            return Err(AgentSaveError::Locked);
        }
        let own = doc.path.clone();
        let target = path.or_else(|| own.clone()).ok_or(AgentSaveError::NoPath)?;
        let different = own.as_ref() != Some(&target);
        if different {
            check_new_path(&target)?;
        }
        self.write_document_notify(id, target.clone(), different, then, window, cx);
        Ok(target)
    }

    /// A file changed under its open tabs (for example the Brain was encrypted or decrypted). A clean tab reloads from
    /// disk; dirty tabs are left alone and their saves are refused by the baseline check until the user decides.
    /// Returns how many open tabs were affected.
    pub(crate) fn refresh_documents_for(&mut self, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) -> usize {
        let affected: Vec<(u64, bool)> = self
            .pages
            .iter()
            .filter_map(|page| match page {
                Page::Document(doc) if doc.path.as_deref() == Some(path) => Some((doc.id, doc.editor.read(cx).model.is_dirty())),
                _ => None,
            })
            .collect();
        if let Some((id, _)) = affected.iter().find(|(_, dirty)| !dirty) {
            self.start_reload(*id, None, window, cx);
        }
        let dirty = affected.iter().filter(|(_, dirty)| *dirty).count();
        if dirty > 0 {
            self.report(
                format!("{} has unsaved changes and the file changed on disk; saving stays blocked until you reload or keep your version.", path.display()),
                cx,
            );
        }
        affected.len()
    }
}

fn check_new_path(path: &std::path::Path) -> Result<(), AgentSaveError> {
    if !path.is_absolute() {
        return Err(AgentSaveError::BadPath("Use an absolute path."));
    }
    if std::fs::symlink_metadata(path).is_ok() {
        return Err(AgentSaveError::Exists(path.to_path_buf()));
    }
    match path.parent() {
        Some(parent) if parent.is_dir() => Ok(()),
        _ => Err(AgentSaveError::BadPath("The destination folder does not exist.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_paths_must_be_absolute_new_files_in_existing_folders() {
        assert_eq!(check_new_path(std::path::Path::new("relative.txt")), Err(AgentSaveError::BadPath("Use an absolute path.")));
        let existing = std::env::current_exe().unwrap_or_default();
        assert!(matches!(check_new_path(&existing), Err(AgentSaveError::Exists(_))));
        assert!(matches!(check_new_path(&existing.with_file_name("no-such-dir").join("x.txt")), Err(AgentSaveError::BadPath(_))));
    }
}
