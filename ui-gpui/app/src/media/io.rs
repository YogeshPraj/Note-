//! Worker-side open/save for picture and whiteboard files: bounded, cancellable, atomic, with an external-change guard.
use super::state::Kind;
use notepp_core::{
    crypto::{self, Dek},
    files, image,
    save_job::{Content, SaveJob},
    textools, whiteboard,
};
use std::{
    fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::SystemTime,
};

const MAX_BOARD_BYTES: u64 = 32 * 1024 * 1024;

#[derive(Debug)]
pub(crate) enum MediaError {
    Io(io::Error),
    TooLarge(u64),
    Unsupported(&'static str),
    Core(notepp_core::error::Error),
    Cancelled,
    Changed(PathBuf),
    Locked,
}

impl fmt::Display for MediaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::TooLarge(limit) => write!(f, "The file exceeds the {} MiB limit.", limit / (1024 * 1024)),
            Self::Unsupported(what) => f.write_str(what),
            Self::Core(error) => write!(f, "{error}"),
            Self::Cancelled => f.write_str("Operation cancelled."),
            Self::Locked => f.write_str("This file is encrypted. Unlock encryption first."),
            Self::Changed(path) => write!(f, "{} changed on disk since it was opened; use Save As to keep both.", path.display()),
        }
    }
}

impl std::error::Error for MediaError {}

impl From<io::Error> for MediaError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<MediaError> for io::Error {
    fn from(error: MediaError) -> Self {
        match error {
            MediaError::Io(error) => error,
            MediaError::Cancelled => Self::new(io::ErrorKind::Interrupted, "Operation cancelled."),
            other => Self::other(other.to_string()),
        }
    }
}

/// Length and modification time at open/save; a different stamp at save time means someone else wrote the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    len: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn of(path: &Path) -> io::Result<Option<Self>> {
        match fs::metadata(path) {
            Ok(meta) => Ok(Some(Self { len: meta.len(), modified: meta.modified().ok() })),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

#[derive(Debug)]
pub(crate) struct Opened {
    pub kind: Kind,
    pub content: String,
    pub stamp: Option<Stamp>,
    pub protected: bool,
}

#[derive(Debug)]
pub(crate) struct Saved {
    pub path: PathBuf,
    pub stamp: Option<Stamp>,
}

/// Which kind of tab a path opens as, from its extension only.
pub(crate) fn kind_of(path: &Path) -> Option<Kind> {
    if image::is_image_path(path) {
        Some(Kind::Image)
    } else if matches!(path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref(), Some("excalidraw" | "whiteboard" | "json")) {
        Some(Kind::Whiteboard)
    } else {
        None
    }
}

fn read_bounded(path: &Path, limit: u64, cancelled: &AtomicBool) -> Result<Vec<u8>, MediaError> {
    let file = fs::File::open(path)?;
    if file.metadata()?.len() > limit {
        return Err(MediaError::TooLarge(limit));
    }
    let mut reader = file.take(limit + 1);
    let mut bytes = Vec::new();
    let mut block = vec![0_u8; 1 << 20];
    loop {
        if cancelled.load(Ordering::Relaxed) {
            return Err(MediaError::Cancelled);
        }
        let read = reader.read(&mut block)?;
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&block[..read]);
    }
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        return Err(MediaError::TooLarge(limit));
    }
    Ok(bytes)
}

