//! Save-copy, reload/re-decode, conversion, line endings and external-change (conflict) handling.
use super::{Application, Page, documents};
use crate::storage;
use gpui_kit::{Context, Window};
use notepp_core::doc::{Enc, Eol};
use notepp_ui_gpui::contract::dialog::{Buttons, FileRequest, Icon, Message, Reply, Request, Response};
use std::path::PathBuf;

impl Application {
    pub(super) fn save_copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            self.report("There is no document to copy.", cx);
            return;
        };
        let (text, encoding, protected) = (doc.editor.read(cx).model.text(), doc.encoding, doc.meta.protected);
        let protected_key = if protected { self.documents.keys.dek().cloned() } else { None };
        if protected && protected_key.is_none() {
            self.report("Encryption is locked; unlock it to save a protected copy.", cx);
            return;
        }
        let dek = protected_key;
        let mut request = FileRequest::new("Save a Copy As", super::files::filters());
        request.directory = doc.path.as_ref().and_then(|path| path.parent()).map(std::path::Path::to_path_buf);
        request.name = doc.path.as_ref().and_then(|path| path.file_name()).map_or_else(|| "Untitled.txt".into(), |name| name.to_string_lossy().into());
        self.present(
            Request::Save(request),
            move |app, result, window, cx| match result {
                Ok(Response::Saved(Some(selection))) => app.write_copy(selection.path, text.clone(), encoding, dek.clone(), window, cx),
                Ok(Response::Saved(None)) => {}
                other => app.report(format!("Cannot choose a destination for the copy: {other:?}"), cx),
            },
            window,
            cx,
        );
    }

    fn write_copy(&mut self, path: PathBuf, text: String, encoding: Enc, dek: Option<notepp_core::crypto::Dek>, window: &mut Window, cx: &mut Context<Self>) {
        self.run_job(
            "Saving a copy...",
            true,
            window,
            cx,
            move |cancel| match &dek {
                // The picker approved replacing an existing file; the bytes seen now are the guard against a late change.
                Some(dek) => {
                    let expected = match storage::current_bytes(&path, cancel) {
                        Ok(bytes) => Some(bytes),
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                        Err(error) => return Err(error),
                    };
                    storage::save_protected(&path, &text, dek, expected.as_deref(), cancel).map(drop)
                }
                None => storage::save_copy(&path, &text, encoding, true, cancel),
            },
            |app, (), _, cx| {
                app.message = "Copy saved; this document keeps its own file and baseline.".into();
                app.sync(cx);
            },
        );
    }

    /// Reload from disk, optionally reinterpreting the bytes with `forced`. Unsaved edits need explicit approval.
    pub(super) fn reload_document(&mut self, forced: Option<Enc>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            self.report("There is no document to reload.", cx);
            return;
        };
        let (id, dirty, protected) = (doc.id, doc.editor.read(cx).model.is_dirty(), doc.meta.protected);
        if doc.path.is_none() {
            self.report("Only a document backed by a file can be reloaded.", cx);
        } else if protected && forced.is_some() {
            self.report("A protected document is always UTF-8 inside its envelope; it cannot be reinterpreted.", cx);
        } else if dirty {
            self.ask_discard(
                "Reload and discard changes?",
                "Unsaved changes in this document will be replaced by the file on disk.",
                window,
                cx,
                move |app, window, cx| {
                    app.start_reload(id, forced, window, cx);
                },
            );
        } else {
            self.start_reload(id, forced, window, cx);
        }
    }

    pub(super) fn ask_discard(
        &mut self,
        title: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        accepted: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let message = Message { title: title.into(), text: text.into(), icon: Icon::Warning, buttons: Buttons::YesNo { safe_no: true } };
        self.present(
            Request::Message(message),
            move |app, result, window, cx| match result {
                Ok(Response::Message(Reply::Yes)) => accepted(app, window, cx),
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    pub(super) fn start_reload(&mut self, id: u64, forced: Option<Enc>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.document_index(id) else {
            self.report("The document to reload was closed.", cx);
            return;
        };
        let Page::Document(doc) = &self.pages[index] else {
            return;
        };
        let (Some(path), protected) = (doc.path.clone(), doc.meta.protected) else {
            return;
        };
        let dek = self.documents.keys.dek().cloned();
        self.run_job(
            "Reloading from disk...",
            false,
            window,
            cx,
            move |cancel| match (protected, &dek) {
                (true, Some(dek)) => match storage::load_any(&path, Some(dek), cancel)? {
                    storage::Opened::Protected(loaded) | storage::Opened::Plain(loaded) => Ok(loaded),
                    storage::Opened::Locked { .. } => Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Encryption is locked")),
                },
                (true, None) => Err(std::io::Error::new(std::io::ErrorKind::PermissionDenied, "Encryption is locked; unlock it to reload this protected file")),
                (false, _) => storage::reload(&path, forced, cancel),
            },
            move |app, loaded, window, cx| app.adopt_reload(id, loaded, window, cx),
        );
    }

    fn adopt_reload(&mut self, id: u64, loaded: storage::Loaded, window: &mut Window, cx: &mut Context<Self>) {
        let Some(index) = self.document_index(id) else {
            self.report("The reloaded document was closed.", cx);
            return;
        };
        let Page::Document(doc) = &mut self.pages[index] else {
            return;
        };
        doc.encoding = loaded.encoding;
        doc.baseline = Some(loaded.bytes);
        let editor = doc.editor.clone();
        let result = editor.update(cx, |editor, cx| {
            editor.model.set_read_only(false);
            let length = editor.model.len();
            editor.model.replace_exact(0..length, &loaded.text)?;
            editor.model.mark_saved();
            editor.model.set_read_only(loaded.read_only);
            editor.changed(window, cx);
            Ok::<(), std::io::Error>(())
        });
        self.recovery.changed = true;
        match result {
            Ok(()) => self.message = "Document reloaded from disk.".into(),
            Err(error) => self.message = format!("Cannot adopt the reloaded text: {error}"),
        }
        self.sync(cx);
    }

    /// Convert the text to `encoding` (original "Convert to"): refused if any character would be substituted.
    pub(super) fn convert_document(&mut self, encoding: Enc, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            self.report("There is no document to convert.", cx);
            return;
        };
        let (id, text, current) = (doc.id, doc.editor.read(cx).model.text(), doc.encoding);
        if current == encoding {
            self.report(format!("The document is already {}.", encoding.label()), cx);
            return;
        }
        self.run_job(
            "Checking the conversion...",
            false,
            window,
            cx,
            move |_| storage::check_convert(&text, encoding),
            move |app, (), _, cx| {
                let Some(Page::Document(doc)) = app.document_index(id).and_then(|index| app.pages.get_mut(index)) else {
                    return;
                };
                doc.encoding = encoding;
                doc.editor.update(cx, |editor, _| editor.model.mark_unsaved());
                app.recovery.changed = true;
                app.report(format!("Converted to {}; save to write the new encoding.", encoding.label()), cx);
            },
        );
    }

    /// Convert every line ending (undoable text replacement) and remember the choice.
    pub(super) fn set_eol(&mut self, eol: Eol, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            self.report("There is no document to change.", cx);
            return;
        };
        let (id, text) = (doc.id, doc.editor.read(cx).model.text());
        self.run_job(
            "Converting line endings...",
            false,
            window,
            cx,
            move |_| documents::convert_eol(&text, eol),
            move |app, converted, window, cx| {
                let Some(Page::Document(doc)) = app.document_index(id).and_then(|index| app.pages.get_mut(index)) else {
                    return;
                };
                doc.meta.eol = eol.key().into();
                let result = doc.editor.update(cx, |editor, cx| {
                    let length = editor.model.len();
                    if editor.model.text() != converted {
                        editor.model.replace_exact(0..length, &converted)?;
                        editor.changed(window, cx);
                    }
                    Ok::<(), std::io::Error>(())
                });
                app.recovery.changed = true;
                match result {
                    Ok(()) => app.report(format!("Line endings set to {}.", eol.label()), cx),
                    Err(error) => app.report(format!("Cannot convert line endings: {error}"), cx),
                }
            },
        );
    }
}
