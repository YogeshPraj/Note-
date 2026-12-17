//! Worker-authenticated reopening of protected documents parked during startup.

use super::*;
use crate::error::Error;

/// A parked recovery entry authenticated without touching the live workspace.
pub struct PreparedProtectedRecovery {
    source: SessionTab,
    text: String,
    fingerprint: String,
    dirty: bool,
    disk: Option<Stamp>,
}

impl std::fmt::Debug for PreparedProtectedRecovery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PreparedProtectedRecovery").field("fingerprint", &self.fingerprint).finish_non_exhaustive()
    }
}

fn decrypt(bytes: &[u8], key: &crypto::Dek) -> Result<String, Error> {
    let envelope = crypto::parse_envelope(bytes).ok_or_else(|| Error::InvalidRequest("The protected recovery entry is malformed.".into()))?;
    if envelope.profile != key.fingerprint() {
        return Err(Error::Decryption);
    }
    crypto::decrypt_envelope(&envelope, key)
}

impl PreparedProtectedRecovery {
    /// Read/decrypt disk and saved recovery content on a worker.
    ///
    /// # Errors
    /// Authentication fails, the profile differs, or neither saved content nor a readable disk copy exists.
    pub fn from_tab(source: SessionTab, key: &crypto::Dek) -> Result<Self, Error> {
        let saved = source.text.as_deref().map(|text| decrypt(text.as_bytes(), key)).transpose()?;
        let stamp = source.path.as_deref().and_then(|path| stamp_of(Path::new(path)));
        let disk = source
            .path
            .as_ref()
            .map(std::fs::read)
            .transpose()
            .map_err(|error| Error::Io(error.to_string()))
            .and_then(|bytes| bytes.map(|bytes| decrypt(&bytes, key)).transpose());
        let disk = match (disk, saved.is_some()) {
            (Ok(disk), _) => disk,
            (Err(error), false) => return Err(error),
            (Err(_), true) => None,
        };
        let (text, dirty) = match (saved, disk) {
            (Some(saved), disk) => {
                let dirty = disk.as_ref() != Some(&saved);
                (saved, dirty)
            }
            (None, Some(disk)) => (disk, false),
            (None, None) => return Err(Error::InvalidRequest("No protected recovery text or readable file was found.".into())),
        };
        Ok(Self { source, text, fingerprint: key.fingerprint(), dirty, disk: stamp })
    }
}

impl<S: Send> Workspace<S> {
    pub fn has_parked_protected(&self) -> bool {
        !self.parked.is_empty()
    }

    /// Ciphertext-only copies of documents left closed when startup unlocking was declined.
    pub fn parked_protected(&self) -> Vec<SessionTab> {
        self.parked.clone()
    }

    /// Reopen authenticated recovery content without discarding live documents.
    ///
    /// # Errors
    /// The profile was locked/replaced, the parked entry changed, or its path is already open.
    pub fn restore_prepared_protected(&mut self, prepared: PreparedProtectedRecovery) -> Result<(), Error> {
        if self.vault.fingerprint() != Some(prepared.fingerprint.as_str())
            || self.vault.dek.as_ref().is_none_or(|key| key.fingerprint() != prepared.fingerprint)
        {
            return Err(Error::Locked);
        }
        let index =
            self.parked.iter().position(|tab| *tab == prepared.source).ok_or_else(|| Error::InvalidRequest("The protected recovery entry changed.".into()))?;
        let source = &prepared.source;
        let path = source.path.as_ref().map(PathBuf::from);
        if path.as_ref().is_some_and(|path| self.tabs.iter().any(|tab| tab.path.as_deref() == Some(path.as_path()))) {
            return Err(Error::InvalidRequest("The protected recovery file is already open; its parked copy was retained.".into()));
        }
        let language = path.as_deref().map_or_else(|| source.lang.as_deref().map_or("null", lang::lexer_of_label), lang_for);
        let eol = doc::decode(prepared.text.as_bytes()).2;
        self.open_doc(source.title.clone(), path, &prepared.text, Enc::Utf8, eol, language);
        let tab = &mut self.tabs[self.active];
        tab.encrypted = true;
        tab.forced_dirty = prepared.dirty;
        tab.disk = prepared.disk;
        tab.pinned = source.pinned;
        tab.favourite = source.favourite;
        tab.color = source.color;
        tab.caret = source.caret;
        tab.top = source.top;
        self.parked.remove(index);
        self.apply_view();
        drop(prepared);
        Ok(())
    }
}