/// Read and validate a picture or whiteboard file. Pictures the page cannot show are converted to PNG.
/// An encrypted file (an envelope around the picture's base64 or the scene text) needs `key`.
///
/// # Errors
/// I/O failure, a file over its size limit, an unreadable picture, a file that is not a whiteboard, an encrypted file without (or with the wrong) key, or cancellation.
pub(crate) fn open(path: &Path, key: Option<&Dek>, cancelled: &AtomicBool) -> Result<Opened, MediaError> {
    let kind = kind_of(path).ok_or(MediaError::Unsupported("This file is not a picture or whiteboard."))?;
    let stamp = Stamp::of(path)?;
    let (raw_limit, envelope_limit) = match kind {
        Kind::Image => (image::MAX_FILE_BYTES, image::MAX_FILE_BYTES * 2),
        Kind::Whiteboard => (MAX_BOARD_BYTES, MAX_BOARD_BYTES * 2),
    };
    let bytes = read_bounded(path, envelope_limit, cancelled)?;
    if let Some(envelope) = crypto::parse_envelope(&bytes) {
        let key = key.ok_or(MediaError::Locked)?;
        if envelope.profile != key.fingerprint() {
            return Err(MediaError::Unsupported("This file belongs to a different encryption profile."));
        }
        let text = crypto::decrypt_envelope(&envelope, key).map_err(MediaError::Core)?;
        return protected_content(kind, text, path, stamp);
    }
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > raw_limit {
        return Err(MediaError::TooLarge(raw_limit));
    }
    match kind {
        Kind::Image => {
            let page = image::for_page(&bytes).ok_or(MediaError::Unsupported("The picture format cannot be read."))?;
            Ok(Opened { kind, content: image::to_content(&page), stamp, protected: false })
        }
        Kind::Whiteboard => {
            let text = String::from_utf8(bytes).map_err(|_| MediaError::Unsupported("The whiteboard file is not UTF-8 text."))?;
            if !whiteboard::is_whiteboard_file(&text, path) {
                return Err(MediaError::Unsupported("This JSON file is not a whiteboard scene."));
            }
            Ok(Opened { kind, content: text, stamp, protected: false })
        }
    }
}

fn protected_content(kind: Kind, text: String, path: &Path, stamp: Option<Stamp>) -> Result<Opened, MediaError> {
    let valid = match kind {
        Kind::Image => textools::base64_decode(&text).ok().and_then(|bytes| image::sniff_mime(&bytes)).is_some(),
        Kind::Whiteboard => whiteboard::is_whiteboard_file(&text, path),
    };
    if valid {
        Ok(Opened { kind, content: text, stamp, protected: true })
    } else {
        Err(MediaError::Unsupported("The decrypted file is not a picture or whiteboard."))
    }
}

/// Write `content` atomically. `expected` is the stamp of the file this tab was opened from or last saved to; a mismatch refuses the write.
/// A picture whose extension cannot be written is saved as PNG beside it, and the returned path says where it went.
///
/// # Errors
/// An externally changed destination, conversion or I/O failure, or cancellation before the atomic commit.
pub(crate) fn save(path: &Path, kind: Kind, content: String, expected: Option<Stamp>, key: Option<Dek>, cancelled: &AtomicBool) -> Result<Saved, MediaError> {
    let encrypted = key.is_some();
    let target = if kind == Kind::Image && !encrypted { image::png_path(path) } else { path.to_path_buf() };
    if expected.is_some() && Stamp::of(&target)? != expected {
        return Err(MediaError::Changed(target));
    }
    let cancel = || cancelled.load(Ordering::Relaxed);
    let result = match (kind, key) {
        (_, Some(key)) => {
            let ext = target.extension().and_then(|e| e.to_str()).unwrap_or("");
            let sealed = crypto::encrypt_text(&content, &key, ext).map_err(MediaError::Core)?;
            files::atomic_write_cancellable(&target, sealed.as_bytes(), &cancel)
                .map_err(|error| if error.kind() == io::ErrorKind::Interrupted { MediaError::Cancelled } else { MediaError::Io(error) })
        }
        (Kind::Image, None) => return run_job(SaveJob { path: target, content: Content::Image(content) }, &cancel),
        (Kind::Whiteboard, None) => return run_job(SaveJob { path: target, content: Content::Whiteboard(content) }, &cancel),
    };
    result?;
    Ok(Saved { stamp: Stamp::of(&target)?, path: target })
}

