//! "Move to Recycle Bin" for the active file: explicit confirmation (naming unsaved edits), a worker call, and only
//! after the shell reports success the tab closes and the path leaves the recent/favourite/closed lists. Until then
//! the tab and its crash-recovery copy stay untouched; a failure leaves everything as it was.
use super::{Application, Page};
use crate::platform::native;
use gpui_kit::{Context, Window};
use notepp_ui_gpui::contract::dialog::{Buttons, Icon, Message, Reply, Request, Response};
use std::{io, path::PathBuf};

impl Application {
    pub(super) fn recycle_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.closing.is_some() {
            self.report("Finish or cancel the current operation before deleting a file.", cx);
            return;
        }
        let Some(doc) = self.document() else {
            self.report("There is no document to delete.", cx);
            return;
        };
        let Some(path) = doc.path.clone() else {
            self.report("Only a document backed by a file can be moved to the Recycle Bin.", cx);
            return;
        };
        let editor = doc.editor.read(cx);
        let (id, revision, dirty) = (doc.id, editor.model.revision(), editor.model.is_dirty());
        let warning = if dirty { "\nThis document has unsaved changes; they will be discarded." } else { "" };
        let text = format!("Move {} to the Recycle Bin and close its tab?{warning}", path.display());
        let message = Message { title: "Delete file".into(), text, icon: Icon::Warning, buttons: Buttons::YesNo { safe_no: true } };
        self.present(
            Request::Message(message),
            move |app, result, window, cx| match result {
                Ok(Response::Message(Reply::Yes)) => app.start_recycle(id, revision, path.clone(), window, cx),
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    /// The answer applies only if the same tab still shows the same file and text that were confirmed.
    fn start_recycle(&mut self, id: u64, revision: u64, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let bound = matches!(
            self.document_index(id).and_then(|index| self.pages.get(index)),
            Some(Page::Document(doc)) if doc.path.as_ref() == Some(&path) && doc.editor.read(cx).model.revision() == revision
        );
        if !bound {
            self.report("The document changed while confirming; nothing was deleted.", cx);
            return;
        }
        let target = path.clone();
        self.run_job(
            "Moving the file to the Recycle Bin...",
            true,
            window,
            cx,
            move |_| native::recycle(&target).map_err(|error| io::Error::other(error.to_string())),
            move |app, (), window, cx| app.finish_recycle(id, &path, window, cx),
        );
    }

    fn finish_recycle(&mut self, id: u64, path: &std::path::Path, window: &mut Window, cx: &mut Context<Self>) {
        let lists = &mut self.documents.lists;
        lists.recent.retain(|known| known != path);
        lists.favourites.retain(|known| known != path);
        lists.closed.retain(|known| known != path);
        if let Some(index) = self.document_index(id) {
            self.pages.remove(index);
            self.active = self.active.min(self.pages.len().saturating_sub(1));
        }
        self.recovery.changed = true;
        if self.pages.is_empty() {
            self.new_document("", None, window, cx);
        }
        self.message = format!("{} was moved to the Recycle Bin.", path.display());
        self.sync(cx);
    }
}
