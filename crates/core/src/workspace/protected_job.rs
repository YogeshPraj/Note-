//! Authenticated protected-file decoding, kept off the UI thread by native shells.

use super::*;
use crate::error::Error;

/// A protected document whose authentication and decompression completed on a worker.
pub struct PreparedProtectedOpen {
    path: PathBuf,
    text: String,
    fingerprint: String,
    disk: Option<Stamp>,
}

impl std::fmt::Debug for PreparedProtectedOpen {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedProtectedOpen").field("path", &self.path).finish_non_exhaustive()
    }
}

impl PreparedProtectedOpen {
    /// Authenticate and decode encrypted bytes without accessing the live workspace.
    ///
    /// # Errors
    /// Invalid envelopes, another profile's key, or authentication/decompression failure.
    pub fn from_bytes(path: PathBuf, bytes: &[u8], dek: &crypto::Dek) -> Result<Self, Error> {
        let env = crypto::parse_envelope(bytes).ok_or_else(|| Error::InvalidRequest("Not a protected Note++ file.".into()))?;
        if env.profile != dek.fingerprint() {
            return Err(Error::Decryption);
        }
        let text = crypto::decrypt_envelope(&env, dek)?;
        Ok(Self { path, text, fingerprint: env.profile, disk: None })
    }

    /// Retain the stamp captured with the original read, never a later UI-time stamp.
    /// `None` deliberately requires overwrite confirmation before replacing an existing file.
    #[must_use]
    pub fn with_disk_stamp(mut self, stamp: Option<Stamp>) -> Self {
        self.disk = stamp;
        self
    }
}

impl<S: Send> Workspace<S> {
    /// Open worker-authenticated text only while its original profile is still unlocked.
    ///
    /// # Errors
    /// The profile was locked or replaced after the worker started.
    pub fn open_prepared_protected(&mut self, prepared: PreparedProtectedOpen) -> Result<(), Error> {
        self.check_protected_profile(&prepared)?;
        let path = &prepared.path;
        if let Some(index) = self.tabs.iter().position(|tab| tab.path.as_deref().is_some_and(|opened| same_path(opened, path))) {
            self.activate(index);
            return Ok(());
        }
        let replace_pristine =
            self.tabs.len() == 1 && self.tabs[0].kind == TabKind::Text && self.tabs[0].path.is_none() && !self.is_dirty(0) && sci::length(&self.sci) == 0;
        let (_, _, eol) = doc::decode(prepared.text.as_bytes());
        self.open_doc(file_title(path), Some(path.clone()), &prepared.text, Enc::Utf8, eol, lang_for(path));
        self.tabs[self.active].encrypted = true;
        self.tabs[self.active].disk = prepared.disk;
        self.note_recent(path);
        if replace_pristine {
            let old = self.tabs.remove(0);
            self.active -= 1;
            self.send(sci::SCI_RELEASEDOCUMENT, 0, old.doc);
        }
        drop(prepared);
        Ok(())
    }

    /// Apply authenticated reloaded text after the shell has confirmed discarding dirty edits
    /// and revalidated the source revision. Selection, scrolling and read-only state are retained.
    ///
    /// # Errors
    /// The original tab/path is no longer active, or its profile was locked/replaced.
    pub fn reload_prepared_protected(&mut self, prepared: PreparedProtectedOpen, target: u64) -> Result<(), Error> {
        self.check_protected_profile(&prepared)?;
        let tab = &self.tabs[self.active];
        if tab.id != target || tab.kind != TabKind::Text || tab.path.as_deref() != Some(prepared.path.as_path()) {
            return Err(Error::InvalidRequest("The document selected for reloading changed.".into()));
        }
        let (caret, top, read_only) = (tab.caret, self.top_doc_line(), self.is_read_only());
        let (_, _, eol) = doc::decode(prepared.text.as_bytes());
        self.set_read_only(false);
        self.send(sci::SCI_SETEOLMODE, eol.sci_mode(), 0);
        sci::set_text(&self.sci, &prepared.text);
        self.send(sci::SCI_SETSAVEPOINT, 0, 0);
        self.send(sci::SCI_EMPTYUNDOBUFFER, 0, 0);
        self.set_read_only(read_only);
        let tab = &mut self.tabs[self.active];
        tab.encrypted = true;
        tab.enc = Enc::Utf8;
        tab.eol = eol;
        tab.disk = prepared.disk;
        tab.dirty = false;
        tab.forced_dirty = false;
        self.send(sci::SCI_GOTOPOS, caret.min(crate::num::to_usize(sci::length(&self.sci).max(0))), 0);
        self.set_top_doc_line(top);
        drop(prepared);
        Ok(())
    }

    fn check_protected_profile(&self, prepared: &PreparedProtectedOpen) -> Result<(), Error> {
        if self.vault.dek.as_ref().is_some_and(|key| key.fingerprint() == prepared.fingerprint)
            && self.vault.fingerprint() == Some(prepared.fingerprint.as_str())
        {
            Ok(())
        } else {
            Err(Error::Locked)
        }
    }
}
