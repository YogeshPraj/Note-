use super::{Application, Page, PathBuf};
use crate::storage;
use gpui_kit::{AppContext as _, Context, Window};
use notepp_core::crypto::Dek;
use std::{
    io::{self, Read as _},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// How a save started with a completion callback ended.
#[derive(Debug)]
pub(crate) enum SaveEnd {
    /// The file was written. `current` is false when newer edits arrived while saving, so the document stays unsaved.
    Committed { path: PathBuf, current: bool },
    /// Cancelled before anything was committed; the file is untouched.
    Cancelled,
    /// Refused or failed; nothing was committed.
    Failed(String),
}

/// Called exactly once with the typed outcome of a save.
pub(crate) type SaveDone = Box<dyn FnOnce(&mut Application, SaveEnd, &mut Window, &mut Context<Application>)>;

/// Read and decode the files off the UI thread, keeping the whole set inside the 8 MiB / 64 MiB budgets.
fn load_documents(paths: Vec<PathBuf>, occupied: usize, dek: Option<&Dek>, cancel: &AtomicBool) -> io::Result<Vec<(PathBuf, storage::Loaded, bool)>> {
    let mut size = occupied;
    paths
        .into_iter()
        .map(|path| {
            let (loaded, protected) = match storage::load_any(&path, dek, cancel)? {
                storage::Opened::Plain(loaded) => (loaded, false),
                storage::Opened::Protected(loaded) => (loaded, true),
                storage::Opened::Locked { fingerprint } => {
                    let message = format!("{} is encrypted (key {fingerprint}). Unlock encryption first.", path.display());
                    return Err(io::Error::new(io::ErrorKind::PermissionDenied, message));
                }
            };
            size = storage::checked_payload_size(size, loaded.text.len(), loaded.bytes.len())?;
            Ok((path, loaded, protected))
        })
        .collect()
}
impl Application {
    pub(in super::super) fn open_paths(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            self.report("A file operation is already in progress.", cx);
            return;
        }
        let paths = paths.into_iter().map(notepp_core::library::plain).collect();
        let Some(paths) = self.unopened(paths, window, cx) else {
            return;
        };
        let occupied = match self.payload_size(cx) {
            Ok(size) => size,
            Err(error) => {
                self.report(error, cx);
                return;
            }
        };
        let dek = self.documents.keys.dek().cloned();
        self.run_job("Opening documents...", false, window, cx, move |cancel| load_documents(paths, occupied, dek.as_ref(), cancel), Self::adopt_opened);
    }

    /// The paths not yet open (deduplicated). When nothing is left the already-open tab is selected, or the problem reported.
    fn unopened(&mut self, paths: Vec<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Option<Vec<PathBuf>> {
        let is_open = |app: &Self, path: &PathBuf| app.pages.iter().position(|page| matches!(page, Page::Document(doc) if doc.path.as_ref() == Some(path)));
        let already_open = paths.iter().rev().find_map(|path| is_open(self, path));
        let mut unique = std::collections::HashSet::new();
        let paths: Vec<_> = paths.into_iter().filter(|path| unique.insert(path.clone())).filter(|path| is_open(self, path).is_none()).collect();
        if !paths.is_empty() {
            return Some(paths);
        }
        match already_open {
            Some(index) => self.select(index, window, cx),
            None => self.report("No documents were selected.", cx),
        }
        None
    }

    fn adopt_opened(&mut self, documents: Vec<(PathBuf, storage::Loaded, bool)>, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.pages.as_slice(), [Page::Document(doc)] if doc.path.is_none() && doc.editor.read(cx).model.is_empty() && !doc.editor.read(cx).model.is_dirty())
        {
            self.pages.clear();
        }
        for (path, loaded, protected) in documents {
            self.documents.lists.note_recent(&path);
            self.new_document(&loaded.text, Some(path), window, cx);
            if let Some(Page::Document(doc)) = self.pages.get_mut(self.active) {
                doc.meta.protected = protected;
                doc.encoding = loaded.encoding;
                doc.baseline = Some(loaded.bytes);
                doc.editor.update(cx, |editor, _| editor.model.set_read_only(loaded.read_only));
            }
        }
        self.message.clear();
        self.sync(cx);
    }
    fn payload_size(&self, cx: &Context<Self>) -> io::Result<usize> {
        self.pages
            .iter()
            .filter_map(|page| match page {
                Page::Document(doc) => Some((doc.editor.read(cx).model.len(), doc.baseline.as_ref().map_or(0, Vec::len))),
                _ => None,
            })
            .try_fold(0, |size, (text, baseline)| storage::checked_payload_size(size, text, baseline))
    }

    pub(super) fn write_document(&mut self, id: u64, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.write_document_guarded(id, path, false, window, cx);
    }

    /// `require_new` makes a different destination a create-only write: an existing file is never replaced.
    pub(in super::super) fn write_document_guarded(&mut self, id: u64, path: PathBuf, require_new: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.write_document_notify(id, path, require_new, None, window, cx);
    }

    /// Like [`Self::write_document_guarded`], and `then` is called exactly once with the typed outcome: after the commit,
    /// or after any refusal, failure or pre-commit cancellation. A committed write is `Committed` even if cancel arrived late.
    pub(in super::super) fn write_document_notify(
        &mut self,
        id: u64,
        path: PathBuf,
        require_new: bool,
        then: Option<SaveDone>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Page::Document(doc)) = self.document_index(id).and_then(|index| self.pages.get(index)) else {
            return self.refuse_save("The document to save was closed.", then, window, cx);
        };
        let text = doc.editor.read(cx).model.text();
        let revision = doc.editor.read(cx).model.revision();
        let encoding = doc.encoding;
        let same_path = doc.path.as_ref() == Some(&path);
        let baseline = doc.baseline.clone();
        let protected = doc.meta.protected;
        let dek = self.documents.keys.dek().cloned();
        if protected && dek.is_none() {
            let message = "This document is encrypted and encryption is locked; unlock it to save. Nothing was written.";
            return self.refuse_save(message, then, window, cx);
        }
        self.run_job_result(
            "Saving document...",
            window,
            cx,
            move |cancel| {
                let expected = if same_path {
                    baseline
                } else if require_new {
                    None
                } else {
                    destination(&path)?
                };
                match (protected, dek) {
                    (true, Some(dek)) => storage::save_protected(&path, &text, &dek, expected.as_deref(), cancel),
                    (true, None) => Err(io::Error::new(io::ErrorKind::PermissionDenied, "Encryption is locked; nothing was written.")),
                    (false, _) => storage::save(&path, &text, encoding, expected.as_deref(), cancel),
                }
                .map(|bytes| (path, bytes))
            },
            move |app, result, cancelled, window, cx| {
                let end = app.save_outcome(id, revision, result, cancelled, window, cx);
                if let Some(then) = then {
                    then(app, end, window, cx);
                }
            },
        );
    }

    fn refuse_save(&mut self, message: &str, then: Option<SaveDone>, window: &mut Window, cx: &mut Context<Self>) {
        self.report(message, cx);
        if let Some(then) = then {
            then(self, SaveEnd::Failed(message.into()), window, cx);
        }
    }

    fn save_outcome(
        &mut self,
        id: u64,
        revision: u64,
        result: io::Result<(PathBuf, Vec<u8>)>,
        cancelled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> SaveEnd {
        match result {
            Ok((path, bytes)) => {
                let end = self.adopt_saved(id, revision, path, bytes, window, cx);
                if cancelled {
                    self.report("Cancellation arrived after the file commit; saving succeeded.", cx);
                }
                end
            }
            Err(error) => {
                self.closing = None;
                self.report(error.to_string(), cx);
                if cancelled || error.kind() == io::ErrorKind::Interrupted { SaveEnd::Cancelled } else { SaveEnd::Failed(error.to_string()) }
            }
        }
    }

    /// Adopt a committed write: new baseline and path, and the document is clean only if no newer edit exists.
    pub(super) fn adopt_saved(&mut self, id: u64, revision: u64, path: PathBuf, bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) -> SaveEnd {
        let Some(index) = self.document_index(id) else {
            self.report("Saved file lost its document owner.", cx);
            return SaveEnd::Committed { path, current: false };
        };
        let mut current = true;
        if let Page::Document(doc) = &mut self.pages[index] {
            current = doc.editor.read(cx).model.revision() == revision;
            self.documents.lists.note_recent(&path);
            doc.path = Some(path.clone());
            doc.baseline = Some(bytes);
            doc.editor.update(cx, |editor, cx| {
                if current {
                    editor.model.mark_saved();
                }
                editor.changed(window, cx);
            });
        }
        self.recovery.changed = true;
        if current {
            self.message = "Document saved.".into();
            self.advance_close(id, window, cx);
            self.sync(cx);
        } else {
            self.closing = None;
            self.report("The saved revision was committed, but newer edits remain unsaved; closing was stopped.", cx);
        }
        SaveEnd::Committed { path, current }
    }

    pub(in super::super) fn run_job<T: Send + 'static>(
        &mut self,
        message: &str,
        accept_committed: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&AtomicBool) -> io::Result<T> + Send + 'static,
        complete: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.run_job_result(message, window, cx, work, move |app, result, cancelled, window, cx| match result {
            Ok(value) if !cancelled || accept_committed => {
                complete(app, value, window, cx);
                if cancelled {
                    app.report("Cancellation arrived after the file commit; saving succeeded.", cx);
                }
            }
            Ok(_) => app.report("Operation cancelled; no document was adopted.", cx),
            Err(error) => {
                app.closing = None;
                app.report(error, cx);
            }
        });
    }

    /// Runs `work` off the UI thread; `complete` always receives the raw result and whether cancel was requested.
    pub(in super::super) fn run_job_result<T: Send + 'static>(
        &mut self,
        message: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl FnOnce(&AtomicBool) -> io::Result<T> + Send + 'static,
        complete: impl FnOnce(&mut Self, io::Result<T>, bool, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        self.message = message.into();
        self.editors_busy(true, cx);
        self.sync(cx);
        let started = self.message.clone();
        let worker_cancel = cancel.clone();
        let work = cx.background_spawn(async move { work(&worker_cancel) });
        self.task = Some(cx.spawn_in(window, async move |entity, cx| {
            let result = work.await;
            if let Err(error) = cx
                .update(|window, cx| {
                    entity.update(cx, |app, cx| {
                        app.cancel = None;
                        app.editors_busy(false, cx);
                        let cancelled = cancel.load(Ordering::Relaxed);
                        if cancelled {
                            app.closing = None;
                        }
                        complete(app, result, cancelled, window, cx);
                        // A job that reports nothing leaves its own message; show the commands as available again either way.
                        if app.message == started && app.cancel.is_none() {
                            app.message.clear();
                        }
                        app.sync(cx);
                    })
                })
                .and_then(std::convert::identity)
            {
                eprintln!("Cannot deliver file operation result: {error}");
            }
        }));
    }

    pub(in super::super) fn editors_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        for page in &self.pages {
            if let Page::Document(doc) = page {
                doc.editor.update(cx, |editor, cx| editor.set_busy(busy, cx));
            }
        }
    }
}

fn destination(path: &std::path::Path) -> io::Result<Option<Vec<u8>>> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(8 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(io::Error::other("The overwrite destination exceeds the 8 MiB file limit."));
    }
    Ok(Some(bytes))
}
