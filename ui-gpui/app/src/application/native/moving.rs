//! Open in New Instance / Move to New Instance. A move first commits the document's text to its file, then starts the
//! second instance, then closes the tab; the new instance never loads an older copy than the text that was moved.
use std::path::PathBuf;

use gpui_kit::{Context, Window};

use crate::application::files::SaveEnd;
use crate::application::{Application, Page};
use crate::platform::launch::spawn_new_instance;

/// The tab a file command refers to.
struct Subject {
    path: Option<PathBuf>,
    /// Document id and text revision; `None` for a picture or whiteboard, which has nothing unsaved here.
    document: Option<(u64, u64, bool)>,
    /// A picture or whiteboard with changes that are not on disk yet.
    media_dirty: bool,
}

impl Application {
    /// The file of the current tab (a document, or the saved picture or whiteboard), if it has one.
    pub(super) fn native_active_path(&self, cx: &Context<Self>) -> Option<PathBuf> {
        self.native_subject(cx).and_then(|subject| subject.path)
    }

    fn native_subject(&self, cx: &Context<Self>) -> Option<Subject> {
        match self.pages.get(self.active)? {
            Page::Document(doc) => {
                let model = &doc.editor.read(cx).model;
                Some(Subject { path: doc.path.clone(), document: Some((doc.id, model.revision(), model.is_dirty())), media_dirty: false })
            }
            Page::Media(media) => {
                let media = media.read(cx);
                Some(Subject { path: media.path().map(std::path::Path::to_path_buf), document: None, media_dirty: media.dirty() })
            }
            _ => None,
        }
    }

    pub(super) fn native_new_instance(&mut self, close: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(subject) = self.native_subject(cx) else { return };
        if subject.media_dirty {
            return self.report("Save this picture or whiteboard first: a new instance opens it from disk and would not see the unsaved changes.", cx);
        }
        let Some(path) = subject.path else { return self.report("Save the file first: a new instance opens it from disk.", cx) };
        match subject.document {
            Some((id, revision, true)) if close => self.native_save_then_move(id, revision, window, cx),
            _ => self.native_launch(path, close, window, cx),
        }
    }

    fn native_launch(&mut self, path: PathBuf, close: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = spawn_new_instance(&[path]) {
            return self.report(format!("Cannot start a new instance: {error}"), cx);
        }
        if close {
            self.request_close(self.active, window, cx);
        }
    }

    /// Save the unsaved text, and only when that commit finished and the tab is still the same clean text, move it.
    fn native_save_then_move(&mut self, id: u64, revision: u64, window: &mut Window, cx: &mut Context<Self>) {
        let then: crate::application::files::SaveDone = Box::new(move |app, end, window, cx| match end {
            SaveEnd::Committed { path, current: true } => app.native_move_saved(id, path, window, cx),
            SaveEnd::Committed { .. } => app.report("The text changed while it was being saved; it was not moved. Run Move to New Instance again.", cx),
            SaveEnd::Cancelled => app.report("The save was cancelled; the document was not moved.", cx),
            SaveEnd::Failed(message) => app.report(format!("The document was not moved because it could not be saved: {message}"), cx),
        });
        if let Err(error) = self.agent_save_notify(id, Some(revision), None, Some(then), window, cx) {
            self.report(format!("The document was not moved: {error}"), cx);
        }
    }

    fn native_move_saved(&mut self, id: u64, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.pages.iter().position(|page| matches!(page, Page::Document(doc) if doc.id == id));
        let clean = index.and_then(|index| match &self.pages[index] {
            Page::Document(doc) => Some((index, doc.path.as_deref() == Some(path.as_path()) && !doc.editor.read(cx).model.is_dirty())),
            _ => None,
        });
        match clean {
            Some((index, true)) => {
                self.select(index, window, cx);
                self.native_launch(path, true, window, cx);
            }
            Some(_) => self.report("The document was edited again after saving; it was not moved.", cx),
            None => self.report("The document was closed before it could be moved.", cx),
        }
    }
}
