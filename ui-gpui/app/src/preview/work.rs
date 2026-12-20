//! Off-thread conversion and atomic delivery of captured snapshots.
use super::reply::Reply;
use notepp_core::{files, image};
use std::{
    io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

/// Markdown handed to the DOCX writer; a bare Mermaid document becomes a fenced block, as in the shipping editor.
pub(crate) fn docx_source(source: &str) -> String {
    if notepp_core::preview::is_bare_mermaid(source) { format!("```mermaid\n{}\n```\n", source.trim()) } else { source.to_owned() }
}

/// # Errors
/// Embedded images or the document are invalid, the export is cancelled, or the file cannot be committed.
pub(crate) fn write_docx(source: &str, reply: &Reply, destination: &Path, cancel: &AtomicBool) -> io::Result<()> {
    let bytes = notepp_core::docx::from_markdown_with_images(&docx_source(source), &reply.embedded_images()?).map_err(io::Error::other)?;
    commit(destination, &bytes, cancel)
}

/// # Errors
/// The capture is not a bounded PNG, the export is cancelled, or the file cannot be committed.
pub(crate) fn write_png(reply: &Reply, destination: &Path, cancel: &AtomicBool) -> io::Result<()> {
    let bytes = reply.png_bytes()?;
    image::decode_export_png(&bytes).map_err(io::Error::other)?;
    commit(destination, &bytes, cancel)
}

/// Decoded bitmap ready for clipboard publication.
#[derive(Debug)]
pub(crate) struct Bitmap {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// # Errors
/// The capture is not a bounded PNG.
pub(crate) fn decode_bitmap(reply: &Reply) -> io::Result<Bitmap> {
    let (width, height, rgba) = image::decode_export_png(&reply.png_bytes()?).map_err(io::Error::other)?;
    Ok(Bitmap { width, height, rgba })
}

/// # Errors
/// The output is not a PDF, the export is cancelled, or the file cannot be committed.
pub(crate) fn commit_pdf(temporary: &Path, destination: &Path, cancel: &AtomicBool) -> io::Result<()> {
    let bytes = std::fs::read(temporary)?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "The browser did not produce a valid PDF."));
    }
    commit(destination, &bytes, cancel)
}

fn commit(destination: &Path, bytes: &[u8], cancel: &AtomicBool) -> io::Result<()> {
    files::atomic_write_cancellable(destination, bytes, &|| cancel.load(Ordering::Relaxed))
}

/// Scratch directory for browser output, removed when dropped.
#[derive(Debug)]
pub(crate) struct Scratch(PathBuf);

impl Scratch {
    /// # Errors
    /// The directory cannot be created.
    pub(crate) fn create(root: &Path) -> io::Result<Self> {
        let path = root.join(format!("preview-export-{}", notepp_core::mcp::access::random_hex::<8>().map_err(io::Error::other)?));
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }

    pub(crate) fn pdf(&self) -> PathBuf {
        self.0.join("document.pdf")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.0) {
            eprintln!("Cannot remove preview export scratch {}: {error}", self.0.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_must_have_a_header_and_failures_keep_the_destination() {
        let dir = std::env::temp_dir().join(format!("notepp-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (input, output) = (dir.join("in.pdf"), dir.join("out.pdf"));
        std::fs::write(&output, b"keep").unwrap();
        std::fs::write(&input, b"nope").unwrap();
        assert!(commit_pdf(&input, &output, &AtomicBool::new(false)).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"keep");
        std::fs::write(&input, b"%PDF-1.7").unwrap();
        commit_pdf(&input, &output, &AtomicBool::new(false)).unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), b"%PDF-1.7");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn bare_mermaid_is_fenced_for_docx() {
        assert!(docx_source("graph TD\nA-->B").starts_with("```mermaid\n"));
        assert_eq!(docx_source("# Title"), "# Title");
    }
}
