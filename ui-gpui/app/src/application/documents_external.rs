//! External-change handling for the active document: a worker compares the file with the document's baseline, then
//! the user chooses Reload / Keep (overwrite on next save) / decide later. Every step is guarded by document id,
//! path, baseline identity and text revision, so a stale answer can never touch a different state.
use super::{Application, Page};
use crate::storage::{self, DiskState};
use gpui_kit::{Context, Window};
use notepp_ui_gpui::contract::dialog::{Buttons, Icon, Message, Reply, Request, Response};
use std::path::PathBuf;

/// What the document looked like when the check started.
#[derive(Clone)]
struct Probe {
    id: u64,
    path: PathBuf,
    baseline: Vec<u8>,
    revision: u64,
    dirty: bool,
}

impl Application {
    /// Check the active document against its file. Call when the window is activated; it does nothing while another
    /// operation, close sequence or external-change prompt is running.
    pub(in crate::application) fn check_external_changes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.closing.is_some() || self.documents.prompting.is_some() {
            return;
        }
        let Some(probe) = self.external_probe(cx) else {
            return;
        };
        let (path, baseline) = (probe.path.clone(), probe.baseline.clone());
        self.run_job(
            "Checking the file on disk...",
            false,
            window,
            cx,
            move |cancel| storage::inspect(&path, Some(&baseline), cancel),
            move |app, state, window, cx| app.external_verdict(probe, state, window, cx),
        );
    }

    fn external_probe(&self, cx: &Context<Self>) -> Option<Probe> {
        let doc = self.document()?;
        let editor = doc.editor.read(cx);
        Some(Probe { id: doc.id, path: doc.path.clone()?, baseline: doc.baseline.clone()?, revision: editor.model.revision(), dirty: editor.model.is_dirty() })
    }

    /// The document must still be the one that was checked: same file, baseline and text.
    fn external_is_current(&self, probe: &Probe, cx: &Context<Self>) -> bool {
        let Some(Page::Document(doc)) = self.document_index(probe.id).and_then(|index| self.pages.get(index)) else {
            return false;
        };
        doc.path.as_ref() == Some(&probe.path) && doc.baseline.as_ref() == Some(&probe.baseline) && doc.editor.read(cx).model.revision() == probe.revision
    }

    fn external_verdict(&mut self, probe: Probe, state: DiskState, window: &mut Window, cx: &mut Context<Self>) {
        if state == DiskState::Unchanged || !self.external_is_current(&probe, cx) {
            return;
        }
        let name = probe.path.file_name().map_or_else(|| probe.path.display().to_string(), |name| name.to_string_lossy().into_owned());
        let (title, text) = match state {
            DiskState::Missing => (
                "File deleted".to_owned(),
                format!("{name} no longer exists on disk.\nYes: keep it in the editor (it becomes unsaved).\nNo: close the tab.\nCancel: decide later."),
            ),
            _ => (
                "File changed on disk".to_owned(),
                format!(
                    "{name} was changed outside Note++.{}\nYes: reload from disk.\nNo: keep my version (the next save overwrites the file).\nCancel: decide later; saving stays blocked.",
                    if probe.dirty { " Your unsaved changes will be lost if you reload." } else { "" }
                ),
            ),
        };
        self.documents.prompting = Some(probe.id);
        let message = Message { title, text, icon: Icon::Warning, buttons: Buttons::YesNoCancel };
        self.present(
            Request::Message(message),
            move |app, result, window, cx| {
                app.documents.prompting = None;
                match result {
                    Ok(Response::Message(reply)) => app.external_choice(probe.clone(), state, reply, window, cx),
                    Ok(_) => {}
                    Err(error) => app.report(error, cx),
                }
            },
            window,
            cx,
        );
    }

    fn external_choice(&mut self, probe: Probe, state: DiskState, reply: Reply, window: &mut Window, cx: &mut Context<Self>) {
        if reply == Reply::Cancel || !self.external_is_current(&probe, cx) {
            return;
        }
        match (state, reply) {
            (DiskState::Missing, Reply::Yes) => self.external_keep_deleted(&probe, window, cx),
            (DiskState::Missing, _) => self.close_documents(vec![probe.id], window, cx),
            (_, Reply::Yes) => self.start_reload(probe.id, None, window, cx),
            _ => self.external_overwrite_next(probe, window, cx),
        }
    }

    /// The file is gone: the editor text is now the only copy. A missing baseline lets the next save recreate the file
    /// but still refuses if some other file appears there first.
    fn external_keep_deleted(&mut self, probe: &Probe, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Page::Document(doc)) = self.document_index(probe.id).and_then(|index| self.pages.get_mut(index)) else {
            return;
        };
        doc.baseline = None;
        let editor = doc.editor.clone();
        editor.update(cx, |editor, cx| {
            editor.model.mark_unsaved();
            editor.changed(window, cx);
        });
        self.recovery.changed = true;
        self.message = "The file was deleted; your text is kept and is unsaved.".into();
        self.sync(cx);
    }

    /// Adopt the file's present bytes as the baseline so the next save replaces exactly that version. The editor text is
    /// untouched and marked unsaved, because it differs from the file.
    fn external_overwrite_next(&mut self, probe: Probe, window: &mut Window, cx: &mut Context<Self>) {
        let path = probe.path.clone();
        self.run_job(
            "Reading the changed file...",
            false,
            window,
            cx,
            move |cancel| storage::current_bytes(&path, cancel),
            move |app, bytes, window, cx| {
                if !app.external_is_current(&probe, cx) {
                    app.report("The document changed while the file was read; nothing was kept.", cx);
                    return;
                }
                if let Some(Page::Document(doc)) = app.document_index(probe.id).and_then(|index| app.pages.get_mut(index)) {
                    doc.baseline = Some(bytes);
                    let editor = doc.editor.clone();
                    editor.update(cx, |editor, cx| {
                        editor.model.mark_unsaved();
                        editor.changed(window, cx);
                    });
                }
                app.recovery.changed = true;
                app.message = "Keeping your version; the next save overwrites the changed file.".into();
                app.sync(cx);
            },
        );
    }
}
