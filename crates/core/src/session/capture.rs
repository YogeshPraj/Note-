//! A bounded UI-thread capture, finished and encrypted on the session worker before it can be persisted.

use super::Session;
use crate::crypto::Dek;
use crate::error::{Error, Result};
use zeroize::Zeroizing;

/// Recovery limits only: exceeding them refuses the entire replacement, never silently omits a buffer.
pub const MAX_BUFFER_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_RECOVERY_BYTES: usize = 64 * 1024 * 1024;

pub(crate) struct Protected {
    pub(crate) index: usize,
    pub(crate) plain: Zeroizing<String>,
    pub(crate) key: Dek,
}

/// Not serializable: protected plaintext is kept separately until encryption succeeds for every tab.
pub struct Snapshot {
    pub(crate) session: Session,
    pub(crate) protected: Vec<Protected>,
}

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Snapshot").field("tabs", &self.session.tabs.len()).field("protected", &self.protected.len()).finish()
    }
}

impl Snapshot {
    /// Encrypt protected captures. A failure returns no writable session.
    ///
    /// # Errors
    /// The title and cause of a failed encryption. No plaintext fallback is provided.
    pub fn finish(self) -> Result<Session> {
        self.finish_with(|text, key| crate::crypto::encrypt_text(text, key, ""))
    }

    fn finish_with(mut self, encrypt: impl Fn(&str, &Dek) -> Result<String>) -> Result<Session> {
        for protected in self.protected {
            let tab = &mut self.session.tabs[protected.index];
            tab.text = Some(encrypt(&protected.plain, &protected.key).map_err(|e| Error::Recovery { tab: tab.title.clone(), reason: e.to_string() })?);
        }
        Ok(self.session)
    }
}

pub(crate) fn reserve(total: &mut usize, bytes: usize, title: &str) -> Result<()> {
    if bytes > MAX_BUFFER_BYTES || bytes > MAX_RECOVERY_BYTES.saturating_sub(*total) {
        return Err(Error::Recovery {
            tab: title.into(),
            reason: "Recovery capture exceeds 8 MiB per buffer or 64 MiB total. Save the document to a file; the previous recovery copy was not replaced."
                .into(),
        });
    }
    *total += bytes;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_budget_checks_exact_boundaries() {
        let mut total = MAX_RECOVERY_BYTES - MAX_BUFFER_BYTES;
        reserve(&mut total, MAX_BUFFER_BYTES, "last").unwrap();
        assert!(reserve(&mut total, 1, "over aggregate").is_err());
        assert!(reserve(&mut 0, MAX_BUFFER_BYTES + 1, "over buffer").is_err());
    }

    #[test]
    fn encryption_failure_cannot_produce_a_writable_snapshot() {
        let root = std::env::temp_dir().join(format!("notepp-encryption-failure-{}-{}", std::process::id(), super::super::ticket()));
        let path = root.join("session.json");
        Session { date_format: "previous recovery".into(), ..Session::default() }.save(&path).unwrap();
        let previous = std::fs::read(&path).unwrap();
        let (_, key, _) = crate::crypto::create_profile("snapshot-test").unwrap();
        let entry = serde_json::json!({"name":"protected.txt","encrypted":true,"envelope":"pending"});
        let tab = super::super::format::tab_from_json(&entry).unwrap();
        let capture = Snapshot {
            session: Session { tabs: vec![tab], ..Session::default() },
            protected: vec![Protected { index: 0, plain: Zeroizing::new("secret".into()), key }],
        };
        let error =
            capture.finish_with(|_, _| Err(Error::Encryption)).and_then(|session| session.save(&path).map_err(|e| Error::Io(e.to_string()))).unwrap_err();
        assert!(error.to_string().contains("protected.txt"));
        assert!(error.to_string().contains("encryption failed"));
        assert_eq!(std::fs::read(&path).unwrap(), previous);
        assert_eq!(Session::load(&path).unwrap().unwrap().date_format, "previous recovery");
        std::fs::remove_dir_all(root).unwrap();
    }
}
