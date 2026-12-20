//! Running something just after the current event, for work that cannot happen inside the event that asks for it
//! (a window cannot be closed from its own handler; the focus a click hands to a control is set after the handler ran).

use std::cell::RefCell;
use std::collections::VecDeque;

use wxdragon::prelude::*;

type Deferred = (Frame, Box<dyn FnOnce()>);

thread_local! {
    static QUEUE: RefCell<VecDeque<Deferred>> = const { RefCell::new(VecDeque::new()) };
    static TIMER: RefCell<Option<Timer<Frame>>> = const { RefCell::new(None) };
    static STOPPED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Run `f` on the UI thread shortly after the current event has been handled.
pub fn later(owner: &Frame, f: impl FnOnce() + 'static) {
    if STOPPED.with(std::cell::Cell::get) {
        return;
    }
    QUEUE.with(|q| q.borrow_mut().push_back((*owner, Box::new(f))));
    TIMER.with(|timer| {
        let mut timer = timer.borrow_mut();
        timer
            .get_or_insert_with(|| {
                let timer = Timer::new(owner);
                timer.on_tick(|_| run_queued());
                timer
            })
            .start(10, true);
    });
}

fn run_queued() {
    let mut ready = QUEUE.with(|q| std::mem::take(&mut *q.borrow_mut()));
    while let Some((owner, f)) = ready.pop_front() {
        if STOPPED.with(std::cell::Cell::get) {
            break;
        }
        if owner.is_valid() {
            crate::theme::in_window(&owner, f);
        }
    }
}

/// Discard deferred callbacks and destroy their timer before native owners start destruction.
pub fn shutdown() {
    STOPPED.with(|stopped| stopped.set(true));
    QUEUE.with(|queue| queue.borrow_mut().clear());
    TIMER.with(|timer| {
        if let Some(timer) = timer.borrow_mut().take() {
            timer.stop();
        }
    });
}
