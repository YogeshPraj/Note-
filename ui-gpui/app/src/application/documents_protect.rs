//! In-memory encryption keys for protected documents. Keys, passwords and recovery keys are never persisted or logged.
use crate::storage;
#[cfg(test)]
use notepp_core::crypto;
use notepp_core::crypto::{Dek, Profile};
use std::{fmt, io, path::Path};

/// A password or recovery key. Redacted in `Debug` and cleared on drop (best effort: no unsafe memory wiping).
#[derive(Default)]
pub(super) struct Secret(String);

impl Secret {
    pub(super) fn new(text: impl Into<String>) -> Self {
        Self(text.into())
    }

    pub(super) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.clear();
    }
}

#[derive(Debug)]
pub(super) enum ProtectError {
    /// No encryption profile exists yet; create one first.
    #[cfg(test)]
    NoProfile,
    AlreadySetUp,
    #[cfg(test)]
    EmptyPassword,
    /// Locking is refused while these protected documents hold unsaved changes.
    Unsaved(Vec<String>),
    Crypto(String),
    Storage(io::Error),
}

impl fmt::Display for ProtectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            #[cfg(test)]
            Self::NoProfile => f.write_str("Encryption is not set up yet."),
            Self::AlreadySetUp => f.write_str("An encryption profile already exists; unlock it instead."),
            #[cfg(test)]
            Self::EmptyPassword => f.write_str("Enter a password."),
            Self::Unsaved(names) => write!(f, "Save or discard changes in {} before locking encryption.", names.join(", ")),
            Self::Crypto(message) => f.write_str(message),
            Self::Storage(error) => write!(f, "Cannot access the encryption profile: {error}"),
        }
    }
}

impl std::error::Error for ProtectError {}

impl From<notepp_core::error::Error> for ProtectError {
    fn from(error: notepp_core::error::Error) -> Self {
        Self::Crypto(error.to_string())
    }
}

impl From<io::Error> for ProtectError {
    fn from(error: io::Error) -> Self {
        Self::Storage(error)
    }
}

/// The wrapped-key profile plus the data key while unlocked. `Dek` zeroizes itself when dropped.
#[derive(Default)]
pub(crate) struct Keys {
    profile: Option<Profile>,
    dek: Option<Dek>,
    /// A profile file exists but cannot be read; it is never replaced silently.
    damaged: Option<String>,
    /// The startup worker has read the profile; before that nothing may create or replace one.
    loaded: bool,
}

impl fmt::Debug for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Keys")
            .field("profile", &self.profile.as_ref().map(Profile::fingerprint_display))
            .field("unlocked", &self.dek.is_some())
            .finish_non_exhaustive()
    }
}

impl Keys {
    /// Read the profile from the isolated app profile directory. A damaged profile is remembered (see `damage`)
    /// and blocks creating a replacement.
    pub(super) fn load(dir: &Path) -> Self {
        match storage::load_key_profile(dir) {
            Ok(profile) => Self { profile, dek: None, damaged: None, loaded: true },
            Err(error) => Self { profile: None, dek: None, damaged: Some(error.to_string()), loaded: true },
        }
    }

    pub(super) fn damage(&self) -> Option<&str> {
        self.damaged.as_deref()
    }

    pub(super) fn profile(&self) -> Option<&Profile> {
        self.profile.as_ref()
    }

    /// Adopt a key unlocked off the UI thread.
    pub(super) fn adopt_unlocked(&mut self, dek: Dek) {
        self.dek = Some(dek);
    }

    /// Adopt and persist a profile created off the UI thread.
    pub(super) fn adopt_new(&mut self, dir: &Path, profile: Profile, dek: Dek) -> Result<(), ProtectError> {
        self.check_can_create()?;
        storage::save_key_profile(dir, &profile)?;
        self.profile = Some(profile);
        self.dek = Some(dek);
        Ok(())
    }

    pub(super) fn loaded(&self) -> bool {
        self.loaded
    }

    fn check_can_create(&self) -> Result<(), ProtectError> {
        if !self.loaded {
            return Err(ProtectError::Crypto("The encryption profile is still loading.".into()));
        }
        if let Some(message) = &self.damaged {
            return Err(ProtectError::Crypto(format!("The encryption profile is damaged and was not replaced: {message}")));
        }
        if self.profile.is_some() { Err(ProtectError::AlreadySetUp) } else { Ok(()) }
    }

    pub(super) fn has_profile(&self) -> bool {
        self.profile.is_some()
    }

    /// Persist a changed profile (new password or recovery key) while keeping the unlocked key.
    pub(super) fn adopt_profile(&mut self, dir: &Path, profile: Profile) -> Result<(), ProtectError> {
        storage::save_key_profile(dir, &profile)?;
        self.profile = Some(profile);
        Ok(())
    }