fn run_job(job: SaveJob, cancel: &dyn Fn() -> bool) -> Result<Saved, MediaError> {
    let target = job.path.clone();
    job.run(cancel).map_err(|error| match error {
        notepp_core::error::Error::Cancelled => MediaError::Cancelled,
        other => MediaError::Core(other),
    })?;
    Ok(Saved { stamp: Stamp::of(&target)?, path: target })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("notepp-media-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn boards_round_trip_and_reject_other_json_and_oversized_files() {
        let dir = scratch("board");
        let path = dir.join("a.excalidraw");
        let never = AtomicBool::new(false);
        let saved = save(&path, Kind::Whiteboard, whiteboard::empty_scene(), None, None, &never).unwrap();
        let opened = open(&path, None, &never).unwrap();
        assert_eq!((opened.kind, opened.stamp), (Kind::Whiteboard, saved.stamp));
        fs::write(dir.join("plain.json"), "{\"a\":1}").unwrap();
        assert!(matches!(open(&dir.join("plain.json"), None, &never), Err(MediaError::Unsupported(_))));
        fs::File::create(dir.join("big.whiteboard")).unwrap().set_len(MAX_BOARD_BYTES + 1).unwrap();
        assert!(matches!(open(&dir.join("big.whiteboard"), None, &never), Err(MediaError::TooLarge(_))));
        assert!(matches!(open(&path, None, &AtomicBool::new(true)), Err(MediaError::Cancelled)));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn external_changes_and_bad_pictures_never_overwrite_the_file() {
        let dir = scratch("guard");
        let path = dir.join("a.whiteboard");
        let never = AtomicBool::new(false);
        let saved = save(&path, Kind::Whiteboard, whiteboard::empty_scene(), None, None, &never).unwrap();
        fs::write(&path, "changed elsewhere, longer").unwrap();
        let again = save(&path, Kind::Whiteboard, whiteboard::empty_scene(), saved.stamp, None, &never);
        assert!(matches!(again, Err(MediaError::Changed(_))));
        assert_eq!(fs::read_to_string(&path).unwrap(), "changed elsewhere, longer");
        let picture = dir.join("p.png");
        fs::write(&picture, b"keep").unwrap();
        assert!(save(&picture, Kind::Image, "not base64!".into(), None, None, &never).is_err());
        assert_eq!(fs::read(&picture).unwrap(), b"keep");
        assert!(matches!(open(&dir.join("x.png"), None, &never), Err(MediaError::Io(_))));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn protected_boards_and_pictures_round_trip_only_with_the_key() {
        let dir = scratch("sealed");
        let never = AtomicBool::new(false);
        let (_, dek, _) = crypto::create_profile("correct horse battery").unwrap();
        let (_, other, _) = crypto::create_profile("another password entirely").unwrap();
        let board = dir.join("s.excalidraw");
        save(&board, Kind::Whiteboard, whiteboard::empty_scene(), None, Some(dek.clone()), &never).unwrap();
        let on_disk = fs::read_to_string(&board).unwrap();
        assert!(on_disk.contains("_notepp_encrypted") && !on_disk.contains("elements"));
        assert!(matches!(open(&board, None, &never), Err(MediaError::Locked)));
        assert!(open(&board, Some(&other), &never).is_err());
        let opened = open(&board, Some(&dek), &never).unwrap();
        assert!(opened.protected && opened.content == whiteboard::empty_scene());
        let png = textools::base64_encode(&[0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 0]);
        let picture = dir.join("s.png");
        let saved = save(&picture, Kind::Image, png.clone(), None, Some(dek.clone()), &never).unwrap();
        assert_eq!(saved.path, picture);
        assert_eq!(open(&picture, Some(&dek), &never).unwrap().content, png);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cancel_before_commit_keeps_the_file_and_after_commit_keeps_the_write() {
        let dir = scratch("cancel");
        let path = dir.join("a.whiteboard");
        let never = AtomicBool::new(false);
        let saved = save(&path, Kind::Whiteboard, whiteboard::empty_scene(), None, None, &never).unwrap();
        let before = fs::read(&path).unwrap();
        let drawn = whiteboard::empty_scene().replacen("\"elements\":[]", "\"elements\":[],\"note\":1", 1);
        let cancelled = save(&path, Kind::Whiteboard, drawn.clone(), saved.stamp, None, &AtomicBool::new(true));
        assert!(matches!(cancelled, Err(MediaError::Cancelled)));
        assert_eq!(fs::read(&path).unwrap(), before);
        let flag = AtomicBool::new(false);
        let committed = save(&path, Kind::Whiteboard, drawn, saved.stamp, None, &flag).unwrap();
        flag.store(true, Ordering::Relaxed);
        assert_eq!(Stamp::of(&path).unwrap(), committed.stamp);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unwritable_picture_extensions_save_as_png() {
        let dir = scratch("png");
        let png = notepp_core::textools::base64_encode(&[0x89, b'P', b'N', b'G', 13, 10, 26, 10]);
        let saved = save(&dir.join("shot.dds"), Kind::Image, png, None, None, &AtomicBool::new(false));
        assert!(matches!(saved, Ok(Saved { ref path, .. }) if path.extension().is_some_and(|e| e == "png")), "{saved:?}");
        fs::remove_dir_all(dir).unwrap();
    }
}
