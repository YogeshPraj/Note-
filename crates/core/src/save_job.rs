//! Owned save inputs: no editor handles leave the UI thread, and cancellation stops only before atomic commit.

use crate::crypto::Dek;
use crate::doc::Enc;
use crate::error::{Error, Result};
use std::path::PathBuf;
use zeroize::Zeroizing;

pub enum Content {
    Text { text: Zeroizing<String>, encoding: Enc, key: Option<Dek> },
    Word(Zeroizing<String>),
    Whiteboard(String),
    Image(String),
}

impl std::fmt::Debug for Content {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Text { .. } => "Text(..)",
            Self::Word(_) => "Word(..)",
            Self::Whiteboard(_) => "Whiteboard(..)",
            Self::Image(_) => "Image(..)",
        })
    }
}

#[derive(Debug)]
pub struct SaveJob {
    pub path: PathBuf,
    pub content: Content,
}

impl SaveJob {
    /// Check an owned snapshot on a worker; the host must ask before committing a lossy encoding.
    pub fn encoding_warning(&self) -> Option<String> {
        match &self.content {
            Content::Text { text, encoding, key: None } if !crate::doc::can_encode(text, *encoding) => Some(crate::doc::unmappable_warning(*encoding)),
            _ => None,
        }
    }

    /// Convert, encrypt, stage and commit on a worker. Cancellation after commit is reported as success.
    ///
    /// # Errors
    /// Conversion/encryption/I/O failure, or `Cancelled` before the commit. The previous file is not truncated.
    pub fn run(self, cancelled: &dyn Fn() -> bool) -> Result<()> {
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let bytes = match self.content {
            Content::Text { text, encoding, key } => match key {
                Some(key) => crate::crypto::encrypt_text(&text, &key, self.path.extension().and_then(|e| e.to_str()).unwrap_or(""))?.into_bytes(),
                None => crate::doc::encode(&text, encoding),
            },
            Content::Word(text) => crate::docx::from_markdown(&text)?,
            Content::Whiteboard(scene) => scene.into_bytes(),
            Content::Image(content) => {
                let bytes = crate::textools::base64_decode(&content)?;
                crate::image::encode_for(&bytes, &self.path).map_err(Error::Corrupt)?
            }
        };
        crate::files::atomic_write_cancellable(&self.path, &bytes, cancelled)
            .map_err(|e| if e.kind() == std::io::ErrorKind::Interrupted { Error::Cancelled } else { Error::Io(e.to_string()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn cancelled_staging_and_failed_conversion_preserve_the_destination() {
        let root = std::env::temp_dir().join(format!("notepp-save-job-{}-{}", std::process::id(), crate::session::ticket()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("image.png");
        std::fs::write(&path, b"previous contents").unwrap();
        let calls = Cell::new(0);
        let cancelled = || {
            calls.set(calls.get() + 1);
            calls.get() >= 3
        };
        let job = SaveJob { path: path.clone(), content: Content::Text { text: Zeroizing::new("new contents".into()), encoding: Enc::Utf8, key: None } };
        assert!(matches!(job.run(&cancelled), Err(Error::Cancelled)));
        assert_eq!(std::fs::read(&path).unwrap(), b"previous contents");
        let job = SaveJob { path: path.clone(), content: Content::Image("not base64".into()) };
        assert!(matches!(job.run(&|| false), Err(Error::Corrupt(_))));
        assert_eq!(std::fs::read(&path).unwrap(), b"previous contents");
        let raw = root.join("image.bin");
        std::fs::write(&raw, b"raw contents").unwrap();
        let job = SaveJob { path: raw.clone(), content: Content::Image("@malformed".into()) };
        assert!(job.run(&|| false).is_err());
        assert_eq!(std::fs::read(&raw).unwrap(), b"raw contents");
        std::fs::remove_file(raw).unwrap();
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1, "failed jobs must clean their own staging files");
        calls.set(0);
        let late_cancel = || {
            calls.set(calls.get() + 1);
            calls.get() >= 4
        };
        let job = SaveJob { path: path.clone(), content: Content::Text { text: Zeroizing::new("committed".into()), encoding: Enc::Utf8, key: None } };
        job.run(&late_cancel).unwrap();
        assert!(late_cancel(), "cancellation arriving after commit must not reverse the successful outcome");
        assert_eq!(std::fs::read(&path).unwrap(), b"committed");
        std::fs::remove_dir_all(root).unwrap();
    }
}
