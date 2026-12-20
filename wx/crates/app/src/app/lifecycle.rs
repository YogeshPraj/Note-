//! Stop producers before releasing documents, pages and their native owner windows.

use super::*;

#[derive(Default)]
pub(super) struct State {
    pub(super) closing: bool,
    pub(super) timers: Vec<Timer<Frame>>,
    pub(super) clocks: Vec<crate::widgets::clock::Clock>,
    pub(super) _checker: Option<SingleInstanceChecker>,
    pub(super) editing: Vec<(u64, bool)>,
}

impl App {
    pub(super) fn freeze_for_close(&mut self, frozen: bool) {
        if frozen {
            self.lifecycle.editing = self.ws.freeze_editing();
        } else {
            self.ws.thaw_editing(&std::mem::take(&mut self.lifecycle.editing));
        }
        self.frame.enable(!frozen);
        for window in &self.float_windows {
            window.set_enabled(!frozen);
        }
    }

    pub(crate) fn keep_timer(&mut self, timer: Timer<Frame>) {
        self.lifecycle.timers.push(timer);
    }
}

pub(super) fn request_close(shared: &Shared, frame: Frame, forced: bool, pending: &Rc<std::cell::Cell<Option<bool>>>) {
    let Ok(mut app) = shared.try_borrow_mut() else {
        trace(0, "Close deferred: a document operation is still active");
        let previous = pending.replace(Some(forced || pending.get().unwrap_or(false)));
        if previous.is_none() {
            let pending = pending.clone();
            crate::widgets::defer::later(&frame, move || {
                let forced = pending.take().unwrap_or(false);
                if frame.is_valid() {
                    frame.close(forced);
                }
            });
        }
        return;
    };
    if app.lifecycle.closing {
        return;
    }
    app.lifecycle.closing = true;
    app.freeze_for_close(true);
    let kept = app.save_session();
    let lost = app.ws.unrecoverable(kept);
    drop(app);
    if crate::tray::wanted(!forced) && crate::tray::hide(shared, &frame) {
        let mut app = shared.borrow_mut();
        app.lifecycle.closing = false;
        app.freeze_for_close(false);
        return;
    }
    if !confirm_loss(frame, &lost, forced) {
        let mut app = shared.borrow_mut();
        app.lifecycle.closing = false;
        app.freeze_for_close(false);
        crate::tray::cancel_quit();
        return;
    }
    let shared = shared.clone();
    crate::widgets::defer::later(&frame, move || finish(&shared));
}

fn confirm_loss(frame: Frame, lost: &[String], forced: bool) -> bool {
    if lost.is_empty() || forced {
        return true;
    }
    let names = lost.iter().map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(", ");
    let message = format!("These have unsaved changes that cannot be kept for next time: {names}.\n\nExit and lose them?");
    crate::widgets::ask::yes_no(&frame, "Note++", &message, false)
}

pub(super) fn finish(shared: &Shared) {
    let mut app = shared.borrow_mut();
    app.lifecycle.closing = true;
    for timer in app.lifecycle.timers.drain(..) {
        timer.stop();
    }
    app.lifecycle.clocks.clear();
    crate::hotkey::stop();
    app.recovery_shutdown();
    app.mcp_shutdown();
    app.in_files_cancel();
    if let Err(error) = app.library.shutdown() {
        app.ui.error(&error.to_string());
    }
    app.ui.toasts.clear();
    crate::widgets::popup_menu::close_all();
    crate::widgets::defer::shutdown();
    app.ws.release_documents();
    for page in [&app.wbv, &app.imgv, &app.view] {
        page.shutdown();
    }
    for page in app.dock_panes.pages.iter().flatten() {
        page.page.shutdown();
    }
    for window in app.float_windows.drain(..) {
        window.shutdown();
    }
    crate::tray::shutdown();
    crate::widgets::native::quiesce(&app.frame);
    trace(0, "shutdown: producers stopped; documents released; pages detached");
    app.frame.destroy();
}
