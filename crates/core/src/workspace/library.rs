//! A native Library page has no editor document, writable payload or recovery content.

use super::*;

impl<S: Send> Workspace<S> {
    /// Open the single native Library page, or activate the existing one.
    pub fn open_library(&mut self) -> usize {
        if let Some(i) = self.tabs.iter().position(|tab| tab.kind == TabKind::Library) {
            self.leave_float();
            self.leave_dock();
            self.activate(i);
            return i;
        }
        self.open_page(TabKind::Library, "Personal Library".into(), None, String::new(), false)
    }

    pub fn is_library(&self) -> bool {
        self.tabs.get(self.active).is_some_and(|tab| tab.kind == TabKind::Library)
    }

    pub fn main_is_library(&self) -> bool {
        self.tabs.get(self.main_index()).is_some_and(|tab| tab.kind == TabKind::Library)
    }

    pub(super) fn allow_document_save(&self, ui: &dyn Ui) -> bool {
        if self.is_library() {
            ui.error("The Library is a browser, not a document. Open a note to save it.");
            return false;
        }
        true
    }
}
