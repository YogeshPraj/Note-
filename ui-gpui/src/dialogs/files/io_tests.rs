#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::*;
use std::sync::atomic::AtomicU64;

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!("notepp-picker-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("Picker test cleanup failed: {error}");
        }
    }
}
fn cancellation() -> Cancellation {
    Cancellation(Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)))
}

#[test]
fn scanning_preserves_paths_filters_full_names_and_keeps_folders_navigable() {
    let folder = Folder::new();
    for name in ["report-01.md", "report-1.md", "other.md", "readme"] {
        fs::write(folder.0.join(name), "").unwrap();
    }
    fs::create_dir(folder.0.join("nested")).unwrap();
    let filter = FileFilter::new("Reports", &["report-??.md"]);
    let Scan::Ready(listing) = scan(Some(folder.0.clone()), &filter, &cancellation()).unwrap() else { panic!("unexpected cancellation") };
    assert_eq!(listing.entries.iter().map(|entry| entry.label.as_str()).collect::<Vec<_>>(), ["nested", "report-01.md"]);
    assert_eq!(listing.entries[1].path, folder.0.join("report-01.md"));
    assert!(matches("*.*", "readme"));
    assert!(matches("a*?c", "abbbbbc"));
    assert!(matches("*a", "*ba"));
    assert!(!matches("*.md", "notes.md.bak"));
    assert!(scan(Some(folder.0.join("missing")), &filter, &cancellation()).is_err());
}

#[test]
fn save_requires_explicit_replacement_and_preserves_filter_without_writing() {
    let folder = Folder::new();
    let path = folder.0.join("notes.md");
    fs::write(&path, "Keep this").unwrap();
    assert!(matches!(check(vec![path.clone()], true, 3, None, &cancellation()).unwrap(), Checked::Replace(_)));
    let Checked::Accepted(Response::Saved(Some(selection))) = check(vec![path.clone()], true, 3, Some(&path), &cancellation()).unwrap() else {
        panic!("expected confirmed save selection")
    };
    assert_eq!(selection, FileSelection { path: path.clone(), filter: 3 });
    assert_eq!(fs::read_to_string(path).unwrap(), "Keep this");
    assert!(check(vec![folder.0.clone()], true, 0, None, &cancellation()).is_err());
}

#[test]
fn cancellation_and_multi_file_validation_do_not_return_partial_success() {
    let folder = Folder::new();
    let first = folder.0.join("one.txt");
    let second = folder.0.join("two.txt");
    fs::write(&first, "").unwrap();
    fs::write(&second, "").unwrap();
    let paths = vec![first, second];
    let Checked::Accepted(Response::Files(Some(selected))) = check(paths.clone(), false, 0, None, &cancellation()).unwrap() else {
        panic!("expected multiple selection")
    };
    assert_eq!(selected, paths);
    fs::remove_file(&paths[1]).unwrap();
    assert!(check(paths.clone(), false, 0, None, &cancellation()).is_err());
    let cancel = cancellation();
    cancel.0.store(true, Ordering::Release);
    assert!(matches!(check(paths, false, 0, None, &cancel).unwrap(), Checked::Cancelled));
    assert!(matches!(scan(Some(folder.0.clone()), &FileFilter::new("All", &["*"]), &cancel).unwrap(), Scan::Cancelled));
}

#[cfg(unix)]
#[test]
fn non_unicode_paths_are_not_reconstructed_from_display_labels() {
    use std::{ffi::OsString, os::unix::ffi::OsStringExt};
    let folder = Folder::new();
    let path = folder.0.join(OsString::from_vec(b"note-\xff.md".to_vec()));
    fs::write(&path, "Preserved").unwrap();
    let Scan::Ready(listing) = scan(Some(folder.0.clone()), &FileFilter::new("Markdown", &["*.md"]), &cancellation()).unwrap() else {
        panic!("unexpected cancellation")
    };
    assert_eq!(listing.entries[0].path, path);
    let Checked::Accepted(Response::Files(Some(selected))) = check(vec![listing.entries[0].path.clone()], false, 0, None, &cancellation()).unwrap() else {
        panic!("expected native path selection")
    };
    assert_eq!(selected, [path]);
}
