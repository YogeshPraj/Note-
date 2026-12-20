//! Blocking file-system and shell work for the native commands runs on the background executor, so a slow or
//! unreachable network path never freezes the window. The application is held weakly while the work runs.

use gpui_kit::{AppContext, Context, Window};

use crate::application::Application;

impl Application {
    /// Run `work` off the UI thread, then hand its result to `done` on the UI thread unless the application is gone.
    pub(super) fn native_offload<T, W, D>(work: W, done: D, window: &mut Window, cx: &mut Context<Self>)
    where
        T: Send + 'static,
        W: FnOnce() -> T + Send + 'static,
        D: FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    {
        let job = cx.background_spawn(async move { work() });
        cx.spawn_in(window, async move |entity, cx| {
            let result = job.await;
            let delivered = cx.update(|window, cx| entity.update(cx, |app, cx| done(app, result, window, cx)));
            if let Err(error) = delivered {
                eprintln!("Cannot deliver a background result: {error}");
            }
        })
        .detach();
    }
}
