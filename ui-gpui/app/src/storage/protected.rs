//! Encrypted/protected documents on top of core crypto: bounded open, atomic save, and recovery sealing.
use super::{Document, FILE_LIMIT, Loaded, Snapshot, WRITER, cancelled, commit, compare_destination, invalid, read_bounded, validate_text};
use notepp_core::crypto::{self, Dek, Envelope};
use notepp_core::doc::Enc;
use std::io;
use std::path::Path;
use std::sync::atomic::AtomicBool;

/// What opening a path produced. `Locked` carries nothing readable: the caller must ask for the key.
#[derive(Debug)]
pub(crate) enum Opened {
    Plain(Loaded),
    Protected(Loaded),
    Locked { fingerprint: String },
}

fn denied(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message.to_string())
}

fn same_profile(envelope: &Envelope, dek: &Dek) -> io::Result<()> {
    if envelope.profile == dek.fingerprint() { Ok(()) } else { Err(denied("This file belongs to a different encryption profile")) }
}

fn decrypt(envelope: &Envelope, dek: &Dek) -> io::Result<String> {
    same_profile(envelope, dek)?;
    let text = crypto::decrypt_envelope(envelope, dek).map_err(denied)?;
    validate_text(&text)?;
    Ok(text)
}

/// Open a plain or protected text file. Without a key a protected file is `Locked`, never read as plain text.
/// # Errors
/// Cancellation, IO, wrong profile/key, corruption, unsupported format or text-limit failures.
pub(crate) fn load_any(path: &Path, dek: Option<&Dek>, cancel: &AtomicBool) -> io::Result<Opened> {
    let bytes = read_bounded(path, FILE_LIMIT, cancel)?;
    let Some(envelope) = crypto::parse_envelope(&bytes) else {
        return super::load(path, cancel).map(Opened::Plain);
    };
    let Some(dek) = dek else {
        return Ok(Opened::Locked { fingerprint: envelope.profile });
    };
    let text = decrypt(&envelope, dek)?;
    let read_only = std::fs::metadata(path)?.permissions().readonly();
    cancelled(cancel)?;
    Ok(Opened::Protected(Loaded { text, bytes, encoding: Enc::Utf8, read_only }))
}

fn extension(path: Option<&Path>) -> String {
    path.and_then(Path::extension).map(|ext| ext.to_string_lossy().into_owned()).unwrap_or_default()
}

fn seal_text(text: &str, path: Option<&Path>, dek: &Dek) -> io::Result<String> {
    validate_text(text)?;
    crypto::encrypt_text(text, dek, &extension(path)).map_err(|error| io::Error::other(error.to_string()))
}

/// Encrypt and atomically save only the expected destination; returns the exact bytes written.
/// # Errors
/// IO, cancellation before commit, external modification, limits or encryption failures.
pub(crate) fn save_protected(path: &Path, text: &str, dek: &Dek, expected: Option<&[u8]>, cancel: &AtomicBool) -> io::Result<Vec<u8>> {
    cancelled(cancel)?;
    let bytes = seal_text(text, Some(path), dek)?.into_bytes();
    if bytes.len() > FILE_LIMIT {
        return Err(invalid("The encrypted document exceeds the 8 MiB file limit"));
    }
    let _writer = WRITER.lock().map_err(|_| io::Error::other("Storage writer lock failed"))?;
    compare_destination(path, expected, cancel)?;
    commit(path, &bytes, || compare_destination(path, expected, cancel))?;
    Ok(bytes)
}

fn is_envelope(text: &str) -> bool {
    crypto::parse_envelope(text.as_bytes()).is_some()
}

fn seal_document(document: &mut Document, dek: Option<&Dek>) -> io::Result<()> {
    if is_envelope(&document.text) {
        return Ok(());
    }
    let on_disk = document.baseline.as_deref().and_then(|bytes| std::str::from_utf8(bytes).ok()).filter(|text| is_envelope(text));
    document.text = match (document.dirty, on_disk, dek) {
        (false, Some(envelope), _) => envelope.to_owned(),
        (_, _, Some(dek)) => seal_text(&document.text, document.path.as_deref(), dek)?,
        _ => return Err(denied("Encryption is locked; refusing to write an unsaved protected document as plain text")),
    };
    Ok(())
}

/// Replace every protected document's text with an encrypted envelope before it can be persisted.
/// # Errors
/// A protected document that needs the key while it is locked, or an encryption/limit failure.
pub(crate) fn seal(snapshot: &mut Snapshot, dek: Option<&Dek>) -> io::Result<()> {
    snapshot.documents.iter_mut().filter(|document| document.meta.protected).try_for_each(|document| seal_document(document, dek))
}

/// Decrypt a restored protected document in place.
/// # Errors
/// Not an envelope, wrong profile/key or corruption.
pub(crate) fn unseal(document: &mut Document, dek: &Dek) -> io::Result<()> {
    let envelope = crypto::parse_envelope(document.text.as_bytes()).ok_or_else(|| invalid("The restored protected document is not an encrypted envelope"))?;
    document.text = decrypt(&envelope, dek)?;
    Ok(())
}
