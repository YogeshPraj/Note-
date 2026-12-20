//! Long work with a progress window. The job runs on a worker thread; if it takes more than a moment a modal window
//! shows how far it got, and its Cancel button asks the job to stop. Use it for anything that would otherwise keep
//! the UI thread busy for longer than a blink.
//!
//! ```ignore
//! let sums = progress::run(&frame, "SHA-256", "Reading the files...", move |p| {
//!     p.set(50, "Half way");
//!     if p.cancelled() { return None; }
//!     Some(42)
//! });
//! ```

use std::sync::Arc;
use std::time::{Duration, Instant};

use wxdragon::prelude::*;

pub use notepp_ui_contract::progress::Progress;

/// How long a job may run before the window appears (short jobs never flash one).
const SHOW_AFTER: Duration = Duration::from_millis(100);

/// Run `job` on a worker thread, with a progress window over `parent` titled `title` while it takes long. Returns the
/// job's result, or None when the user cancelled (the job is waited for either way).
pub fn run<T: Send + 'static>(parent: &impl WxWidget, title: &str, first: &str, job: impl FnOnce(&Progress) -> T + Send + 'static) -> Option<T> {
    let (result, cancelled) = perform(parent, title, first, job);
    (!cancelled).then_some(result)
}

/// Run a committing job and return its actual outcome, including a success committed just before Cancel arrived.
/// The job must check `Progress::cancelled` before its commit and report pre-commit cancellation itself.
pub fn run_to_completion<T: Send + 'static>(parent: &impl WxWidget, title: &str, first: &str, job: impl FnOnce(&Progress) -> T + Send + 'static) -> T {
    perform(parent, title, first, job).0
}

fn perform<T: Send + 'static>(parent: &impl WxWidget, title: &str, first: &str, job: impl FnOnce(&Progress) -> T + Send + 'static) -> (T, bool) {
    let progress = Arc::new(Progress::default());
    progress.set(0, first);
    let worker = progress.clone();
    let handle = std::thread::spawn(move || job(&worker));
    let start = Instant::now();
    while !handle.is_finished() && start.elapsed() < SHOW_AFTER {
        std::thread::sleep(Duration::from_millis(10));
    }
    if !handle.is_finished() {
        let dialog = ProgressDialog::builder(parent, title, first, 100).can_abort().show_elapsed_time().build();
        while !handle.is_finished() {
            let update = progress.snapshot();
            // Kept below the maximum, which would hide the window before the job has returned.
            let at = crate::num::to_i32(update.percent.min(99));
            if !dialog.update(at, Some(&update.text)) {
                progress.request_cancel();
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    let result = handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
    (result, progress.cancelled())
}
