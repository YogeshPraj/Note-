//! Text prepared for a session, with protected buffers encrypted before they can be persisted.

use crate::crypto::{self, Dek};
use crate::error::Error;
use std::collections::BTreeMap;

pub struct SnapshotBuffers {
    texts: BTreeMap<u64, (String, bool)>,
    key: Option<Dek>,
}

impl std::fmt::Debug for SnapshotBuffers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SnapshotBuffers").field("count", &self.texts.len()).finish_non_exhaustive()
    }
}

impl SnapshotBuffers {
    pub fn new(key: Option<Dek>) -> Self {
        Self { texts: BTreeMap::new(), key }
    }

    /// Add a buffer, encrypting protected text before it enters the serializable snapshot.
    ///
    /// # Errors
    /// Reports locked encryption or an encryption failure.
    pub fn insert(&mut self, id: u64, text: String, protected: bool) -> Result<(), Error> {
        let text = if protected { crypto::encrypt_text(&text, self.key.as_ref().ok_or(Error::Locked)?, "")? } else { text };
        self.texts.insert(id, (text, protected));
        Ok(())
    }

    pub(crate) fn contains(&self, id: u64, protected: bool) -> bool {
        self.texts.get(&id).is_some_and(|(_, encrypted)| *encrypted == protected)
    }

    pub(crate) fn take(&mut self, id: u64) -> Option<String> {
        self.texts.remove(&id).map(|(text, _)| text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_buffers_are_encrypted_and_cannot_be_prepared_while_locked() {
        let (_, key, _) = crypto::create_profile("snapshot-test-password").unwrap();
        let mut buffers = SnapshotBuffers::new(Some(key.clone()));
        buffers.insert(7, "unsaved protected document".into(), true).unwrap();
        let stored = buffers.take(7).unwrap();
        assert!(!stored.contains("unsaved protected document"));
        let envelope = crypto::parse_envelope(stored.as_bytes()).unwrap();
        assert_eq!(crypto::decrypt_envelope(&envelope, &key).unwrap(), "unsaved protected document");
        let mut locked = SnapshotBuffers::new(None);
        assert_eq!(locked.insert(7, "secret".into(), true), Err(Error::Locked));
        assert!(locked.take(7).is_none());
    }
}
