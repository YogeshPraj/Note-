//! Worker-only, model-independent text IO and bounded crash recovery.
use notepp_core::doc::{self, Enc};
use serde::{Deserialize, Serialize};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

mod disk;
mod meta;
mod profile;
mod protected;
mod stale;

pub(crate) use disk::{DiskState, check_convert, current_bytes, inspect, reload, save_copy};
pub(crate) use meta::{Lists, TabMeta};
pub(crate) use profile::{load_key_profile, save_key_profile};
pub(crate) use protected::{Opened, load_any, save_protected, seal, unseal};
pub(crate) use stale::{claim_stale, discard_stale, merge_stale};

const FILE_LIMIT: usize = 8 * 1024 * 1024;
const LINE_LIMIT: usize = 64 * 1024;
/// Maximum combined UTF-8 editor text and original on-disk baseline bytes.
pub(crate) const SESSION_PAYLOAD_LIMIT: usize = 64 * 1024 * 1024;
const METADATA_LIMIT: usize = 4 * 1024 * 1024;
const DOCUMENT_LIMIT: usize = 8000;
// JSON escapes use at most six bytes per source byte; numeric byte arrays need at most four.
// Native path arrays are bounded separately, with room for each document's fixed fields.
const JSON_LIMIT: usize = (SESSION_PAYLOAD_LIMIT + METADATA_LIMIT) * 6 + DOCUMENT_LIMIT * 256 + 128;
const SESSION_FILE: &str = "gpui-session.json";
static WRITER: Mutex<()> = Mutex::new(());

