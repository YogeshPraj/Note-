//! A coalesced, owned UI clock whose posted ticks cannot be starved by continuous keyboard input.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;
use wxdragon::prelude::*;

type Callback = Rc<dyn Fn()>;
thread_local! {
    static CALLBACKS: RefCell<BTreeMap<u64, Callback>> = const { RefCell::new(BTreeMap::new()) };
}
static NEXT: AtomicU64 = AtomicU64::new(1);

/// Created and dropped on the UI thread, before its owner is destroyed. Starts paused.
pub struct Clock {
    id: u64,
    control: Option<Sender<bool>>,
    worker: Option<JoinHandle<()>>,
    _ui_thread: std::marker::PhantomData<Rc<()>>,
}

impl std::fmt::Debug for Clock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Clock").field("id", &self.id).finish_non_exhaustive()
    }
}

impl Clock {
    /// Create a paused clock, retaining at most one queued tick. The callback never crosses threads.
    ///
    /// # Errors
    /// The operating system cannot start the wake-up worker.
    pub fn new(owner: Frame, interval: Duration, callback: impl Fn() + 'static) -> io::Result<Self> {
        if interval.is_zero() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "A UI clock interval must be positive"));
        }
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        CALLBACKS.with(|callbacks| {
            callbacks.borrow_mut().insert(
                id,
                Rc::new(move || {
                    if owner.is_valid() {
                        crate::theme::in_window(&owner, &callback);
                    }
                }),
            );
        });
        let (control, receiver) = mpsc::channel();
        match std::thread::Builder::new().name("ui-clock".into()).spawn(move || drive(id, interval, &receiver)) {
            Ok(worker) => Ok(Self { id, control: Some(control), worker: Some(worker), _ui_thread: std::marker::PhantomData }),
            Err(error) => {
                CALLBACKS.with(|callbacks| callbacks.borrow_mut().remove(&id));
                Err(error)
            }
        }
    }

    /// Start ticking.
    ///
    /// # Errors
    /// The wake-up worker has stopped unexpectedly.
    pub fn start(&self) -> io::Result<()> {
        self.control.as_ref().ok_or_else(stopped)?.send(true).map_err(|_| stopped())
    }

    pub fn stop(&self) {
        if self.control.as_ref().is_some_and(|control| control.send(false).is_err()) {
            report("Cannot pause UI clock: its worker has stopped");
        }
    }
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::BrokenPipe, "The UI clock worker has stopped")
}

fn drive(id: u64, interval: Duration, receiver: &mpsc::Receiver<bool>) {
    let queued = Arc::new(AtomicBool::new(false));
    let mut active = false;
    loop {
        let control = if active { receiver.recv_timeout(interval) } else { receiver.recv().map_err(|_| RecvTimeoutError::Disconnected) };
        match control {
            Ok(on) => active = on,
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {
                if queued.swap(true, Ordering::AcqRel) {
                    continue;
                }
                let queued = queued.clone();
                wxdragon::call_after(Box::new(move || {
                    queued.store(false, Ordering::Release);
                    let callback = CALLBACKS.with(|callbacks| callbacks.borrow().get(&id).cloned());
                    if let Some(callback) = callback {
                        callback();
                    }
                }));
                crate::native::wake_callbacks();
            }
        }
    }
}

fn report(message: &str) {
    if let Some(sink) = crate::components::form::PROBLEM_SINK.get() {
        sink(message);
    } else {
        eprintln!("{message}");
    }
}

impl Drop for Clock {
    fn drop(&mut self) {
        CALLBACKS.with(|callbacks| callbacks.borrow_mut().remove(&self.id));
        self.control = None;
        if let Some(worker) = self.worker.take()
            && worker.join().is_err()
        {
            report("UI clock worker panicked during shutdown");
        }
    }
}
