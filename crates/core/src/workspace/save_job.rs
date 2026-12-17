//! Save policy and adoption, separated from the potentially slow disk write.

use super::*;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};

/// An immutable, owned save snapshot that can be written on a worker.
#[derive(Debug)]
pub struct PreparedSave {
    path: PathBuf,
    output: Output,
    snapshot: Snapshot,
    tab: u64,
    adopt: bool,
    copy: bool,
    encrypted: bool,
}

/// A completed write either saves the document or exports a separate copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved,
    Exported,
}

#[derive(Debug)]
enum Output {
    Bytes(Vec<u8>),
    Word(String),
    Image(String),
    Unchanged,
    Protected(String, crypto::Dek),
}

/// A prepared ordinary text save.
pub type PreparedTextSave = PreparedSave;

#[derive(Debug)]
enum Snapshot {
    Text(doc::Enc, String),
    Whiteboard(String),
    Image(String, Option<String>),
}

impl PreparedSave {
    /// Atomically write the prepared bytes. This does not mark the live document saved.
    ///
    /// # Errors
    /// The destination cannot be written or replaced.
    pub fn write(&self) -> io::Result<()> {
        self.write_with_cancel(&AtomicBool::new(false))
    }

    /// Convert if needed and atomically write, checking cancellation before replacing the destination.
    /// Cancellation cannot interrupt an atomic write that has already started.
    ///
    /// # Errors
    /// Conversion or writing fails, or cancellation is requested before writing (`Interrupted`).
    pub fn write_with_cancel(&self, cancel: &AtomicBool) -> io::Result<()> {
        let check = || {
            if cancel.load(Ordering::Relaxed) { Err(io::Error::new(io::ErrorKind::Interrupted, "File operation cancelled")) } else { Ok(()) }
        };
        check()?;
        let bytes = match &self.output {
            Output::Unchanged => return Ok(()),
            Output::Bytes(bytes) => std::borrow::Cow::Borrowed(bytes.as_slice()),
            Output::Word(text) => std::borrow::Cow::Owned(crate::docx::from_markdown(text).map_err(io::Error::other)?),
            Output::Image(content) => {
                let bytes = crate::textools::base64_decode(content).map_err(io::Error::other)?;
                let shown = crate::image::prepare::for_page(&bytes).map_err(io::Error::other)?;
                std::borrow::Cow::Owned(crate::image::encode_for(&shown, &self.path).map_err(io::Error::other)?)
            }
            Output::Protected(text, key) => {
                let ext = self.path.extension().and_then(|ext| ext.to_str()).unwrap_or("");
                std::borrow::Cow::Owned(crypto::encrypt_text(text, key, ext).map_err(io::Error::other)?.into_bytes())
            }
        };
        check()?;
        files::atomic_write(&self.path, &bytes)
    }
}

impl<S: Send> Workspace<S> {
    /// Prepare an ordinary, unencrypted text save using the same warnings as synchronous saves.
    /// `Some(path)` is a Save As destination already confirmed by the shell's picker.
    /// Missing destinations, page/protected documents and exports are reported through `ui`.
    pub fn prepare_text_save(&mut self, ui: &dyn Ui, path: Option<PathBuf>) -> Option<PreparedTextSave> {
        let tab = &self.tabs[self.active];
        if tab.kind != TabKind::Text || tab.encrypted || path.as_deref().or(tab.path.as_deref()).is_some_and(crate::docx::is_docx_path) {
            ui.error("This background save supports ordinary, unencrypted text documents only.");
            return None;
        }
        self.prepare_save(ui, path)
    }