#[derive(Debug)]
pub(crate) struct Loaded {
    pub(crate) text: String,
    pub(crate) bytes: Vec<u8>,
    pub(crate) encoding: Enc,
    pub(crate) read_only: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Document {
    #[serde(with = "native_path")]
    pub(crate) path: Option<PathBuf>,
    pub(crate) text: String,
    /// Stable `Enc::key()` name, checked on both read and write.
    pub(crate) encoding: String,
    pub(crate) dirty: bool,
    pub(crate) baseline: Option<Vec<u8>>,
    /// Pin/colour/favourite/EOL/protection; protected text is an encrypted envelope, never plain text.
    #[serde(default)]
    pub(crate) meta: TabMeta,
    /// Stable tab identity so layout state survives a restart; 0 (older checkpoints) means "assign a new one".
    #[serde(default)]
    pub(crate) identity: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Snapshot {
    pub(crate) documents: Vec<Document>,
    pub(crate) active: usize,
    #[serde(default)]
    pub(crate) lists: Lists,
    /// Unsaved picture/whiteboard tabs; protected ones are sealed before they get here.
    #[serde(default)]
    pub(crate) media: Vec<crate::media::Recovery>,
    /// Identity of each `media` entry, by index; empty (older checkpoints) means "assign new ones".
    #[serde(default)]
    pub(crate) media_identity: Vec<u64>,
    /// Highest tab identity ever handed out, so a closed tab's identity is never reused after a restart.
    #[serde(default)]
    pub(crate) next_identity: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Recovery<T> {
    version: u32,
    snapshot: T,
}

fn invalid(message: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

/// Add one document's text and baseline byte lengths to an admitted payload total.
/// Native paths are metadata and do not consume the logical document payload budget.
/// # Errors
/// A document/baseline exceeds 8 MiB, arithmetic overflows, or the total exceeds 64 MiB.
pub(crate) fn checked_payload_size(current: usize, text_bytes: usize, baseline_bytes: usize) -> io::Result<usize> {
    if text_bytes > FILE_LIMIT || baseline_bytes > FILE_LIMIT {
        return Err(invalid("Recovery document or baseline exceeds 8 MiB"));
    }
    current
        .checked_add(text_bytes)
        .and_then(|total| total.checked_add(baseline_bytes))
        .filter(|total| *total <= SESSION_PAYLOAD_LIMIT)
        .ok_or_else(|| invalid("Recovery exceeds the 64 MiB aggregate source/baseline budget"))
}

fn cancelled(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Acquire) { Err(io::Error::new(io::ErrorKind::Interrupted, "Cancelled before commit")) } else { Ok(()) }
}

fn read_bounded(path: &Path, limit: usize, cancel: &AtomicBool) -> io::Result<Vec<u8>> {
    cancelled(cancel)?;
    let mut file = std::fs::File::open(path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() {
        return Err(invalid("Expected a regular file"));
    }
    if metadata.len() > u64::try_from(limit).map_err(invalid)? {
        return Err(invalid(format!("File exceeds the {limit}-byte storage limit")));
    }
    let mut bytes = Vec::new();
    let mut chunk = [0; 16 * 1024];
    loop {
        cancelled(cancel)?;
        let count = file.read(&mut chunk)?;
        if count == 0 {
            return Ok(bytes);
        }
        if bytes.len().saturating_add(count) > limit {
            return Err(invalid(format!("File exceeds the {limit}-byte storage limit")));
        }
        bytes.extend_from_slice(&chunk[..count]);
    }
}

fn validate_text(text: &str) -> io::Result<()> {
    if text.len() > FILE_LIMIT {
        return Err(invalid("Document exceeds the 8 MiB UTF-8 limit"));
    }
    if text.split(['\n', '\r']).any(|line| line.len() > LINE_LIMIT) {
        return Err(invalid("Document exceeds the 64 KiB UTF-8 line limit"));
    }
    Ok(())
}

fn validate_encoding(enc: Enc) -> io::Result<()> {
    if matches!(enc, Enc::Cs(index) if usize::from(index) >= doc::CHARSETS.len()) {
        return Err(invalid("Unknown character encoding"));
    }
    Ok(())
}

fn text_format(path: &Path, text: &str) -> io::Result<()> {
    let ext = path.extension().and_then(|ext| ext.to_str()).map(str::to_ascii_lowercase);
    if notepp_core::image::is_image_path(path) || matches!(ext.as_deref(), Some("docx" | "excalidraw" | "whiteboard" | "pdf")) {
        return Err(invalid("This document format requires a dedicated editor/converter, not plain-text IO"));
    }
    if text.chars().any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t' | '\u{c}')) {
        return Err(invalid("Binary/control data cannot be opened as text"));
    }
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(text.trim_start_matches('\u{feff}'))
        && (value.get("_notepp_encrypted").is_some()
            || value.get("_notepp_profile").is_some()
            || value.get("__wb__").is_some()
            || value.get("type").and_then(serde_json::Value::as_str) == Some("excalidraw"))
    {
        return Err(invalid("Encrypted/protected and whiteboard wrappers are not plain-text documents"));
    }
    Ok(())
}

/// Read a bounded, losslessly decodable text file without touching the editor.
/// # Errors
/// IO, cancellation, unsupported/binary format, decoding or checkpoint-limit failures.
pub(crate) fn load(path: &Path, cancel: &AtomicBool) -> io::Result<Loaded> {
    let bytes = read_bounded(path, FILE_LIMIT, cancel)?;
    if notepp_core::image::sniff_mime(&bytes).is_some()
        || [b"PK\x03\x04".as_slice(), b"II*\0", b"MM\0*", b"\0\0\x01\0", b"DDS ", b"qoif", b"\x76\x2f\x31\x01"].iter().any(|magic| bytes.starts_with(magic))
    {
        return Err(invalid("Images and archive/document containers cannot be opened as text"));
    }
    let (text, encoding, _) = doc::decode(&bytes);
    let encoded = doc::encode(&text, encoding);
    let bomless_utf16 = matches!(encoding, Enc::Utf16Le | Enc::Utf16Be) && encoded.get(2..) == Some(bytes.as_slice());
    if encoded != bytes && !bomless_utf16 {
        return Err(invalid("The file cannot be decoded without losing bytes"));
    }
    validate_text(&text)?;
    text_format(path, &text)?;
    let read_only = std::fs::metadata(path)?.permissions().readonly();
    cancelled(cancel)?;
    Ok(Loaded { text, bytes, encoding, read_only })
}

fn compare_destination(path: &Path, expected: Option<&[u8]>, cancel: &AtomicBool) -> io::Result<()> {
    match (read_bounded(path, FILE_LIMIT, cancel), expected) {
        (Ok(bytes), Some(expected)) if bytes == expected => Ok(()),
        (Err(error), None) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        (Ok(_), None) => Err(io::Error::new(io::ErrorKind::AlreadyExists, "Destination exists; explicit overwrite approval is required")),
        (Ok(_), Some(_)) => Err(io::Error::other("Destination changed outside the editor; save was not committed")),
        (Err(error), Some(_)) if error.kind() == io::ErrorKind::NotFound => Err(io::Error::other("Destination was removed outside the editor")),
        (Err(error), _) => Err(error),
    }
}

/// Encode without substitution and atomically save only the expected destination.
/// `None` means the destination must not exist, not permission to overwrite it.
/// # Errors
/// IO, cancellation before commit, external modification, format, encoding or limit failures.
pub(crate) fn save(path: &Path, text: &str, encoding: Enc, expected: Option<&[u8]>, cancel: &AtomicBool) -> io::Result<Vec<u8>> {
    cancelled(cancel)?;
    validate_text(text)?;
    validate_encoding(encoding)?;
    text_format(path, text)?;
    if !doc::can_encode(text, encoding) {
        return Err(invalid("The chosen encoding cannot represent every character losslessly"));
    }
    let bytes = doc::encode(text, encoding);
    if bytes.len() > FILE_LIMIT || doc::decode_with(&bytes, encoding).0 != text {
        return Err(invalid("Encoded document exceeds 8 MiB or cannot round-trip losslessly"));
    }
    let _writer = WRITER.lock().map_err(|_| io::Error::other("Storage writer lock failed"))?;
    compare_destination(path, expected, cancel)?;
    commit(path, &bytes, || compare_destination(path, expected, cancel))?;
    Ok(bytes)
}

fn commit(path: &Path, bytes: &[u8], check: impl Fn() -> io::Result<()>) -> io::Result<()> {
    let failure = std::cell::RefCell::new(None);
    let outcome = notepp_core::files::atomic_write_cancellable(path, bytes, &|| match check() {
        Ok(()) => false,
        Err(error) => {
            *failure.borrow_mut() = Some(error);
            true
        }
    });
    // Never inspect cancellation again once the atomic writer reports a committed write.
    match outcome {
        Ok(()) => Ok(()),
        Err(error) => Err(failure.into_inner().unwrap_or(error)),
    }
}

fn validate_snapshot(snapshot: &Snapshot) -> io::Result<()> {
    if snapshot.documents.len() > DOCUMENT_LIMIT
        || (!snapshot.documents.is_empty() && snapshot.active >= snapshot.documents.len())
        || (snapshot.documents.is_empty() && snapshot.active != 0)
    {
        return Err(invalid("Invalid recovery document count or active index"));
    }
    let mut total = 0usize;
    let mut metadata = snapshot.lists.validate()?;
    for document in &snapshot.documents {
        document.meta.validate()?;
        if document.meta.protected {
            // The envelope is a single base64 line; it must be sealed so plaintext never reaches recovery.
            if notepp_core::crypto::parse_envelope(document.text.as_bytes()).is_none() {
                return Err(invalid("A protected document must be sealed before it is checkpointed"));
            }
        } else {
            validate_text(&document.text)?;
        }
        let enc = Enc::from_key(&document.encoding);
        if enc.key() != document.encoding {
            return Err(invalid("Unknown recovery encoding"));
        }
        let baseline = document.baseline.as_deref().unwrap_or_default();
        total = checked_payload_size(total, document.text.len(), baseline.len())?;
        let path_bytes = document.path.as_ref().map_or(0, |p| p.as_os_str().as_encoded_bytes().len());
        if path_bytes > 128 * 1024 {
            return Err(invalid("Recovery native path is too long"));
        }
        metadata = metadata.saturating_add(path_bytes);
        if metadata > METADATA_LIMIT {
            return Err(invalid("Recovery native paths exceed the 4 MiB aggregate metadata budget"));
        }
    }
    validate_media(snapshot, total, metadata)
}

/// Media payloads share the 64 MiB logical budget; each is validated by its own rules.
/// A clean tab (protected or not) too large to copy into recovery: only its file path is stored and the file is reopened.
pub(crate) fn is_path_reference(media: &crate::media::Recovery) -> bool {
    !media.dirty && media.sealed.is_none() && media.content.is_empty() && media.path.is_some()
}

fn validate_media(snapshot: &Snapshot, mut total: usize, mut metadata: usize) -> io::Result<()> {
    if !snapshot.media_identity.is_empty() && snapshot.media_identity.len() != snapshot.media.len() {
        return Err(invalid("Recovery media identities do not match the media tabs"));
    }
    for media in &snapshot.media {
        if !is_path_reference(media) {
            media.validate().map_err(invalid)?;
        }
        let size = media.content.len().saturating_add(media.sealed.as_ref().map_or(0, String::len));
        total =
            total.checked_add(size).filter(|total| *total <= SESSION_PAYLOAD_LIMIT).ok_or_else(|| invalid("Recovery exceeds the 64 MiB aggregate budget"))?;
        metadata = metadata.saturating_add(media.path.as_ref().map_or(0, |p| p.as_os_str().as_encoded_bytes().len())).saturating_add(media.title.len());
        if metadata > METADATA_LIMIT {
            return Err(invalid("Recovery native paths exceed the 4 MiB aggregate metadata budget"));
        }
    }
    Ok(())
}

fn parse_snapshot(bytes: &[u8]) -> io::Result<Snapshot> {
    let recovery: Recovery<Snapshot> = serde_json::from_slice(bytes).map_err(invalid)?;
    if recovery.version != 1 {
        return Err(invalid("Unsupported GPUI recovery version"));
    }
    validate_snapshot(&recovery.snapshot)?;
    Ok(recovery.snapshot)
}

/// Restore the GPUI-only checkpoint; absence is distinct from failure.
/// A preceding valid generation is retained as `gpui-session.json.bak`, never silently substituted.
/// # Errors
/// Unreadable, malformed, unsupported-version or oversized checkpoints.
pub(crate) fn restore(profile: &Path) -> io::Result<Option<Snapshot>> {
    match read_bounded(&profile.join(SESSION_FILE), JSON_LIMIT, &AtomicBool::new(false)) {
        Ok(bytes) => parse_snapshot(&bytes).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Preserve the previous valid generation before atomically replacing recovery.
/// All documents and original baseline bytes are retained, or the whole operation fails.
/// # Errors
/// Invalid/budget-exceeding snapshots, damaged existing recovery, serialization or IO failures.
pub(crate) fn checkpoint(profile: &Path, snapshot: &Snapshot) -> io::Result<()> {
    validate_snapshot(snapshot)?;
    let bytes = serde_json::to_vec(&Recovery { version: 1, snapshot }).map_err(invalid)?;
    if bytes.len() > JSON_LIMIT {
        return Err(invalid("Serialized recovery exceeds its storage budget"));
    }
    let _writer = WRITER.lock().map_err(|_| io::Error::other("Storage writer lock failed"))?;
    std::fs::create_dir_all(profile)?;
    let path = profile.join(SESSION_FILE);
    match read_bounded(&path, JSON_LIMIT, &AtomicBool::new(false)) {
        Ok(previous) => {
            parse_snapshot(&previous)?;
            notepp_core::files::atomic_write(&profile.join("gpui-session.json.bak"), &previous)?;
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    notepp_core::files::atomic_write(&path, &bytes)
}

mod native_path {
    use serde::{Deserialize, Serialize};
    use std::path::PathBuf;
    #[derive(Serialize, Deserialize)]
    enum NativePath {
        Windows(Vec<u16>),
        Unix(Vec<u8>),
    }

    #[allow(clippy::ref_option, reason = "serde with requires a reference to the complete field")]
    pub(super) fn serialize<S: serde::Serializer>(path: &Option<PathBuf>, serializer: S) -> Result<S::Ok, S::Error> {
        #[cfg(windows)]
        let path = {
            use std::os::windows::ffi::OsStrExt;
            path.as_ref().map(|p| NativePath::Windows(p.as_os_str().encode_wide().collect()))
        };
        #[cfg(unix)]
        let path = {
            use std::os::unix::ffi::OsStrExt;
            path.as_ref().map(|p| NativePath::Unix(p.as_os_str().as_bytes().to_vec()))
        };
        path.serialize(serializer)
    }

    pub(super) fn deserialize<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<PathBuf>, D::Error> {
        let path = Option::<NativePath>::deserialize(deserializer)?;
        match path {
            None => Ok(None),
            #[cfg(windows)]
            Some(NativePath::Windows(wide)) => {
                use std::os::windows::ffi::OsStringExt;
                Ok(Some(PathBuf::from(std::ffi::OsString::from_wide(&wide))))
            }
            #[cfg(unix)]
            Some(NativePath::Unix(bytes)) => {
                use std::os::unix::ffi::OsStringExt;
                Ok(Some(PathBuf::from(std::ffi::OsString::from_vec(bytes))))
            }
            Some(_) => Err(serde::de::Error::custom("Recovery path belongs to a different operating system")),
        }
    }
}

#[cfg(test)]
#[path = "storage/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "storage/lifecycle_tests.rs"]
mod lifecycle_tests;
