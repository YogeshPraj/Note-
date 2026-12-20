#![allow(clippy::unwrap_used, clippy::expect_used)]
use super::*;
use std::sync::atomic::AtomicU64;

struct TestDir(PathBuf);

impl TestDir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("storage-test-data");
        let path = root.join(format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
        let _ = std::fs::remove_dir(self.0.parent().unwrap());
    }
}

fn sample(text: &str) -> Snapshot {
    Snapshot {
        documents: vec![Document {
            path: Some(PathBuf::from("notes.txt")),
            text: text.to_owned(),
            encoding: Enc::Utf16Le.key().to_owned(),
            dirty: true,
            baseline: Some(b"previous on disk".to_vec()),
            meta: TabMeta::default(),
            identity: 0,
        }],
        active: 0,
        lists: Lists::default(),
        media: Vec::new(),
        media_identity: Vec::new(),
        next_identity: 0,
    }
}

#[test]
fn lossless_text_round_trips_supported_encodings() {
    let dir = TestDir::new();
    let path = dir.0.join("notes.txt");
    let cancel = AtomicBool::new(false);
    let mut expected = None;
    for encoding in [Enc::Utf8, Enc::Utf8Bom, Enc::Utf16Le, Enc::Utf16Be, Enc::Ansi] {
        let bytes = save(&path, "café\r\n€", encoding, expected.as_deref(), &cancel).unwrap();
        let loaded = load(&path, &cancel).unwrap();
        assert_eq!(loaded.text, "café\r\n€");
        assert_eq!(loaded.bytes, bytes);
        assert_eq!(loaded.encoding, encoding);
        assert!(!loaded.read_only);
        expected = Some(bytes);
    }
    assert!(save(&path, "日本", Enc::Ansi, expected.as_deref(), &cancel).is_err());
    assert_eq!(std::fs::read(path).unwrap(), expected.unwrap());
}

