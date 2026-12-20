#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::*;
use notepp_core::crypto;
use std::sync::atomic::AtomicU64;

struct Dir(PathBuf);

impl Dir {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("storage-test-data").join(format!(
            "life-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        let _ = std::fs::remove_dir(self.0.parent().unwrap());
    }
}

fn key() -> crypto::Dek {
    crypto::create_profile("correct horse").unwrap().1
}

fn protected_document(text: &str, dirty: bool, baseline: Option<Vec<u8>>) -> Document {
    let meta = TabMeta { protected: true, ..TabMeta::default() };
    Document { path: Some(PathBuf::from("secret.txt")), text: text.into(), encoding: "utf8".into(), dirty, baseline, meta, identity: 0 }
}

#[test]
fn protected_files_are_encrypted_on_disk_and_need_the_right_key() {
    let dir = Dir::new();
    let path = dir.0.join("secret.txt");
    let dek = key();
    let cancel = AtomicBool::new(false);
    let bytes = save_protected(&path, "top secret line", &dek, None, &cancel).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
    assert!(!String::from_utf8_lossy(&bytes).contains("top secret"));
    assert!(matches!(load_any(&path, None, &cancel).unwrap(), Opened::Locked { .. }));
    match load_any(&path, Some(&dek), &cancel).unwrap() {
        Opened::Protected(loaded) => assert_eq!((loaded.text.as_str(), loaded.bytes), ("top secret line", bytes.clone())),
        other => panic!("unexpected {other:?}"),
    }
    let other = key();
    assert_eq!(load_any(&path, Some(&other), &cancel).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    let stale = save_protected(&path, "x", &dek, Some(b"stale baseline"), &cancel);
    assert!(stale.is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes);
}

#[test]
fn recovery_never_holds_protected_plaintext() {
    let dek = key();
    let mut snapshot = Snapshot {
        documents: vec![protected_document("plain words", true, None)],
        active: 0,
        lists: Lists::default(),
        media: Vec::new(),
        media_identity: Vec::new(),
        next_identity: 0,
    };
    assert!(validate_snapshot(&snapshot).is_err(), "an unsealed protected document must be refused");
    assert_eq!(seal(&mut snapshot.clone(), None).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    seal(&mut snapshot, Some(&dek)).unwrap();
    assert!(!snapshot.documents[0].text.contains("plain words"));
    validate_snapshot(&snapshot).unwrap();
    let profile = Dir::new();
    checkpoint(&profile.0, &snapshot).unwrap();
    let mut restored = restore(&profile.0).unwrap().unwrap();
    assert!(restored.documents[0].meta.protected);
    unseal(&mut restored.documents[0], &dek).unwrap();
    assert_eq!(restored.documents[0].text, "plain words");
}

#[test]
fn a_clean_protected_document_is_sealed_from_its_disk_bytes_without_the_key() {
    let dir = Dir::new();
    let path = dir.0.join("secret.txt");
    let dek = key();
    let bytes = save_protected(&path, "kept", &dek, None, &AtomicBool::new(false)).unwrap();
    let mut snapshot = Snapshot {
        documents: vec![protected_document("kept", false, Some(bytes.clone()))],
        active: 0,
        lists: Lists::default(),
        media: Vec::new(),
        media_identity: Vec::new(),
        next_identity: 0,
    };
    seal(&mut snapshot, None).unwrap();
    assert_eq!(snapshot.documents[0].text.as_bytes(), bytes.as_slice());
}

#[test]
fn lists_and_tab_metadata_round_trip_and_are_bounded() {
    let profile = Dir::new();
    let mut snapshot = Snapshot {
        documents: vec![protected_document("", false, None)],
        active: 0,
        lists: Lists::default(),
        media: Vec::new(),
        media_identity: Vec::new(),
        next_identity: 0,
    };
    snapshot.documents[0].meta = TabMeta { pinned: true, favourite: true, color: Some([1, 2, 3]), eol: "lf".into(), protected: false };
    snapshot.lists = Lists::from_paths(&[PathBuf::from("a.txt")], &[PathBuf::from("b.txt")], &[PathBuf::from("c.txt")]);
    checkpoint(&profile.0, &snapshot).unwrap();
    let restored = restore(&profile.0).unwrap().unwrap();
    assert_eq!(restored.documents[0].meta, snapshot.documents[0].meta);
    assert_eq!(Lists::paths(&restored.lists.closed), vec![PathBuf::from("c.txt")]);
    snapshot.lists.recent = (0..11).map(|i| meta::Entry { path: Some(PathBuf::from(format!("{i}.txt"))) }).collect();
    assert!(validate_snapshot(&snapshot).is_err());
    snapshot.lists = Lists::default();
    snapshot.documents[0].meta.eol = "bogus".into();
    assert!(validate_snapshot(&snapshot).is_err());
}

#[test]
fn save_copy_needs_approval_to_replace_and_keeps_the_original_on_cancel() {
    let dir = Dir::new();
    let path = dir.0.join("copy.txt");
    let cancel = AtomicBool::new(false);
    save_copy(&path, "one", Enc::Utf8, false, &cancel).unwrap();
    assert_eq!(save_copy(&path, "two", Enc::Utf8, false, &cancel).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&path).unwrap(), b"one");
    let cancelled = AtomicBool::new(true);
    assert_eq!(save_copy(&path, "two", Enc::Utf8, true, &cancelled).unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert_eq!(std::fs::read(&path).unwrap(), b"one");
    save_copy(&path, "two", Enc::Utf8, true, &cancel).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"two");
}

#[test]
fn disk_identity_and_forced_reload_report_changes_and_refuse_lossy_decoding() {
    let dir = Dir::new();
    let path = dir.0.join("note.txt");
    let cancel = AtomicBool::new(false);
    assert_eq!(inspect(&path, Some(b"a"), &cancel).unwrap(), DiskState::Missing);
    std::fs::write(&path, b"a").unwrap();
    assert_eq!(inspect(&path, Some(b"a"), &cancel).unwrap(), DiskState::Unchanged);
    assert_eq!(inspect(&path, Some(b"b"), &cancel).unwrap(), DiskState::Modified);
    assert_eq!(inspect(&path, None, &cancel).unwrap(), DiskState::Modified);
    std::fs::write(&path, [0x93, b'h', b'i', 0x94]).unwrap();
    let loaded = reload(&path, Some(Enc::Ansi), &cancel).unwrap();
    assert_eq!((loaded.text.as_str(), loaded.encoding), ("\u{201c}hi\u{201d}", Enc::Ansi));
    assert!(reload(&path, Some(Enc::Utf8), &cancel).is_err());
    assert!(check_convert("\u{20ac}\u{4e2d}", Enc::Ansi).is_err());
    check_convert("plain", Enc::Ansi).unwrap();
}

#[test]
fn tab_identities_survive_a_checkpoint_and_mismatched_media_identities_are_refused() {
    let profile = Dir::new();
    let mut snapshot = plain();
    snapshot.documents[0].identity = 41;
    snapshot.media = vec![crate::media::Recovery {
        kind: crate::media::Kind::Whiteboard,
        title: "Board".into(),
        path: None,
        content: "{\"elements\":[]}".into(),
        dirty: true,
        protected: false,
        sealed: None,
        meta: TabMeta::default(),
    }];
    snapshot.media_identity = vec![42];
    checkpoint(&profile.0, &snapshot).unwrap();
    let restored = restore(&profile.0).unwrap().unwrap();
    assert_eq!((restored.documents[0].identity, restored.media_identity), (41, vec![42]));
    snapshot.media_identity = vec![1, 2];
    assert!(validate_snapshot(&snapshot).is_err());
}

fn plain() -> Snapshot {
    let mut snapshot = Snapshot {
        documents: vec![protected_document("text", false, None)],
        active: 0,
        lists: Lists::default(),
        media: Vec::new(),
        media_identity: Vec::new(),
        next_identity: 0,
    };
    snapshot.documents[0].meta = TabMeta::default();
    snapshot
}

fn board(content: &str, dirty: bool) -> crate::media::Recovery {
    crate::media::Recovery {
        kind: crate::media::Kind::Whiteboard,
        title: "Board".into(),
        path: None,
        content: content.into(),
        dirty,
        protected: false,
        sealed: None,
        meta: TabMeta::default(),
    }
}

#[test]
fn media_tabs_round_trip_through_a_checkpoint() {
    let dir = Dir::new();
    let mut snapshot = plain();
    snapshot.media = vec![board("{\"elements\":[]}", true), board("{}", false)];
    checkpoint(&dir.0, &snapshot).unwrap();
    let restored = restore(&dir.0).unwrap().unwrap();
    assert_eq!(restored.media.len(), 2);
    assert!(restored.media[0].dirty && !restored.media[1].dirty);
}

#[test]
fn a_large_clean_tab_is_a_path_reference_even_when_protected_but_a_dirty_one_never_is() {
    let dir = Dir::new();
    let mut snapshot = plain();
    let reference = |dirty, protected| crate::media::Recovery { path: Some("big.nwb".into()), protected, ..board("", dirty) };
    snapshot.media = vec![reference(false, true), reference(false, false)];
    checkpoint(&dir.0, &snapshot).unwrap();
    let restored = restore(&dir.0).unwrap().unwrap();
    assert!(restored.media[0].protected && restored.media.iter().all(|media| media.content.is_empty() && media.sealed.is_none()));
    snapshot.media = vec![reference(true, true)];
    assert!(validate_snapshot(&snapshot).is_err());
}

#[test]
fn invalid_media_payloads_refuse_the_whole_checkpoint() {
    let dir = Dir::new();
    let mut snapshot = plain();
    snapshot.media = vec![board("not a scene", true)];
    assert!(checkpoint(&dir.0, &snapshot).is_err());
    assert!(restore(&dir.0).unwrap().is_none(), "nothing was written");
}
