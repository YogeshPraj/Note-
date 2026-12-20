//! Moving a media tab between windows (dock <-> float): the same entity and canonical scene, a fresh native host per window.
//! The old host stays alive and untouched until the page has confirmed its latest scene, so a move never loses edits.
use super::{Media, Purpose};
use gpui_kit::{AnyView, App, Context, Entity, Subscription, Window};
use notepp_ui_gpui::{GpuiContext, GpuiWindow};
use std::{io, path::PathBuf, rc::Rc};

impl Media {
    /// Step one of a move: ask the page for its latest scene. The result arrives as `MediaEvent::MoveReady` (the canonical scene now
    /// holds every edit; call `host_view` next) or `MediaEvent::MoveFailed` (timeout, a save in flight, or an unavailable page: the old host
    /// and all state are untouched and the move must not proceed). A tab whose page never started is ready at once.
    pub(crate) fn begin_move(&mut self, cx: &mut Context<Self>) {
        self.move_ready = false;
        self.begin_flush(Purpose::Move, cx);
    }

    /// Step two: make `media` the view of the window it is drawn in, with that window's isolated browser `profile`. The previous native page
    /// is dropped and a fresh one is created on first paint here from the canonical scene. Nothing is re-parented or copied.
    ///
    /// # Errors
    /// `WouldBlock` while a live page has not confirmed its latest scene since its last edit (call `begin_move` and wait for `MoveReady`),
    /// or the native event callback for `owner` cannot be created. On error the old host is untouched.
    pub(crate) fn host_view(media: &Entity<Self>, owner: &GpuiWindow, profile: PathBuf, window: &mut Window, cx: &mut App) -> io::Result<AnyView> {
        if media.read(cx).blocks_move() {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "The page has not confirmed its latest edits; begin the move first."));
        }
        let target = media.downgrade();
        let callback = owner
            .callback(
                &GpuiContext { window, app: cx },
                move |event, context| {
                    target.update(context.app, |view: &mut Self, cx| view.event(event, cx)).map_err(|_| notepp_ui_gpui::contract::error::UiError::Detached)
                },
                Rc::new(|error| eprintln!("Cannot deliver media page event: {error}")),
            )
            .map_err(io::Error::other)?;
        media.update(cx, |view, cx| view.rebind(profile, callback, cx));
        Ok(media.clone().into())
    }

    /// Replace the application's event route (see `Application::bind_media_events`).
    pub(crate) fn set_route(&mut self, route: Subscription) {
        self.route = Some(route);
    }

    /// Final step before a float window or tab goes away, after `begin_move` reported `MoveReady`: drop the native host and the event route
    /// so nothing outlives the window's handle, even if something else keeps this entity alive. The scene stays canonical in Media.
    ///
    /// # Errors
    /// `WouldBlock` while the page has unconfirmed edits; nothing is dropped, so the caller must `begin_move` first and wait for `MoveReady`.
    pub(crate) fn release_host(&mut self, cx: &mut Context<Self>) -> io::Result<()> {
        if self.blocks_move() {
            return Err(io::Error::new(io::ErrorKind::WouldBlock, "The page has not confirmed its latest edits; begin the move first."));
        }
        self.host.release();
        self.route = None;
        self.move_ready = false;
        cx.notify();
        Ok(())
    }

    fn blocks_move(&self) -> bool {
        self.host.binding().is_some() && !self.move_ready
    }

    fn rebind(&mut self, profile: PathBuf, receive: Rc<dyn Fn(crate::platform::webview::Event)>, cx: &mut Context<Self>) {
        self.host.release();
        self.host.rebind(profile, receive);
        self.move_ready = false;
        cx.notify();
    }
}
