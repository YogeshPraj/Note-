//! Release the workspace's document references while every editor view is still alive.

use super::*;

impl<S: Send> Workspace<S> {
    /// Freeze native editing during the close decision, including already-queued character messages.
    pub fn freeze_editing(&self) -> Vec<(u64, bool)> {
        self.tabs
            .iter()
            .filter(|tab| tab.kind == TabKind::Text)
            .map(|tab| {
                let readonly = self.with_doc(tab.doc, |view| {
                    let readonly = view.send(sci::SCI_GETREADONLY, 0, 0) != 0;
                    view.send(sci::SCI_SETREADONLY, 1, 0);
                    readonly
                });
                (tab.id, readonly)
            })
            .collect()
    }

    /// Restore the previous protection of surviving tabs after a cancelled close or tray hand-off.
    pub fn thaw_editing(&self, previous: &[(u64, bool)]) {
        for &(id, readonly) in previous {
            if let Some(tab) = self.tabs.iter().find(|tab| tab.id == id) {
                self.with_doc(tab.doc, |view| view.send(sci::SCI_SETREADONLY, usize::from(readonly), 0));
            }
        }
    }

    /// End editor ownership exactly once. No workspace operation may follow except dropping it.
    pub fn release_documents(&mut self) {
        if self.tabs.is_empty() {
            return;
        }
        self.leave_float();
        self.leave_dock();
        self.release_float_views();
        if let Some(second) = self.second.take() {
            second.view.send(sci::SCI_SETDOCPOINTER, 0, second.idle);
            second.view.send(sci::SCI_RELEASEDOCUMENT, 0, second.idle);
        }
        if let Some((probe, idle)) = self.probe.take() {
            probe.send(sci::SCI_SETDOCPOINTER, 0, idle);
            probe.send(sci::SCI_RELEASEDOCUMENT, 0, idle);
        }
        for tab in self.tabs.drain(..) {
            if tab.kind == TabKind::Text {
                self.sci.send(sci::SCI_RELEASEDOCUMENT, 0, tab.doc);
            }
        }
        self.mini = None;
        self.dock = None;
        self.vault.lock();
    }
}
