//! Recovery payload for an unsaved media tab. The recovery agent stores it; this module only defines and validates it.
use super::{
    io::MediaError,
    protocol::MAX_SCENE,
    state::{Kind, State},
};
use crate::storage::TabMeta;
use notepp_core::{
    crypto::{self, Dek},
    image, textools,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

const MAX_IMAGE_CONTENT: usize = 90 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Recovery {
    pub kind: Kind,
    pub title: String,
    pub path: Option<PathBuf>,
    /// Empty while `sealed` holds the encrypted payload.
    pub content: String,
    pub dirty: bool,
    #[serde(default)]
    pub protected: bool,
    /// An encryption envelope around `content`; protected tabs are never persisted as plain content.
    #[serde(default)]
    pub sealed: Option<String>,
    /// Pin and colour (pure tab metadata; never dirties the file).
    #[serde(default)]
    pub meta: TabMeta,
}

impl Recovery {
    /// Encrypt a protected tab's content before it can be persisted. Plain tabs are untouched.
    ///
    /// # Errors
    /// A protected tab while the key is locked, or an encryption failure; the content is then left as it was and must not be written.
    pub(crate) fn seal(&mut self, key: Option<&Dek>) -> Result<(), MediaError> {
        if !self.protected || self.sealed.is_some() {
            return Ok(());
        }
        let key = key.ok_or(MediaError::Locked)?;
        let envelope = crypto::encrypt_text(&self.content, key, "media").map_err(MediaError::Core)?;
        self.sealed = Some(envelope);
        self.content.clear();
        Ok(())
    }

    /// Decrypt a sealed payload in place. A failure leaves the payload sealed so it can be kept and retried.
    ///
    /// # Errors
    /// Not an envelope, a different encryption profile, or a decryption failure.
    pub(crate) fn unseal(&mut self, key: &Dek) -> Result<(), MediaError> {
        let Some(sealed) = &self.sealed else { return Ok(()) };
        let envelope = crypto::parse_envelope(sealed.as_bytes()).ok_or(MediaError::Unsupported("The recovered protected tab is not an encrypted envelope."))?;
        if envelope.profile != key.fingerprint() {
            return Err(MediaError::Unsupported("The recovered protected tab belongs to a different encryption profile."));
        }
        self.content = crypto::decrypt_envelope(&envelope, key).map_err(MediaError::Core)?;
        self.sealed = None;
        Ok(())
    }

    /// Refuse payloads that could not have come from a tab: oversized, not base64 pictures, or not JSON scenes.
    pub(crate) fn validate(&self) -> Result<(), MediaError> {
        if self.title.is_empty() || self.title.len() > 256 {
            return Err(MediaError::Unsupported("The recovered tab has an invalid title."));
        }
        if self.sealed.is_some() {
            return if self.protected && self.content.is_empty() {
                Ok(())
            } else {
                Err(MediaError::Unsupported("The recovered protected tab is inconsistent."))
            };
        }
        match self.kind {
            Kind::Image => {
                let head: String = self.content.chars().take(16).collect();
                let known = textools::base64_decode(&head).ok().and_then(|bytes| image::sniff_mime(&bytes)).is_some();
                if self.content.len() > MAX_IMAGE_CONTENT || !known {
                    return Err(MediaError::Unsupported("The recovered picture is not a supported image."));
                }
            }
            Kind::Whiteboard => {
                if self.content.len() > MAX_SCENE || serde_json::from_str::<serde_json::Value>(&self.content).is_err() {
                    return Err(MediaError::Unsupported("The recovered whiteboard is not a valid scene."));
                }
            }
        }
        Ok(())
    }

    pub(crate) fn into_state(self) -> State {
        State::new(self.kind, self.content, self.dirty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(content: &str) -> Recovery {
        Recovery {
            kind: Kind::Whiteboard,
            title: "whiteboard-1".into(),
            path: None,
            content: content.into(),
            dirty: true,
            protected: false,
            sealed: None,
            meta: TabMeta::default(),
        }
    }

    #[test]
    fn protected_payloads_are_sealed_never_plain_and_restore_with_the_right_key() {
        let (_, key, _) = crypto::create_profile("correct horse battery").unwrap();
        let (_, other, _) = crypto::create_profile("a different password!!").unwrap();
        let mut tab = Recovery { protected: true, ..board("{\"elements\":[]}") };
        assert!(matches!(tab.seal(None), Err(MediaError::Locked)) && tab.content.contains("elements"));
        tab.seal(Some(&key)).unwrap();
        assert!(tab.content.is_empty() && tab.validate().is_ok());
        assert!(!serde_json::to_string(&tab).unwrap().contains("elements"));
        assert!(tab.unseal(&other).is_err() && tab.sealed.is_some());
        tab.unseal(&key).unwrap();
        assert_eq!(tab.content, "{\"elements\":[]}");
    }

    #[test]
    fn recovery_rejects_invalid_scenes_pictures_and_titles() {
        assert!(board("{\"elements\":[]}").validate().is_ok());
        assert!(board("not json").validate().is_err());
        assert!(Recovery { title: String::new(), ..board("{}") }.validate().is_err());
        let picture = Recovery { kind: Kind::Image, content: textools::base64_encode(b"not a picture at all"), ..board("") };
        assert!(picture.validate().is_err());
        let png = Recovery { kind: Kind::Image, content: textools::base64_encode(&[0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 0]), ..board("") };
        assert!(png.validate().is_ok());
    }
}
