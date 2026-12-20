// Modified by Longbridge for gpui-fast; extracted for Note++ portable regression tests.
//! Coalesced per-window frame requests and the worker wakeup.
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct FrameWake {
    pending: parking_lot::Mutex<bool>,
    changed: parking_lot::Condvar,
}

impl FrameWake {
    pub(crate) fn request(&self) {
        *self.pending.lock() = true;
        self.changed.notify_all();
    }

    pub(crate) fn wait(&self, stopped: &AtomicBool, device_notifications: bool) -> bool {
        let mut pending = self.pending.lock();
        while !*pending && !stopped.load(Ordering::Acquire) {
            if device_notifications {
                self.changed.wait(&mut pending);
            } else if self.changed.wait_for(&mut pending, Duration::from_secs(1)).timed_out() {
                break;
            }
        }
        if stopped.load(Ordering::Acquire) {
            return false;
        }
        *pending = false;
        true
    }
}

pub(crate) struct FrameRequest {
    pending: AtomicBool,
    wake: Arc<FrameWake>,
}

impl FrameRequest {
    pub(crate) fn new(wake: Arc<FrameWake>) -> Self {
        Self { pending: AtomicBool::new(false), wake }
    }

    pub(crate) fn request(&self) {
        // A hidden window may retain its frame request after the worker consumes the wake.
        self.pending.store(true, Ordering::Release);
        self.wake.request();
    }

    pub(crate) fn start(&self) {
        self.pending.store(true, Ordering::Release);
        self.wake.request();
    }

    pub(crate) fn take(&self) -> bool {
        self.pending.swap(false, Ordering::AcqRel)
    }
}

#[cfg(test)]
mod tests {
    use super::{FrameRequest, FrameWake};
    use std::{
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread,
        time::Duration,
    };

    #[test]
    fn window_registration_schedules_initial_frame() {
        for (requested, consumed) in [(false, false), (true, false), (true, true)] {
            let wake = Arc::new(FrameWake::default());
            let request = FrameRequest::new(wake.clone());
            if requested {
                request.request();
                assert!(wake.wait(&AtomicBool::new(false), true));
            }
            if consumed {
                assert!(request.take());
            }
            request.start();
            assert!(*wake.pending.lock());
            assert!(wake.wait(&AtomicBool::new(false), true));
            assert!(request.take());
            assert!(!request.take());
            assert!(!*wake.pending.lock());
        }
    }

    #[test]
    fn requests_coalesce_without_invalidating_other_windows() {
        let wake = Arc::new(FrameWake::default());
        let first = FrameRequest::new(wake.clone());
        let second = FrameRequest::new(wake.clone());
        first.request();
        first.request();
        assert!(first.take());
        assert!(!first.take());
        assert!(!second.take());
        assert!(wake.wait(&AtomicBool::new(false), true));
        assert!(!*wake.pending.lock());
    }

    #[test]
    fn a_repeated_pending_request_rearms_a_worker_that_skipped_a_hidden_window() {
        let wake = Arc::new(FrameWake::default());
        let request = FrameRequest::new(wake.clone());
        request.request();
        assert!(wake.wait(&AtomicBool::new(false), true));
        request.request();
        assert!(*wake.pending.lock());
        assert!(request.take());
        assert!(!request.take());
    }

    #[test]
    fn stop_wakes_a_sleeping_worker() {
        let wake = Arc::new(FrameWake::default());
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let worker = {
            let wake = wake.clone();
            let stop = stop.clone();
            thread::spawn(move || tx.send(wake.wait(&stop, true)).unwrap())
        };
        assert!(matches!(rx.recv_timeout(Duration::from_millis(20)), Err(mpsc::RecvTimeoutError::Timeout)));
        stop.store(true, Ordering::Release);
        wake.request();
        assert!(!rx.recv_timeout(Duration::from_secs(2)).unwrap());
        worker.join().unwrap();
    }

    #[test]
    fn replacement_worker_cannot_consume_the_old_workers_stop() {
        let wake = Arc::new(FrameWake::default());
        let old_stop = Arc::new(AtomicBool::new(false));
        let new_stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel();
        let workers = [(true, old_stop.clone()), (false, new_stop)].map(|(old, stop)| {
            let wake = wake.clone();
            let tx = tx.clone();
            thread::spawn(move || tx.send((old, wake.wait(&stop, true))).unwrap())
        });
        old_stop.store(true, Ordering::Release);
        wake.request();
        let mut results = [rx.recv_timeout(Duration::from_secs(2)).unwrap(), rx.recv_timeout(Duration::from_secs(2)).unwrap()];
        results.sort_by_key(|(old, _)| *old);
        assert_eq!(results, [(false, true), (true, false)]);
        for worker in workers {
            worker.join().unwrap();
        }
    }
}
