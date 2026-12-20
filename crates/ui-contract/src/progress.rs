//! Worker progress and cooperative cancellation, with no window or runtime ownership.

use std::sync::{
    Mutex, PoisonError,
    atomic::{AtomicBool, Ordering},
};

/// One coherent update, owned by the renderer rather than borrowed from the worker.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub percent: u32,
    pub text: String,
}

/// A task's shared state. Create a fresh instance per task and share it with `Arc` when needed.
#[derive(Debug, Default)]
pub struct Progress {
    state: Mutex<Snapshot>,
    cancel: AtomicBool,
}

impl Progress {
    /// Publish a percentage (clamped to 100) and its matching description together.
    pub fn set(&self, percent: u32, text: &str) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.percent = percent.min(100);
        text.clone_into(&mut state.text);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Ask the worker to stop. Requests are idempotent and subsequent updates cannot clear them.
    pub fn request_cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Has cancellation been requested? The job's result, not this flag, determines whether a write committed.
    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests;
