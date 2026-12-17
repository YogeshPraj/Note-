use super::*;

fn destination(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("notepp-save-job-{}-{name}.txt", std::process::id()))
}

fn workspace() -> Workspace<FakeSci> {
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    ws.tabs[0].forced_dirty = true;
    ws
}

#[test]
fn background_save_adopts_and_clears_dirty_only_after_successful_completion() {
    let path = destination("success");
    let mut ws = workspace();
    let job = ws.prepare_text_save(&NoUi, Some(path.clone())).unwrap();
    assert!(ws.tabs[0].path.is_none());
    assert!(ws.tabs[0].forced_dirty);
    let (job, result) = std::thread::spawn(move || {
        let result = job.write();
        (job, result)
    })
    .join()
    .unwrap();
    assert!(ws.tabs[0].forced_dirty);
    assert!(ws.complete_text_save(&NoUi, job, result));
    assert_eq!(ws.tabs[0].path.as_ref(), Some(&path));
    assert!(!ws.tabs[0].forced_dirty);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn failed_or_stale_completion_never_renames_or_clears_the_live_document() {
    let mut ws = workspace();
    let job = ws.prepare_text_save(&NoUi, Some(destination("failure"))).unwrap();
    assert!(!ws.complete_text_save(&NoUi, job, Err(std::io::Error::other("disk full"))));
    assert!(ws.tabs[0].path.is_none());
    assert!(ws.tabs[0].forced_dirty);

    let job = ws.prepare_text_save(&NoUi, Some(destination("stale"))).unwrap();
    ws.new_tab();
    ws.tabs[1].forced_dirty = true;
    assert!(!ws.complete_text_save(&NoUi, job, Ok(())));
    assert!(ws.tabs.iter().all(|tab| tab.path.is_none() && tab.forced_dirty));

    let job = ws.prepare_text_save(&NoUi, Some(destination("encoding"))).unwrap();
    ws.tabs[1].enc = doc::Enc::Utf16Le;
    assert!(!ws.complete_text_save(&NoUi, job, Ok(())));
    assert!(ws.tabs[1].forced_dirty);
}

#[test]
fn preparation_preserves_overwrite_and_unsupported_document_guards() {
    let path = destination("external");
    std::fs::write(&path, "externally changed").unwrap();
    let mut ws = workspace();
    ws.tabs[0].path = Some(path.clone());
    ws.tabs[0].disk = None;
    assert!(ws.prepare_text_save(&NoUi, None).is_none());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "externally changed");
    std::fs::remove_file(path).unwrap();

    ws.tabs[0].encrypted = true;
    assert!(ws.prepare_text_save(&NoUi, Some(destination("encrypted"))).is_none());
    ws.tabs[0].encrypted = false;
    ws.new_whiteboard();
    assert!(ws.prepare_text_save(&NoUi, Some(destination("board"))).is_none());
}