#[test]
fn conflicts_never_overwrite_existing_or_deleted_destinations() {
    let dir = TestDir::new();
    let path = dir.0.join("notes.txt");
    let cancel = AtomicBool::new(false);
    std::fs::write(&path, b"external").unwrap();
    assert_eq!(save(&path, "edit", Enc::Utf8, None, &cancel).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert!(save(&path, "edit", Enc::Utf8, Some(b"old"), &cancel).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"external");
    std::fs::remove_file(&path).unwrap();
    assert!(save(&path, "edit", Enc::Utf8, Some(b"external"), &cancel).is_err());
    assert!(!path.exists());
}

#[test]
fn cancellation_before_commit_preserves_original_and_no_staging() {
    let dir = TestDir::new();
    let path = dir.0.join("notes.txt");
    std::fs::write(&path, b"original").unwrap();
    let cancel = AtomicBool::new(true);
    assert_eq!(save(&path, "edit", Enc::Utf8, Some(b"original"), &cancel).unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert_eq!(load(&path, &cancel).unwrap_err().kind(), io::ErrorKind::Interrupted);
    let calls = std::cell::Cell::new(0);
    let result = commit(&path, b"replacement", || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 { Err(io::Error::new(io::ErrorKind::Interrupted, "cancel before rename")) } else { Ok(()) }
    });
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert_eq!(std::fs::read(&path).unwrap(), b"original");
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn committed_write_never_polls_cancellation_after_rename() {
    let dir = TestDir::new();
    let path = dir.0.join("notes.txt");
    let calls = std::cell::Cell::new(0);
    let cancel = AtomicBool::new(false);
    commit(&path, b"committed", || {
        calls.set(calls.get() + 1);
        cancelled(&cancel)?;
        if calls.get() == 2 {
            cancel.store(true, Ordering::Release);
        }
        Ok(())
    })
    .unwrap();
    assert!(cancel.load(Ordering::Acquire));
    assert_eq!(calls.get(), 2);
    assert_eq!(std::fs::read(&path).unwrap(), b"committed");
}

#[test]
fn destination_changes_while_staging_are_checked_again() {
    let dir = TestDir::new();
    let path = dir.0.join("notes.txt");
    std::fs::write(&path, b"original").unwrap();
    let calls = std::cell::Cell::new(0);
    let result = commit(&path, b"replacement", || {
        calls.set(calls.get() + 1);
        if calls.get() == 2 {
            std::fs::write(&path, b"external")?;
        }
        compare_destination(&path, Some(b"original"), &AtomicBool::new(false))
    });
    assert!(result.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"external");
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 1);
}

#[test]
fn unsupported_formats_and_lossy_decoding_are_refused() {
    let dir = TestDir::new();
    let path = dir.0.join("notes.txt");
    let cancel = AtomicBool::new(false);
    for bytes in [
        b"\xff\xfe\0\xd8".as_slice(),
        b"\x89PNG\r\n\x1a\n",
        b"PK\x03\x04",
        br#"{"_notepp_encrypted":true,"ct":"secret"}"#,
        br#"{"__wb__":true,"elements":[]}"#,
        br#"{"type":"excalidraw","elements":[]}"#,
    ] {
        std::fs::write(&path, bytes).unwrap();
        assert!(load(&path, &cancel).is_err(), "{bytes:?}");
    }
    assert!(save(&dir.0.join("report.docx"), "text", Enc::Utf8, None, &cancel).is_err());
    assert!(save(&dir.0.join("picture.png"), "text", Enc::Utf8, None, &cancel).is_err());
    assert!(save(&path, "text", Enc::Cs(255), Some(b"unused"), &cancel).is_err());
}

#[test]
fn line_and_file_limits_are_utf8_byte_bounds() {
    let cancel = AtomicBool::new(false);
    let dir = TestDir::new();
    let path = dir.0.join("notes.txt");
    let line = "é".repeat(LINE_LIMIT / 2);
    assert!(validate_text(&line).is_ok());
    assert!(validate_text(&(line + "a")).is_err());
    let text = ("x".repeat(LINE_LIMIT - 1) + "\n").repeat(FILE_LIMIT / LINE_LIMIT);
    let bytes = save(&path, &text, Enc::Utf8, None, &cancel).unwrap();
    assert_eq!(bytes.len(), FILE_LIMIT);
    assert!(save(&path, &(text + "x"), Enc::Utf8, Some(&bytes), &cancel).is_err());
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(u64::try_from(FILE_LIMIT + 1).unwrap()).unwrap();
    assert!(load(&path, &cancel).is_err());
}

#[test]
fn recovery_round_trips_all_documents_baselines_and_native_paths() {
    let dir = TestDir::new();
    assert!(restore(&dir.0).unwrap().is_none());
    let mut snapshot = sample("unsaved café\n日本");
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        snapshot.documents[0].path = Some(PathBuf::from(std::ffi::OsString::from_wide(&[0x61, 0xd800, 0x62])));
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        snapshot.documents[0].path = Some(PathBuf::from(std::ffi::OsString::from_vec(vec![b'a', 0xff, b'b'])));
    }
    snapshot.documents.push(Document {
        path: None,
        text: String::new(),
        encoding: "utf8".into(),
        dirty: false,
        baseline: None,
        meta: TabMeta::default(),
        identity: 0,
    });
    snapshot.active = 1;
    checkpoint(&dir.0, &snapshot).unwrap();
    let restored = restore(&dir.0).unwrap().unwrap();
    assert_eq!(restored.active, 1);
    assert_eq!(restored.documents.len(), 2);
    assert_eq!(restored.documents[0].path, snapshot.documents[0].path);
    assert_eq!(restored.documents[0].text, snapshot.documents[0].text);
    assert_eq!(restored.documents[0].encoding, "utf16le");
    assert_eq!(restored.documents[0].baseline.as_deref(), Some(b"previous on disk".as_slice()));
    assert!(restored.documents[0].dirty);
    assert!(restored.documents[1].path.is_none());
}

#[test]
fn restored_dirty_baseline_still_protects_external_edits() {
    let dir = TestDir::new();
    let path = dir.0.join("notes.txt");
    let mut snapshot = sample("my unsaved edit");
    snapshot.documents[0].path = Some(path.clone());
    checkpoint(&dir.0, &snapshot).unwrap();
    std::fs::write(&path, "external edit").unwrap();
    let restored = restore(&dir.0).unwrap().unwrap();
    let document = &restored.documents[0];
    assert!(save(&path, &document.text, Enc::from_key(&document.encoding), document.baseline.as_deref(), &AtomicBool::new(false)).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"external edit");
}

