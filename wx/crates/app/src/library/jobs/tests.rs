use super::*;
use std::{
    fs,
    sync::atomic::AtomicUsize,
    time::{Duration, Instant},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("notepp-library-ui-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();
        fs::create_dir_all(root.join("Work").join("nested")).unwrap();
        fs::create_dir(root.join("Workshop")).unwrap();
        fs::write(root.join("Work").join("a.md"), "# Alpha\n#rust #work").unwrap();
        fs::write(root.join("Work").join("nested").join("c.md"), "# Gamma\n#rust #work").unwrap();
        fs::write(root.join("Workshop").join("b.md"), "# Beta\n#rust #work").unwrap();
        Self(root)
    }

    fn snapshot(&self) -> Arc<Snapshot> {
        match Worker::scan(self.0.clone()).unwrap().join().unwrap() {
            Output::Scanned(snapshot) => snapshot,
            Output::Found(_) => panic!("a scan must return a snapshot"),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn found(worker: Worker) -> Vec<Row> {
    match worker.join().unwrap() {
        Output::Found(rows) => rows,
        Output::Scanned(_) => panic!("a search must return rows"),
    }
}

#[test]
fn library_worker_search_scopes_folders_by_components_and_combines_filters() {
    let fixture = Fixture::new();
    let snapshot = fixture.snapshot();
    let tags = vec!["#RUST".into(), "work".into()];
    let rows = found(Worker::search(snapshot.clone(), String::new(), tags.clone(), PathBuf::from("Work")).unwrap());
    assert_eq!(rows.len(), 2, "include descendants, not the similarly named Workshop");
    assert!(rows.iter().all(|row| row.path.starts_with(snapshot.root().join("Work"))));
    let rows = found(Worker::search(snapshot.clone(), "alpha".into(), tags, PathBuf::from("Work")).unwrap());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].path, snapshot.root().join("Work").join("a.md"));
    assert!(rows[0].label.contains("Alpha") && rows[0].label.contains("#rust"));
    let rows = found(Worker::search(snapshot, String::new(), vec!["absent".into()], PathBuf::new()).unwrap());
    assert!(rows.is_empty());
}

#[test]
fn library_worker_cancel_rejects_even_a_completed_result() {
    let worker = Worker::start(false, |_| Ok(Output::Found(Vec::new()))).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !worker.finished() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    assert!(worker.finished());
    worker.cancel();
    assert!(matches!(worker.join(), Err(Error::Cancelled)));
}

#[test]
fn library_worker_reports_scan_failure_instead_of_an_empty_success() {
    let fixture = Fixture::new();
    let worker = Worker::scan(fixture.0.join("missing")).unwrap();
    let error = worker.join().unwrap_err().to_string();
    assert!(error.contains("missing") && error.contains("Cannot read library path"));
}