    /// Prepare a document save, or a text-to-Word export, after committing live page edits.
    /// Protected text is encrypted on the write worker, never exported as plaintext.
    /// The shell must keep the document stable until completion.
    pub fn prepare_save(&mut self, ui: &dyn Ui, path: Option<PathBuf>) -> Option<PreparedSave> {
        let tab = &self.tabs[self.active];
        if tab.encrypted
            && (tab.kind != TabKind::Text || self.vault.dek.as_ref().is_none_or(|key| self.vault.fingerprint() != Some(key.fingerprint().as_str())))
        {
            ui.error("Unlock encryption before saving this protected document.");
            return None;
        }
        let adopt = path.is_some();
        let Some(path) = path.or_else(|| tab.path.clone()) else {
            ui.error("Choose a destination before preparing a background save.");
            return None;
        };
        let normalized = if tab.kind == TabKind::Image { crate::image::png_path(&path) } else { path.clone() };
        if adopt
            && normalized != path
            && normalized.exists()
            && !ui.ask_yes_no(&format!("{} already exists. Replace it with this picture?", normalized.display()))
        {
            return None;
        }
        let path = normalized;
        let unchanged_image = tab.kind == TabKind::Image && !adopt && !self.is_dirty(self.active) && path.exists();
        if !adopt && !unchanged_image && !self.overwrite_allowed(ui, &path) {
            return None;
        }
        let snapshot = match tab.kind {
            TabKind::Whiteboard => Snapshot::Whiteboard(tab.content.clone()),
            TabKind::Image => Snapshot::Image(tab.content.clone(), tab.image_scene.clone()),
            TabKind::Text => Snapshot::Text(tab.enc, sci::get_text(&self.sci)),
        };
        let (tab, output) = match &snapshot {
            Snapshot::Text(_, text) if tab.encrypted => {
                let key = self.vault.dek.clone()?;
                (tab.id, Output::Protected(text.clone(), key))
            }
            Snapshot::Image(_, _) if unchanged_image => (tab.id, Output::Unchanged),
            Snapshot::Image(content, _) => (tab.id, Output::Image(content.clone())),
            Snapshot::Text(_, text) if crate::docx::is_docx_path(&path) => (tab.id, Output::Word(text.clone())),
            _ => (tab.id, Output::Bytes(self.prepare_write(ui, &path)?)),
        };
        if matches!(output, Output::Word(_)) {
            self.exported = None;
        }
        Some(PreparedSave { path, output, snapshot, tab, adopt, copy: false, encrypted: self.tabs[self.active].encrypted })
    }

    /// Prepare a separate copy using the normal encoding, encryption and image policies.
    /// Completing it never adopts its path or clears the source savepoint.
    pub fn prepare_copy(&mut self, ui: &dyn Ui, path: PathBuf) -> Option<PreparedSave> {
        let mut job = self.prepare_save(ui, Some(path))?;
        job.copy = true;
        job.adopt = false;
        Some(job)
    }

    /// Apply a worker's result. A changed/switched document is never marked saved or renamed.
    /// Keep the job and pass its actual `write` result, including failures.
    pub fn complete_text_save(&mut self, ui: &dyn Ui, job: PreparedTextSave, result: io::Result<()>) -> bool {
        self.complete_save(ui, job, result)
    }

    /// Adopt a background save only if its stable document and exact original contents still match.
    /// Word exports return false, leave the document untouched and set `exported`, like [`Self::save_as_to`].
    /// Pass the actual result of [`PreparedSave::write`], including failures.
    pub fn complete_save(&mut self, ui: &dyn Ui, job: PreparedSave, result: io::Result<()>) -> bool {
        self.complete_write(ui, job, result) == Some(SaveOutcome::Saved)
    }

    /// Complete a background save or export, reporting failures and stale snapshots through `ui`.
    /// An export never adopts the destination or clears the document's modified state.
    pub fn complete_write(&mut self, ui: &dyn Ui, job: PreparedSave, result: io::Result<()>) -> Option<SaveOutcome> {
        if let Err(error) = result {
            ui.error(&format!("Cannot save {}\n\n{error}", job.path.display()));
            return None;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            ui.error("The saved document is no longer open.");
            return None;
        };
        let unchanged = match &job.snapshot {
            Snapshot::Text(enc, text) => tab.kind == TabKind::Text && tab.enc == *enc && sci::get_text(&self.sci) == *text,
            Snapshot::Whiteboard(scene) => tab.kind == TabKind::Whiteboard && tab.content == *scene,
            Snapshot::Image(content, scene) => tab.kind == TabKind::Image && tab.content == *content && tab.image_scene == *scene,
        };
        let same_profile = match &job.output {
            Output::Protected(_, key) => {
                self.vault.fingerprint() == Some(key.fingerprint().as_str())
                    && self.vault.dek.as_ref().is_some_and(|current| current.fingerprint() == key.fingerprint())
            }
            _ => true,
        };
        if tab.id != job.tab || tab.encrypted != job.encrypted || !same_profile || !unchanged {
            ui.error("The document changed during saving. The file contains the earlier snapshot; save again to include the latest changes.");
            return None;
        }
        if job.copy || matches!(job.output, Output::Word(_)) {
            self.exported = Some(job.path);
            return Some(SaveOutcome::Exported);
        }
        if matches!(job.output, Output::Unchanged) {
            return Some(SaveOutcome::Saved);
        }
        self.did_write(&job.path);
        if job.adopt {
            self.adopt_path(job.path);
        }
        Some(SaveOutcome::Saved)
    }
}
