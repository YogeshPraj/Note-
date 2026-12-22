use super::*;
use std::fs;

struct Tree(PathBuf);

impl Tree {
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("notepp-fif-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("sub")).unwrap();
        Self(root)
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        fs::write(self.0.join(name), bytes).unwrap();
    }

    fn query(&self, find: &str) -> Query {
        Query { root: self.0.clone(), filters: "*.*".into(), recursive: true, hidden: false, opts: Opts { find: find.into(), ..Opts::default() } }
    }
}

impl Drop for Tree {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn idle() -> AtomicBool {
    AtomicBool::new(false)
}

#[test]
fn progress_counts_searched_files_and_hits() {
    let tree = Tree::new("progress");
    tree.write("a.txt", b"needle\nneedle\n");
    tree.write("sub/b.txt", b"needle\n");
    let progress = Progress::default();
    let outcome = run_with(&tree.query("needle"), &idle(), &progress).unwrap();
    assert_eq!(progress.files.load(Ordering::Relaxed), outcome.searched);
    assert_eq!((outcome.searched, progress.hits.load(Ordering::Relaxed)), (2, 3));
}

#[test]
fn finds_hits_with_lines_honoring_filter_recursion_and_hidden() {
    let tree = Tree::new("basic");
    tree.write("a.txt", b"one\nneedle here\n");
    tree.write("a.log", b"needle\n");
    tree.write(".hidden.txt", b"needle\n");
    tree.write("sub/b.txt", b"needle\n");
    let mut query = tree.query("needle");
    query.filters = "*.txt".into();
    let all = run(&query, &idle()).unwrap();
    assert_eq!(all.entries.len(), 2);
    assert_eq!(all.entries.iter().find(|entry| entry.line == 2).map(|entry| entry.preview.as_str()), Some("needle here"));
    query.recursive = false;
    assert_eq!(run(&query, &idle()).unwrap().entries.len(), 1);
    query.hidden = true;
    assert_eq!(run(&query, &idle()).unwrap().entries.len(), 2);
}

#[test]
fn reports_binary_and_oversized_files_instead_of_hiding_them() {
    let tree = Tree::new("skips");
    tree.write("bin.dat", b"needle\0\0");
    let big = vec![b'a'; usize::try_from(MAX_FILE_BYTES).unwrap() + 1];
    tree.write("big.txt", &big);
    let outcome = run(&tree.query("needle"), &idle()).unwrap();
    assert_eq!(outcome.entries, Vec::<Entry>::new());
    assert_eq!(outcome.skipped_total, 2);
    assert!(outcome.summary().contains("2 skipped"));
}

#[test]
fn failures_are_errors_and_not_empty_success() {
    let tree = Tree::new("errors");
    tree.write("a.txt", b"x");
    let mut query = tree.query("(");
    query.opts.regex = true;
    assert!(matches!(run(&query, &idle()), Err(SearchError::Pattern(_))));
    let mut missing = tree.query("x");
    missing.root = tree.0.join("nope");
    assert!(matches!(run(&missing, &idle()), Err(SearchError::Io(..))));
    missing.root = tree.0.join("a.txt");
    assert!(matches!(run(&missing, &idle()), Err(SearchError::NotAFolder(_))));
}

#[test]
fn cancellation_returns_no_partial_success() {
    let tree = Tree::new("cancel");
    tree.write("a.txt", b"needle");
    assert!(matches!(run(&tree.query("needle"), &AtomicBool::new(true)), Err(SearchError::Cancelled)));
}

#[test]
fn hit_limit_marks_the_outcome_truncated() {
    let tree = Tree::new("cap");
    tree.write("a.txt", "x\n".repeat(MAX_HITS + 10).as_bytes());
    let outcome = run(&tree.query("x"), &idle()).unwrap();
    assert_eq!(outcome.entries.len(), MAX_HITS);
    assert!(outcome.truncated);
}

#[test]
fn a_folder_exclusion_skips_that_folder() {
    let tree = Tree::new("exclude");
    tree.write("a.txt", b"needle\n");
    tree.write("sub/b.txt", b"needle\n");
    let mut query = tree.query("needle");
    query.filters = "*.txt;!\\sub".into();
    assert_eq!(run(&query, &idle()).unwrap().entries.len(), 1);
}
