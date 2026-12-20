//! Worker-only disk identity, reload/re-decode and save-copy operations.
use super::{FILE_LIMIT, Loaded, cancelled, invalid, read_bounded, save, text_format, validate_encoding, validate_text};
use notepp_core::doc::{self, Enc};
use std::io;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// How the file on disk compares with the bytes the editor last read or wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiskState {
    Unchanged,
    /// Different bytes, or a file now exists where the document has no baseline.
    Modified,
    Missing,
}

/// Compare the destination with the document's baseline identity.
/// # Errors
/// Cancellation, IO, or a file beyond the 8 MiB limit.
pub(crate) fn inspect(path: &Path, baseline: Option<&[u8]>, cancel: &AtomicBool) -> io::Result<DiskState> {
    match (read_bounded(path, FILE_LIMIT, cancel), baseline) {
        (Ok(bytes), Some(expected)) if bytes == expected => Ok(DiskState::Unchanged),
        (Ok(_), _) => Ok(DiskState::Modified),
        (Err(error), _) if error.kind() == io::ErrorKind::NotFound => Ok(DiskState::Missing),
        (Err(error), _) => Err(error),
    }
}

/// Read the destination's current bytes, to adopt as a new baseline after the user approved overwriting a conflict.
/// # Errors
/// Cancellation, IO, or a file beyond the 8 MiB limit.
pub(crate) fn current_bytes(path: &Path, cancel: &AtomicBool) -> io::Result<Vec<u8>> {
    read_bounded(path, FILE_LIMIT, cancel)
}

/// Reload from disk, optionally reinterpreting the bytes as `forced`; the result must re-encode to the exact bytes.
/// # Errors
/// Cancellation, IO, binary/wrapper formats, lossy decoding or text-limit failures.
pub(crate) fn reload(path: &Path, forced: Option<Enc>, cancel: &AtomicBool) -> io::Result<Loaded> {
    let Some(encoding) = forced else {
        return super::load(path, cancel);
    };
    validate_encoding(encoding)?;
    let bytes = read_bounded(path, FILE_LIMIT, cancel)?;
    let (text, _) = doc::decode_with(&bytes, encoding);
    if doc::encode(&text, encoding) != bytes {
        return Err(invalid("The file cannot be reinterpreted in this encoding without losing bytes"));
    }
    validate_text(&text)?;
    text_format(path, &text)?;
    let read_only = std::fs::metadata(path)?.permissions().readonly();
    cancelled(cancel)?;
    Ok(Loaded { text, bytes, encoding, read_only })
}

/// Whether `text` converts to `encoding` without substitution (the original warns; this refuses).
/// # Errors
/// An unknown or lossy target encoding.
pub(crate) fn check_convert(text: &str, encoding: Enc) -> io::Result<()> {
    validate_encoding(encoding)?;
    if !doc::can_encode(text, encoding) {
        return Err(invalid(format!("{} cannot represent every character in this document", encoding.label())));
    }
    Ok(())
}

/// Write a copy without changing the document's path or baseline. An existing destination is replaced only
/// when `replace` is true, and then only if it did not change since it was read here.
/// # Errors
/// Cancellation before commit, an existing destination without approval, format, encoding or IO failures.
pub(crate) fn save_copy(path: &Path, text: &str, encoding: Enc, replace: bool, cancel: &AtomicBool) -> io::Result<()> {
    let expected = match (replace, read_bounded(path, FILE_LIMIT, cancel)) {
        (true, Ok(bytes)) => Some(bytes),
        (_, Err(error)) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => None,
    };
    save(path, text, encoding, expected.as_deref(), cancel).map(drop)
}
