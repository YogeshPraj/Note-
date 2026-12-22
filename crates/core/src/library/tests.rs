use std::{fs, path::PathBuf, sync::atomic::Ordering};

use super::*;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("notepp-library-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn write(&self, path: &str, bytes: impl AsRef<[u8]>) {
        fs::write(self.0.join(path), bytes).unwrap();
    }

    fn library(&self) -> Library {
        Library::open(&self.0).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn discovery_preserves_paths_bytes_empty_folders_and_markdown_metadata() {
    let fixture = Fixture::new();
    fs::create_dir(fixture.0.join("Empty")).unwrap();
    fs::create_dir(fixture.0.join(".private")).unwrap();
    fixture.write(".private/secret.md", "secret");
    fixture.write("ignored.txt", "not a note");
    let source = "---\r\ntags: [frontmatter]\r\n---\r\n# Café **日本語**\r\n#Rust #rust #研究\r\nC**#sharp** `#inline`\r\n~~~\r\n#code\r\n~~~\n";
    fixture.write("MixedCase.MD", source);
    fixture.write("Other.markdown", "# Other\n#Rust #second");
    let snapshot = fixture.library().snapshot(&Progress::default()).unwrap();
    assert_eq!(snapshot.folders(), &[PathBuf::from("Empty")]);
    assert_eq!(snapshot.notes().len(), 2);
    let note = &snapshot.notes()[0];
    assert_eq!(note.path, PathBuf::from("MixedCase.MD"));
    assert_eq!(note.title, "Café 日本語");
    assert_eq!(note.tags, ["rust", "研究"]);
    assert_eq!(fs::read(fixture.0.join("MixedCase.MD")).unwrap(), source.as_bytes());
    let tags = vec!["#RUST".into(), "研究".into()];
    assert_eq!(snapshot.search("CAFÉ 日本語 mixedcase", &tags, &Progress::default()).unwrap().len(), 1);
    assert!(snapshot.search("café", &["second".into()], &Progress::default()).unwrap().is_empty());
}

#[test]
fn refresh_observes_same_size_edits_renames_and_deletions_without_writing() {
    let fixture = Fixture::new();
    fixture.write("First.md", "oldword");
    let library = fixture.library();
    let old = library.snapshot(&Progress::default()).unwrap();
    let timestamp = fs::metadata(fixture.0.join("First.md")).unwrap().modified().unwrap();
    fixture.write("First.md", "newword");
    fs::File::options().write(true).open(fixture.0.join("First.md")).unwrap().set_times(fs::FileTimes::new().set_modified(timestamp)).unwrap();
    let fresh = library.snapshot(&Progress::default()).unwrap();
    assert!(fresh.search("oldword", &[], &Progress::default()).unwrap().is_empty());
    assert_eq!(fresh.search("newword", &[], &Progress::default()).unwrap().len(), 1);
    assert_eq!(old.search("oldword", &[], &Progress::default()).unwrap().len(), 1);
    fs::rename(fixture.0.join("First.md"), fixture.0.join("Renamed.md")).unwrap();
    let renamed = library.snapshot(&Progress::default()).unwrap();
    assert_eq!(renamed.notes()[0].path, PathBuf::from("Renamed.md"));
    fs::remove_file(fixture.0.join("Renamed.md")).unwrap();
    assert!(library.snapshot(&Progress::default()).unwrap().notes().is_empty());
    assert_eq!(fs::read_dir(&fixture.0).unwrap().count(), 0, "discovery must not create cache or configuration files");
}

#[test]
fn invalid_utf8_fails_refresh_instead_of_reporting_cached_content_as_current() {
    let fixture = Fixture::new();
    fixture.write("note.md", "oldword");
    let library = fixture.library();
    assert_eq!(library.snapshot(&Progress::default()).unwrap().notes().len(), 1);
    fixture.write("note.md", [0xff, 0xfe, 0x41, 0x00]);
    let error = library.snapshot(&Progress::default()).unwrap_err();
    assert!(matches!(error, Error::Corrupt(_)));
    assert!(error.to_string().contains("note.md"));
    assert_eq!(fs::read(fixture.0.join("note.md")).unwrap(), [0xff, 0xfe, 0x41, 0x00]);
}

#[test]
fn cancellation_and_missing_paths_are_explicit_even_for_empty_results() {
    let fixture = Fixture::new();
    let library = fixture.library();
    let cancelled = Progress::default();
    cancelled.cancel.store(true, Ordering::Relaxed);
    assert_eq!(library.snapshot(&cancelled).unwrap_err(), Error::Cancelled);
    let empty = library.snapshot(&Progress::default()).unwrap();
    assert_eq!(empty.search("", &[], &cancelled).unwrap_err(), Error::Cancelled);
    assert!(Library::open(&fixture.0.join("missing")).is_err());
    fixture.write("file.md", "");
    assert!(Library::open(&fixture.0.join("file.md")).is_err());
    fs::remove_file(fixture.0.join("file.md")).unwrap();
    fs::remove_dir(&fixture.0).unwrap();
    assert!(library.snapshot(&Progress::default()).is_err());
    fs::create_dir(&fixture.0).unwrap();
}

#[test]
fn editor_limits_use_utf8_bytes_and_accept_exact_boundaries() {
    let fixture = Fixture::new();
    let library = fixture.library();
    fixture.write("note.md", "é".repeat(MAX_LINE_BYTES / 2));
    assert_eq!(library.snapshot(&Progress::default()).unwrap().notes().len(), 1);
    fixture.write("note.md", "é".repeat(MAX_LINE_BYTES / 2) + "x");
    assert!(library.snapshot(&Progress::default()).unwrap_err().to_string().contains("64 KiB"));
    let line = "x".repeat(MAX_LINE_BYTES - 1) + "\n";
    fixture.write("note.md", line.repeat(MAX_FILE_BYTES / MAX_LINE_BYTES));
    assert_eq!(library.snapshot(&Progress::default()).unwrap().notes().len(), 1);
    fixture.write("note.md", line.repeat(MAX_FILE_BYTES / MAX_LINE_BYTES) + "x");
    assert!(library.snapshot(&Progress::default()).unwrap_err().to_string().contains("8 MiB"));
}

#[cfg(unix)]
#[test]
fn distinct_case_paths_and_symlink_exclusion() {
    let fixture = Fixture::new();
    fixture.write("Case.md", "upper");
    fixture.write("case.md", "lower");
    std::os::unix::fs::symlink(&fixture.0, fixture.0.join("loop")).unwrap();
    std::os::unix::fs::symlink(fixture.0.join("case.md"), fixture.0.join("alias.md")).unwrap();
    let snapshot = fixture.library().snapshot(&Progress::default()).unwrap();
    let upper = fs::read(fixture.0.join("Case.md")).unwrap();
    let lower = fs::read(fixture.0.join("case.md")).unwrap();
    let expected = if upper == lower { 1 } else { 2 };
    assert_eq!(snapshot.notes().len(), expected);
}

#[test]
fn note_limit_reports_overflow_instead_of_truncating_the_library() {
    let fixture = Fixture::new();
    for i in 0..MAX_NOTES {
        fixture.write(&format!("{i:05}.md"), "");
    }
    let library = fixture.library();
    assert_eq!(library.snapshot(&Progress::default()).unwrap().notes().len(), MAX_NOTES);
    fixture.write("overflow.md", "");
    let error = library.snapshot(&Progress::default()).unwrap_err();
    assert!(error.to_string().contains("overflow.md"));
    assert!(error.to_string().contains("8000"));
}

#[test]
fn roots_keep_their_ordinary_drive_spelling() {
    if cfg!(windows) {
        assert_eq!(plain(PathBuf::from(r"\\?\C:\notes")), PathBuf::from(r"C:\notes"));
        assert_eq!(plain(PathBuf::from(r"\\?\UNC\server\share")), PathBuf::from(r"\\?\UNC\server\share"));
        let long = format!(r"\\?\C:\{}", "a".repeat(300));
        assert_eq!(plain(PathBuf::from(&long)), PathBuf::from(long));
    }
    assert_eq!(plain(PathBuf::from("/home/notes")), PathBuf::from("/home/notes"));
}