#[test]
fn background_whiteboard_save_preserves_the_scene_and_rejects_stale_results() {
    let path = destination("whiteboard");
    let mut ws = workspace();
    ws.new_whiteboard();
    ws.tabs[ws.active].dirty = true;
    let original = ws.tabs[ws.active].content.clone();
    let job = ws.prepare_save(&NoUi, Some(path.clone())).unwrap();
    let (job, result) = std::thread::spawn(move || {
        let result = job.write();
        (job, result)
    })
    .join()
    .unwrap();
    assert!(ws.is_dirty(ws.active));
    assert!(ws.complete_save(&NoUi, job, result));
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert_eq!(ws.tabs[ws.active].path.as_ref(), Some(&path));
    assert!(!ws.is_dirty(ws.active));

    let job = ws.prepare_save(&NoUi, Some(destination("stale-board"))).unwrap();
    ws.tabs[ws.active].content = r#"{"elements":[{"id":"new"}]}"#.into();
    ws.tabs[ws.active].dirty = true;
    assert!(!ws.complete_save(&NoUi, job, Ok(())));
    assert!(ws.is_dirty(ws.active));
    assert_eq!(ws.tabs[ws.active].path.as_ref(), Some(&path));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn word_export_is_not_a_save_and_cancellation_does_not_replace_the_destination() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let path = destination("word").with_extension("docx");
    let mut ws = workspace();
    assert!(ws.prepare_text_save(&NoUi, Some(path.clone())).is_none());
    let job = ws.prepare_save(&NoUi, Some(path.clone())).unwrap();
    let (job, result) = std::thread::spawn(move || {
        let result = job.write();
        (job, result)
    })
    .join()
    .unwrap();
    assert_eq!(ws.complete_write(&NoUi, job, result), Some(SaveOutcome::Exported));
    assert_eq!(ws.exported.as_ref(), Some(&path));
    assert!(ws.tabs[0].path.is_none());
    assert!(ws.is_dirty(0));
    assert!(crate::docx::to_markdown(&std::fs::read(&path).unwrap()).is_ok());

    let original = std::fs::read(&path).unwrap();
    let cancel = AtomicBool::new(true);
    let job = ws.prepare_save(&NoUi, Some(path.clone())).unwrap();
    let result = job.write_with_cancel(&cancel);
    assert_eq!(result.as_ref().unwrap_err().kind(), std::io::ErrorKind::Interrupted);
    assert_eq!(ws.complete_write(&NoUi, job, result), None);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    cancel.store(false, Ordering::Relaxed);

    let job = ws.prepare_save(&NoUi, Some(path.clone())).unwrap();
    let result = job.write_with_cancel(&cancel);
    assert!(!ws.complete_save(&NoUi, job, result), "legacy completion must not treat a Word export as a document save");
    assert!(ws.tabs[0].path.is_none() && ws.is_dirty(0));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn background_image_conversion_retains_editable_scene_and_detects_scene_only_edits() {
    let path = destination("picture").with_extension("jpg");
    let png = crate::image::prepare::png(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
    let mut ws = workspace();
    ws.new_image(crate::image::to_content(&png));
    let scene = r#"{"version":1,"undo":["editable"]}"#.to_string();
    ws.tabs[ws.active].image_scene = Some(scene.clone());
    let job = ws.prepare_save(&NoUi, Some(path.clone())).unwrap();
    let (job, result) = std::thread::spawn(move || {
        let result = job.write();
        (job, result)
    })
    .join()
    .unwrap();
    assert!(ws.complete_save(&NoUi, job, result));
    assert_eq!(::image::guess_format(&std::fs::read(&path).unwrap()).unwrap(), ::image::ImageFormat::Jpeg);
    assert_eq!(ws.tabs[ws.active].image_scene.as_ref(), Some(&scene));
    assert_eq!(ws.tabs[ws.active].content, crate::image::to_content(&png));
    assert!(!ws.is_dirty(ws.active));

    let saved = std::fs::read(&path).unwrap();
    let job = ws.prepare_save(&NoUi, None).unwrap();
    let result = job.write();
    assert!(ws.complete_save(&NoUi, job, result));
    assert_eq!(std::fs::read(&path).unwrap(), saved, "clean JPEG saves must not re-encode lossy output");
    let stamp = ws.tabs[ws.active].disk;
    std::fs::write(&path, "external change").unwrap();
    let job = ws.prepare_save(&NoUi, None).unwrap();
    let result = job.write();
    assert!(ws.complete_save(&NoUi, job, result));
    assert_eq!(ws.tabs[ws.active].disk, stamp, "a no-op save must not adopt an unseen external change");
    assert_eq!(std::fs::read(&path).unwrap(), b"external change");
    ws.tabs[ws.active].dirty = true;
    assert!(ws.prepare_save(&NoUi, None).is_none());

    let job = ws.prepare_save(&NoUi, Some(path.clone())).unwrap();
    let result = job.write();
    ws.tabs[ws.active].image_scene = Some("new editable scene, same pixels".into());
    assert!(!ws.complete_save(&NoUi, job, result));
    assert!(ws.is_dirty(ws.active));
    assert_eq!(ws.tabs[ws.active].path.as_ref(), Some(&path));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn background_image_saves_normalize_paths_and_never_write_invalid_or_cancelled_pixels() {
    let asked = destination("normalized-picture");
    let path = asked.with_extension("png");
    let png = crate::image::prepare::png(1, 1, vec![1, 2, 3, 255]).unwrap();
    let mut ws = workspace();
    ws.new_image(crate::image::to_content(&png));
    let job = ws.prepare_save(&NoUi, Some(asked.clone())).unwrap();
    let result = job.write();
    assert!(ws.complete_save(&NoUi, job, result));
    assert_eq!(ws.tabs[ws.active].path.as_ref(), Some(&path));
    assert_eq!(std::fs::read(&path).unwrap(), png);
    assert!(!asked.exists());
    assert!(ws.prepare_save(&NoUi, Some(asked.clone())).is_none(), "normalizing a new picker name must not silently overwrite an existing PNG");

    ws.tabs[ws.active].content = crate::image::to_content(b"\x89PNG\r\n\x1a\n");
    ws.tabs[ws.active].dirty = true;
    let job = ws.prepare_save(&NoUi, Some(path.clone())).unwrap();
    let result = job.write();
    assert!(result.is_err());
    assert!(!ws.complete_save(&NoUi, job, result));
    assert_eq!(std::fs::read(&path).unwrap(), png);

    ws.tabs[ws.active].content = crate::image::to_content(&png);
    let job = ws.prepare_save(&NoUi, Some(path.clone())).unwrap();
    let result = job.write_with_cancel(&std::sync::atomic::AtomicBool::new(true));
    assert_eq!(result.as_ref().unwrap_err().kind(), std::io::ErrorKind::Interrupted);
    assert!(!ws.complete_save(&NoUi, job, result));
    assert!(ws.is_dirty(ws.active));
    assert_eq!(std::fs::read(&path).unwrap(), png);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn protected_workers_preserve_ciphertext_copy_save_and_profile_guards() {
    let directory = PathBuf::from("target").join(format!("protected-job-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("protected.md");
    let copy = directory.join("copy.docx");
    let (profile, key, _) = crypto::create_profile("synthetic-profile-password").unwrap();
    let mut ws = workspace();
    ws.tabs[0].encrypted = true;
    assert!(ws.prepare_save(&NoUi, Some(path.clone())).is_none(), "locked protection must never fall back to plaintext");
    ws.vault = crypto::Vault { profile: Some(profile.clone()), dek: Some(key.clone()) };
    let job = ws.prepare_save(&NoUi, Some(path.clone())).unwrap();
    let result = std::thread::spawn(move || {
        let result = job.write();
        (job, result)
    })
    .join()
    .unwrap();
    assert!(ws.complete_save(&NoUi, result.0, result.1));
    let bytes = std::fs::read(&path).unwrap();
    let envelope = crypto::parse_envelope(&bytes).unwrap();
    assert_eq!(crypto::decrypt_envelope(&envelope, &key).unwrap(), "");
    ws.tabs[0].forced_dirty = true;
    let job = ws.prepare_copy(&NoUi, copy.clone()).unwrap();
    let result = job.write();
    assert_eq!(ws.complete_write(&NoUi, job, result), Some(SaveOutcome::Exported));
    assert!(ws.is_dirty(0));
    assert_eq!(ws.tabs[0].path.as_ref(), Some(&path));
    assert!(crypto::parse_envelope(&std::fs::read(&copy).unwrap()).is_some(), "protected .docx copies must not export plaintext");
    let job = ws.prepare_save(&NoUi, Some(copy.clone())).unwrap();
    assert!(job.write_with_cancel(&std::sync::atomic::AtomicBool::new(true)).is_err());
    ws.tabs[0].encrypted = false;
    assert_eq!(ws.complete_write(&NoUi, job, Ok(())), None, "changing protection invalidates completion");
    let prepared = PreparedProtectedOpen::from_bytes(path.clone(), &bytes, &key).unwrap();
    ws.vault.lock();
    assert!(matches!(ws.open_prepared_protected(prepared), Err(crate::error::Error::Locked)));
    ws.vault = crypto::Vault { profile: Some(profile), dek: Some(key.clone()) };
    let read_stamp = stamp_of(&path);
    let prepared = PreparedProtectedOpen::from_bytes(path.clone(), &bytes, &key).unwrap().with_disk_stamp(read_stamp);
    std::fs::write(&path, "external change after original read").unwrap();
    ws.tabs[0].path = None;
    ws.open_prepared_protected(prepared).unwrap();
    assert!(ws.is_encrypted());
    assert_eq!(ws.tabs[ws.active].disk, read_stamp);
    assert_ne!(stamp_of(&path), read_stamp);
    let prepared = PreparedProtectedOpen::from_bytes(path.clone(), &bytes, &key).unwrap().with_disk_stamp(read_stamp);
    ws.reload_prepared_protected(prepared, ws.tabs[ws.active].id).unwrap();
    assert_eq!(ws.tabs[ws.active].disk, read_stamp, "delayed reload must not adopt a newer unseen disk stamp");
    let mut damaged = bytes;
    damaged.truncate(damaged.len() / 2);
    assert!(PreparedProtectedOpen::from_bytes(path, &damaged, &key).is_err());
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn plain_save_copy_never_adopts_or_clears_the_source() {
    let mut ws = workspace();
    let path = PathBuf::from("target").join(format!("notepp-copy-{}.txt", std::process::id()));
    let job = ws.prepare_copy(&NoUi, path.clone()).unwrap();
    let result = job.write();
    assert_eq!(ws.complete_write(&NoUi, job, result), Some(SaveOutcome::Exported));
    assert!(ws.tabs[0].path.is_none() && ws.is_dirty(0));
    std::fs::remove_file(path).unwrap();
}

#[test]
fn protected_recovery_authenticates_off_thread_and_keeps_cancelled_or_locked_entries() {
    let mut ws = workspace();
    let mut source = ws.snapshot().unwrap().tabs.remove(0);
    let (profile, key, _) = crypto::create_profile("synthetic recovery password").unwrap();
    source.title = "unsaved synthetic protected tab".into();
    source.encrypted = true;
    source.text = Some(crypto::encrypt_text("unsaved synthetic content", &key, "").unwrap());
    ws.parked.push(source.clone());
    let worker_source = source.clone();
    let worker_key = key.clone();
    let prepared = std::thread::spawn(move || PreparedProtectedRecovery::from_tab(worker_source, &worker_key)).join().unwrap().unwrap();
    assert!(matches!(ws.restore_prepared_protected(prepared), Err(crate::error::Error::Locked)));
    assert_eq!(ws.parked_protected(), [source.clone()]);
    ws.vault = crypto::Vault { profile: Some(profile), dek: Some(key.clone()) };
    let prepared = PreparedProtectedRecovery::from_tab(source.clone(), &key).unwrap();
    ws.restore_prepared_protected(prepared).unwrap();
    assert!(ws.is_encrypted() && ws.is_dirty(ws.active));
    assert!(ws.parked_protected().is_empty());
    let snapshot = ws.snapshot().unwrap();
    assert!(snapshot.tabs.iter().filter(|tab| tab.encrypted).all(|tab| crypto::parse_envelope(tab.text.as_deref().unwrap().as_bytes()).is_some()));
    source.text = Some("damaged protected recovery content".into());
    assert!(PreparedProtectedRecovery::from_tab(source, &key).is_err());
}