    /// Replace an existing profile after the user confirmed; the new key is unlocked.
    pub(super) fn adopt_replacement(&mut self, dir: &Path, profile: Profile, dek: Dek) -> Result<(), ProtectError> {
        if !self.loaded || self.damaged.is_some() {
            return Err(ProtectError::Crypto("The current encryption profile is not readable; it was not replaced.".into()));
        }
        storage::save_key_profile(dir, &profile)?;
        self.profile = Some(profile);
        self.dek = Some(dek);
        Ok(())
    }

    /// Replace the profile with an imported one; the old key is forgotten.
    pub(super) fn adopt_imported(&mut self, dir: &Path, profile: Profile) -> Result<(), ProtectError> {
        if !self.loaded || self.damaged.is_some() {
            return Err(ProtectError::Crypto("The current encryption profile is not readable; it was not replaced.".into()));
        }
        storage::save_key_profile(dir, &profile)?;
        self.profile = Some(profile);
        self.dek = None;
        Ok(())
    }

    pub(super) fn unlocked(&self) -> bool {
        self.dek.is_some()
    }

    pub(super) fn dek(&self) -> Option<&Dek> {
        self.dek.as_ref()
    }

    pub(super) fn fingerprint(&self) -> Option<String> {
        self.profile.as_ref().map(Profile::fingerprint_display)
    }

    /// Create a profile, persist its wrapped keys and stay unlocked. Returns the recovery key to show once.
    #[cfg(test)]
    pub(super) fn set_up(&mut self, dir: &Path, password: &Secret) -> Result<Secret, ProtectError> {
        self.check_can_create()?;
        if password.expose().is_empty() {
            return Err(ProtectError::EmptyPassword);
        }
        let (profile, dek, recovery) = crypto::create_profile(password.expose())?;
        self.adopt_new(dir, profile, dek)?;
        Ok(Secret::new(recovery))
    }

    #[cfg(test)]
    pub(super) fn unlock_with_password(&mut self, password: &Secret) -> Result<(), ProtectError> {
        let profile = self.profile.as_ref().ok_or(ProtectError::NoProfile)?;
        self.dek = Some(crypto::unlock_with_password(profile, password.expose())?);
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn unlock_with_recovery(&mut self, key: &Secret) -> Result<(), ProtectError> {
        let profile = self.profile.as_ref().ok_or(ProtectError::NoProfile)?;
        self.dek = Some(crypto::unlock_with_recovery(profile, key.expose())?);
        Ok(())
    }

    /// Replace the password; protected files are untouched because the data key is unchanged.
    #[cfg(test)]
    pub(super) fn change_password(&mut self, dir: &Path, password: &Secret) -> Result<(), ProtectError> {
        if password.expose().is_empty() {
            return Err(ProtectError::EmptyPassword);
        }
        let (Some(profile), Some(dek)) = (&self.profile, &self.dek) else {
            return Err(ProtectError::NoProfile);
        };
        let mut updated = profile.clone();
        crypto::set_password(&mut updated, dek, password.expose())?;
        storage::save_key_profile(dir, &updated)?;
        self.profile = Some(updated);
        Ok(())
    }

    /// Forget the data key. `dirty_protected` names protected documents with unsaved changes, which block locking
    /// because recovery could no longer seal them.
    pub(super) fn lock(&mut self, dirty_protected: Vec<String>) -> Result<(), ProtectError> {
        if !dirty_protected.is_empty() {
            return Err(ProtectError::Unsaved(dirty_protected));
        }
        self.dek = None;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn dir() -> std::path::PathBuf {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("storage-test-data").join(format!("keys-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn keys_persist_only_wrapped_material_and_unlock_both_ways() {
        let dir = dir();
        let mut keys = Keys::load(&dir);
        assert!(matches!(keys.unlock_with_password(&Secret::new("x")), Err(ProtectError::NoProfile)));
        let recovery = keys.set_up(&dir, &Secret::new("open sesame")).unwrap();
        assert!(matches!(keys.set_up(&dir, &Secret::new("again")), Err(ProtectError::AlreadySetUp)));
        let stored = std::fs::read_to_string(dir.join("gpui-encryption.json")).unwrap();
        assert!(!stored.contains("open sesame") && !stored.contains(recovery.expose()));
        assert!(!format!("{keys:?} {recovery:?}").contains("open sesame"));
        assert!(keys.lock(vec!["\"a.txt\"".into()]).is_err() && keys.unlocked());
        keys.lock(Vec::new()).unwrap();
        let mut again = Keys::load(&dir);
        assert!(again.unlock_with_password(&Secret::new("wrong")).is_err() && !again.unlocked());
        again.unlock_with_recovery(&recovery).unwrap();
        again.change_password(&dir, &Secret::new("new password")).unwrap();
        let mut third = Keys::load(&dir);
        third.unlock_with_password(&Secret::new("new password")).unwrap();
        assert_eq!(third.dek().map(Dek::fingerprint), again.dek().map(Dek::fingerprint));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