#[test]
fn recovery_keeps_previous_generation_and_refuses_damaged_primary() {
    let dir = TestDir::new();
    checkpoint(&dir.0, &sample("first")).unwrap();
    let path = dir.0.join(SESSION_FILE);
    let first = std::fs::read(&path).unwrap();
    checkpoint(&dir.0, &sample("second")).unwrap();
    let backup = dir.0.join("gpui-session.json.bak");
    assert_eq!(std::fs::read(&backup).unwrap(), first);
    std::fs::write(&path, b"{malformed").unwrap();
    assert!(restore(&dir.0).is_err());
    assert!(checkpoint(&dir.0, &sample("third")).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), b"{malformed");
    assert_eq!(std::fs::read(backup).unwrap(), first);
}

#[test]
fn invalid_recovery_never_replaces_valid_checkpoint() {
    let dir = TestDir::new();
    checkpoint(&dir.0, &sample("valid")).unwrap();
    let before = std::fs::read(dir.0.join(SESSION_FILE)).unwrap();
    let mut snapshot = sample("bad");
    snapshot.active = 1;
    assert!(checkpoint(&dir.0, &snapshot).is_err());
    snapshot.active = 0;
    snapshot.documents[0].encoding = "not-an-encoding".into();
    assert!(checkpoint(&dir.0, &snapshot).is_err());
    snapshot.documents[0].encoding = "utf8".into();
    snapshot.documents[0].text = "a".repeat(LINE_LIMIT + 1);
    assert!(checkpoint(&dir.0, &snapshot).is_err());
    assert_eq!(std::fs::read(dir.0.join(SESSION_FILE)).unwrap(), before);
}

#[test]
fn recovery_budgets_include_original_baselines_and_never_drop_tabs() {
    let dir = TestDir::new();
    checkpoint(&dir.0, &sample("valid")).unwrap();
    let before = std::fs::read(dir.0.join(SESSION_FILE)).unwrap();
    let mut snapshot = sample("");
    snapshot.documents[0].baseline = Some(vec![0; FILE_LIMIT + 1]);
    assert!(checkpoint(&dir.0, &snapshot).is_err());
    snapshot.documents[0].baseline = Some(vec![0; FILE_LIMIT]);
    snapshot.documents = vec![snapshot.documents[0].clone(); SESSION_PAYLOAD_LIMIT / FILE_LIMIT + 1];
    assert!(checkpoint(&dir.0, &snapshot).is_err());
    assert_eq!(std::fs::read(dir.0.join(SESSION_FILE)).unwrap(), before);
}

#[test]
fn unreadable_oversized_and_unknown_version_recovery_are_errors_not_empty_sessions() {
    let dir = TestDir::new();
    let path = dir.0.join(SESSION_FILE);
    std::fs::create_dir(&path).unwrap();
    assert!(restore(&dir.0).is_err());
    assert!(checkpoint(&dir.0, &sample("new")).is_err());
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, br#"{"version":2,"snapshot":{"documents":[],"active":0}}"#).unwrap();
    assert!(restore(&dir.0).is_err());
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_len(u64::try_from(JSON_LIMIT + 1).unwrap()).unwrap();
    assert!(restore(&dir.0).is_err());
}

#[test]
fn payload_admission_checks_baselines_exact_boundary_and_overflow() {
    let mut total = 0;
    for _ in 0..4 {
        total = checked_payload_size(total, FILE_LIMIT, FILE_LIMIT).unwrap();
    }
    assert_eq!(total, SESSION_PAYLOAD_LIMIT);
    assert_eq!(checked_payload_size(total, 0, 0).unwrap(), total);
    assert!(checked_payload_size(total, 0, 1).is_err());
    assert!(checked_payload_size(total, 1, 0).is_err());
    assert!(checked_payload_size(usize::MAX, 1, 0).is_err());
    assert!(checked_payload_size(usize::MAX, 0, 1).is_err());
    assert!(checked_payload_size(0, FILE_LIMIT + 1, 0).is_err());
    assert!(checked_payload_size(0, 0, FILE_LIMIT + 1).is_err());
}

