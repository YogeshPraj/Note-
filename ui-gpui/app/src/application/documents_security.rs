//! Protected-document commands: mark/unmark encryption, lock, and unsealing documents restored while locked.
use super::{Application, Page, documents::Action, documents_forms::Then, documents_identity::Identities};
use crate::storage;
use gpui_kit::{Context, Window};
use std::io;

impl Application {
    pub(super) fn protection_command(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Encrypt => self.set_protected(true, window, cx),
            Action::Decrypt => self.set_protected(false, window, cx),
            Action::ToggleEncryption => {
                let protected = match self.active_media() {
                    Some(media) => media.read(cx).protected(),
                    None => self.document().is_some_and(|doc| doc.meta.protected),
                };
                self.set_protected(!protected, window, cx);
            }
            Action::LockEncryption => self.lock_encryption(cx),
            Action::EncryptionSettings => self.encryption_dialog(window, cx),
            _ => {}
        }
    }

    /// Mark the active document so its next save is encrypted (or plain). Encrypting asks for setup or unlock first,
    /// then for confirmation; decrypting asks for confirmation.
    pub(super) fn set_protected(&mut self, protected: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.active_media().is_some() {
            return self.set_media_protection(protected, window, cx);
        }
        let Some(doc) = self.document() else {
            return self.report("Open a document first.", cx);
        };
        if doc.meta.protected == protected {
            return self.report(if protected { "This file is already encrypted." } else { "This file is not encrypted." }, cx);
        }
        let name = doc.path.as_ref().and_then(|path| path.file_name()).map_or_else(|| "this document".to_owned(), |name| name.to_string_lossy().into_owned());
        let id = doc.id;
        if protected {
            if !self.encryption_ready(cx) {
                return;
            }
            if !self.documents.keys.has_profile() {
                return self.setup_form("", window, cx);
            }
            if !self.documents.keys.unlocked() {
                return self.unlock_form(Then::Encrypt, "", window, cx);
            }
        }
        let text = if protected {
            format!("Encrypt \"{name}\" with your Note++ encryption profile?\n\nIt is saved encrypted the next time you save.")
        } else {
            format!("Remove the encryption from \"{name}\"?\n\nThe next save writes it as plain, readable text.")
        };
        self.ask_discard(if protected { "Encrypt this file" } else { "Decrypt this file" }, &text, window, cx, move |app, _, cx| {
            app.apply_protection(id, protected, cx);
        });
    }

    fn apply_protection(&mut self, id: u64, protected: bool, cx: &mut Context<Self>) {
        if protected && !self.documents.keys.unlocked() {
            return self.report("Encryption was locked in the meantime; nothing changed.", cx);
        }
        let Some(Page::Document(doc)) = self.document_index(id).and_then(|index| self.pages.get_mut(index)) else {
            return self.report("The document was closed; nothing changed.", cx);
        };
        doc.meta.protected = protected;
        doc.editor.update(cx, |editor, _| editor.model.mark_unsaved());
        self.recovery.changed = true;
        self.report(if protected { "The next save encrypts this document." } else { "The next save writes this document as plain text." }, cx);
        self.sync(cx);
    }

    pub(super) fn lock_encryption(&mut self, cx: &mut Context<Self>) {
        let dirty: Vec<String> = self
            .pages
            .iter()
            .filter_map(|page| if let Page::Document(doc) = page { Some(doc) } else { None })
            .filter(|doc| doc.meta.protected && doc.editor.read(cx).model.is_dirty())
            .map(|doc| doc.path.as_ref().map_or_else(|| "Untitled".to_owned(), |path| path.display().to_string()))
            .collect();
        let mut dirty = dirty;
        dirty.extend(
            self.media_pages().iter().map(|media| media.read(cx)).filter(|media| media.protected() && media.dirty()).map(|media| media.title().to_owned()),
        );
        match self.documents.keys.lock(dirty) {
            Ok(()) => self.report("Encryption locked. Protected documents stay sealed until you unlock.", cx),
            Err(error) => self.report(error, cx),
        }
    }

    /// Unseal documents restored while locked into tabs. Failures stay sealed for a later retry.
    pub(super) fn restore_locked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.documents.keys.unlocked() {
            self.retry_locked_media(window, cx);
        }
        let (Some(dek), false) = (self.documents.keys.dek().cloned(), self.documents.locked.is_empty()) else {
            return;
        };
        let sealed = self.documents.locked.clone();
        let count = sealed.len();
        self.spawn_job(
            move || sealed.into_iter().map(|mut document| storage::unseal(&mut document, &dek).map(|()| document)).collect::<Vec<io::Result<_>>>(),
            move |app, results, window, cx| app.adopt_unsealed(count, results, window, cx),
            window,
            cx,
        );
    }

    fn adopt_unsealed(&mut self, count: usize, results: Vec<io::Result<storage::Document>>, window: &mut Window, cx: &mut Context<Self>) {
        if self.documents.locked.len() != count {
            return self.report("The sealed documents changed while unlocking; unlock again to restore them.", cx);
        }
        let mut ids = self.open_identities(self.documents.locked.iter().map(|document| document.identity), cx);
        let (mut kept, mut failed) = (Vec::new(), 0_usize);
        for (sealed, result) in std::mem::take(&mut self.documents.locked).into_iter().zip(results) {
            match result {
                Ok(document) => self.adopt_document(document, &mut ids, window, cx),
                Err(error) => {
                    failed += 1;
                    eprintln!("A sealed document stays locked: {error}");
                    kept.push(sealed);
                }
            }
        }
        self.documents.locked = kept;
        self.next_id = ids.ceiling().max(self.next_id);
        self.recovery.changed = true;
        if failed == 0 {
            self.report("Protected documents restored.", cx);
        } else {
            self.report(format!("{failed} protected document(s) could not be decrypted with this key and stay sealed."), cx);
        }
    }

    fn adopt_document(&mut self, document: storage::Document, ids: &mut Identities, window: &mut Window, cx: &mut Context<Self>) {
        let Some(next) = ids.claim(document.identity) else {
            return self.report("Tab identity exhausted.", cx);
        };
        self.next_id = next;
        self.new_document(&document.text, document.path, window, cx);
        if let Some(Page::Document(doc)) = self.pages.get_mut(self.active) {
            doc.encoding = notepp_core::doc::Enc::from_key(&document.encoding);
            doc.baseline = document.baseline;
            doc.meta = document.meta;
            if document.dirty {
                doc.editor.update(cx, |editor, _| editor.model.mark_unsaved());
            }
        }
    }
}
