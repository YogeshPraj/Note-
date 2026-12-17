//! Worker-prepared picture imports share the synchronous workspace naming policy.

use super::*;
use crate::error::Error;

/// A fully decoded and validated picture, ready to apply without UI-thread conversion.
#[derive(Debug)]
pub struct PreparedImageOpen {
    path: PathBuf,
    content: String,
}

impl PreparedImageOpen {
    /// Validate a picture and prepare its page representation on a worker.
    ///
    /// # Errors
    /// The file is corrupt, unsupported, oversized, or cannot be converted.
    pub fn from_bytes(path: PathBuf, bytes: &[u8]) -> Result<Self, Error> {
        let shown = crate::image::prepare::for_file(bytes, Some(&path))?;
        Ok(Self { path, content: crate::image::to_content(&shown) })
    }
}

impl<S: Send> Workspace<S> {
    /// Apply a worker-prepared picture; read-only formats still need Save As.
    pub fn open_prepared_image(&mut self, prepared: PreparedImageOpen) {
        self.open_picture_file(&prepared.path, prepared.content);
    }

    pub(super) fn open_picture_file(&mut self, path: &Path, content: String) {
        let in_place = crate::image::can_write(path).then(|| path.to_path_buf());
        self.open_image(file_title(path), in_place, content, false);
        self.note_recent(path);
    }
}