#[test]
fn maximum_control_text_and_baselines_round_trip_at_full_payload_budget() {
    let dir = TestDir::new();
    let text = ("\0\u{1}\u{1f}".repeat((LINE_LIMIT - 1) / 3) + "\n").repeat(FILE_LIMIT / LINE_LIMIT);
    assert_eq!(text.len(), FILE_LIMIT);
    let document = Document {
        path: Some(PathBuf::from("maximum.txt")),
        text,
        encoding: "utf8".into(),
        dirty: true,
        baseline: Some(vec![255; FILE_LIMIT]),
        meta: TabMeta::default(),
        identity: 0,
    };
    let mut snapshot =
        Snapshot { documents: vec![document; 4], active: 3, lists: Lists::default(), media: Vec::new(), media_identity: Vec::new(), next_identity: 0 };
    validate_snapshot(&snapshot).unwrap();
    checkpoint(&dir.0, &snapshot).unwrap();
    let size = std::fs::metadata(dir.0.join(SESSION_FILE)).unwrap().len();
    assert!(size > u64::try_from(SESSION_PAYLOAD_LIMIT * 4).unwrap());
    assert!(size <= u64::try_from(JSON_LIMIT).unwrap());
    let restored = restore(&dir.0).unwrap().unwrap();
    assert_eq!(restored.active, snapshot.active);
    assert_eq!(restored.documents.len(), snapshot.documents.len());
    for (actual, expected) in restored.documents.iter().zip(&snapshot.documents) {
        assert_eq!(actual.text, expected.text);
        assert_eq!(actual.baseline, expected.baseline);
        assert_eq!(actual.path, expected.path);
        assert_eq!(actual.encoding, expected.encoding);
        assert_eq!(actual.dirty, expected.dirty);
    }
    snapshot.documents[0].text.push('x');
    assert!(checkpoint(&dir.0, &snapshot).is_err());
    assert_eq!(std::fs::metadata(dir.0.join(SESSION_FILE)).unwrap().len(), size);
}

#[test]
fn serialized_cap_covers_worst_case_payload_escaping_and_bounded_native_metadata() {
    struct ByteCounter(usize);
    impl io::Write for ByteCounter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let text = ("\0".repeat(LINE_LIMIT - 1) + "\n").repeat(FILE_LIMIT / LINE_LIMIT);
    let path = PathBuf::from("\u{7f}".repeat(128 * 1024));
    let documents = (0..32)
        .map(|index| Document {
            path: Some(path.clone()),
            text: if index < SESSION_PAYLOAD_LIMIT / FILE_LIMIT { text.clone() } else { String::new() },
            encoding: "utf8".into(),
            dirty: true,
            baseline: None,
            meta: TabMeta::default(),
            identity: 0,
        })
        .collect();
    let snapshot = Snapshot { documents, active: 0, lists: Lists::default(), media: Vec::new(), media_identity: Vec::new(), next_identity: 0 };
    validate_snapshot(&snapshot).unwrap();
    let mut counter = ByteCounter(0);
    serde_json::to_writer(&mut counter, &Recovery { version: 1, snapshot: &snapshot }).unwrap();
    assert!(counter.0 > SESSION_PAYLOAD_LIMIT * 6 + 4 * 1024 * 1024);
    assert!(counter.0 <= JSON_LIMIT);
}

#[test]
fn old_checkpoints_without_media_still_restore() {
    let dir = TestDir::new();
    checkpoint(&dir.0, &sample("text")).unwrap();
    let text = std::fs::read_to_string(dir.0.join(SESSION_FILE))
        .unwrap()
        .replace(",\"media\":[]", "")
        .replace(",\"media_identity\":[]", "")
        .replace(",\"identity\":0", "");
    std::fs::write(dir.0.join(SESSION_FILE), text).unwrap();
    assert!(restore(&dir.0).unwrap().unwrap().media.is_empty());
}
