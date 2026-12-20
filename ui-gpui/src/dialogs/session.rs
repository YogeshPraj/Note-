use crate::contract::{
    dialog::{Completion, Response},
    error::{Result, UiError},
};
use gpui::{AnyWindowHandle, App, Global, Subscription};
use std::{
    cell::{Cell, RefCell},
    fmt,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Debug, Default)]
pub(super) struct ModalState(pub(super) Rc<Cell<bool>>);
impl Global for ModalState {}

pub(super) struct Pending {
    completion: RefCell<Option<Completion>>,
    owner: AnyWindowHandle,
    busy: Rc<Cell<bool>>,
    app_busy: Rc<Cell<bool>>,
    pub(super) cancelled: Arc<AtomicBool>,
}

struct Delivery(Option<Completion>);

impl Delivery {
    fn complete(mut self, result: Result<Response>) {
        if let Some(complete) = self.0.take() {
            complete(result);
        }
    }
}

impl Drop for Delivery {
    fn drop(&mut self) {
        if let Some(complete) = self.0.take() {
            complete(Err(UiError::Detached));
        }
    }
}

impl fmt::Debug for Pending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pending").field("owner", &self.owner).finish_non_exhaustive()
    }
}

impl Pending {
    pub(super) fn new(owner: AnyWindowHandle, busy: Rc<Cell<bool>>, app_busy: Rc<Cell<bool>>, complete: Completion) -> Rc<Self> {
        busy.set(true);
        app_busy.set(true);
        Rc::new(Self { completion: RefCell::new(Some(complete)), owner, busy, app_busy, cancelled: Arc::new(AtomicBool::new(false)) })
    }

    pub(super) fn observe_owner(self: &Rc<Self>, cx: &mut App) -> Subscription {
        let pending = self.clone();
        cx.on_window_closed(move |cx, _| {
            if !cx.windows().contains(&pending.owner) {
                pending.finish(Err(UiError::Detached), cx);
            }
        })
    }

    pub(super) fn finish(&self, result: Result<Response>, cx: &mut App) {
        if let Some(complete) = self.completion.borrow_mut().take() {
            self.cancelled.store(true, Ordering::Release);
            self.busy.set(false);
            self.app_busy.set(false);
            let owner = self.owner;
            let delivery = Delivery(Some(complete));
            // Run outside both Kit's root lease and App's mutable borrow.
            cx.spawn(async move |cx| {
                let attached = cx.update(|cx| cx.windows().contains(&owner));
                delivery.complete(if attached { result } else { Err(UiError::Detached) });
            })
            .detach();
        }
    }
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
        if let Some(complete) = self.completion.get_mut().take() {
            self.busy.set(false);
            self.app_busy.set(false);
            complete(Err(UiError::Detached));
        }
    }
}
