use super::*;
use std::{sync::Arc, thread};

#[test]
fn published_updates_are_bounded_and_do_not_change_older_snapshots() {
    let progress = Progress::default();
    progress.set(42, "Converting");
    let previous = progress.snapshot();
    progress.set(u32::MAX, "Finished");
    assert_eq!(previous, Snapshot { percent: 42, text: "Converting".into() });
    assert_eq!(progress.snapshot(), Snapshot { percent: 100, text: "Finished".into() });
}

#[test]
fn cancellation_is_shared_monotonic_and_does_not_replace_the_last_update() {
    let progress = Arc::new(Progress::default());
    progress.request_cancel();
    let worker = progress.clone();
    thread::spawn(move || {
        assert!(worker.cancelled());
        worker.set(80, "Stopping");
        worker.request_cancel();
        worker.set(100, "Worker finished");
    })
    .join()
    .unwrap();
    assert!(progress.cancelled());
    assert_eq!(progress.snapshot(), Snapshot { percent: 100, text: "Worker finished".into() });
}

#[test]
fn a_renderer_never_observes_a_percentage_from_a_different_description() {
    let progress = Arc::new(Progress::default());
    progress.set(0, "0");
    let worker = progress.clone();
    let producer = thread::spawn(move || {
        for value in 0..10_000_u32 {
            let percent = value % 101;
            worker.set(percent, &percent.to_string());
            thread::yield_now();
        }
    });
    for _ in 0..10_000 {
        let snapshot = progress.snapshot();
        assert_eq!(snapshot.text, snapshot.percent.to_string());
        thread::yield_now();
    }
    producer.join().unwrap();
}
