//! Snapshot access for local open-tab search; Scintilla stays on the UI thread.

use super::*;
use crate::tab_search::Document;

impl<S: Send> Workspace<S> {
    /// Names and paths in tab order; text is gathered separately so the UI can yield between documents.
    pub fn tab_search_documents(&self) -> Vec<Document> {
        self.tabs
            .iter()
            .enumerate()
            .map(|(i, tab)| Document {
                id: tab.id,
                title: if self.is_dirty(i) { format!("*{}", tab.title) } else { tab.title.clone() },
                path: tab.path.as_ref().map_or_default(|p| p.display().to_string()),
                text: String::new(),
            })
            .collect()
    }

    /// Current unsaved text, never a disk read; pictures and whiteboards have no searchable text.
    pub fn tab_search_text(&self, id: u64) -> Option<String> {
        let tab = self.tabs.iter().find(|t| t.id == id && t.kind == TabKind::Text)?;
        Some(self.with_doc(tab.doc, sci::get_text))
    }

    /// Copy at most `limit` bytes without changing selection or scroll.
    pub fn tab_search_chunk(&self, id: u64, offset: usize, limit: usize) -> Option<(Vec<u8>, usize)> {
        let tab = self.tabs.iter().find(|t| t.id == id && t.kind == TabKind::Text)?;
        Some(self.with_doc(tab.doc, |s| sci::text_chunk(s, offset, limit)))
    }
}
