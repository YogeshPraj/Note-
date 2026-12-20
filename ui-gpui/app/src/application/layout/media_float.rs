//! Moving a media page (picture or whiteboard) between the tab strip and its own window. The same `Media` entity and canonical scene
//! are shown in both; each window gets a fresh native host. The page first confirms its latest scene (`begin_move`), and only on
//! `MoveReady` does the target window take over, so a failed move changes nothing and no edit is lost.
use crate::{
    application::Application,
    media::{Media, MediaEvent},
};
use gpui_kit::{Context, Entity, Subscription, Window};
use notepp_core::session::FloatRect;

/// Where a media page is going.
#[derive(Clone, Copy, Debug)]
pub(in crate::application) enum Target {
    Float(FloatRect),
    Strip,
}

/// A move waiting for the page's scene confirmation; the subscription ends with it.
pub(in crate::application) struct PendingMove {
    target: Target,
    _subscription: Subscription,
}

impl std::fmt::Debug for PendingMove {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingMove").field("target", &self.target).finish_non_exhaustive()
    }
}

impl Application {
    /// Step one of a move; the rest runs when the page reports `MoveReady` (or reverts on `MoveFailed`).
    pub(super) fn media_move(&mut self, id: u64, media: &Entity<Media>, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        let subscription = cx.subscribe_in(media, window, move |app, _, event, window, cx| match event {
            MediaEvent::MoveReady => app.media_move_ready(id, window, cx),
            MediaEvent::MoveFailed(_) => app.media_move_failed(id, cx),
            _ => {}
        });
        if !bench.update(cx, |bench, _| bench.add_move(id, PendingMove { target, _subscription: subscription })) {
            self.report("The page is already moving to another window.", cx);
            return;
        }
        media.update(cx, Media::begin_move);
    }

    fn media_move_ready(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.bench(cx).and_then(|bench| bench.update(cx, |bench, _| bench.take_move(id))) else { return };
        match pending.target {
            Target::Float(rect) => self.spawn_float(id, rect, window, cx),
            Target::Strip => self.media_to_strip(id, window, cx),
        }
    }

    /// The page keeps its old host and window; the application already reported the failure.
    fn media_move_failed(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(pending) = self.bench(cx).and_then(|bench| bench.update(cx, |bench, _| bench.take_move(id))) else { return };
        if matches!(pending.target, Target::Float(_)) {
            self.layout.restore(id);
            self.sync(cx);
        }
    }

    /// Dock Back of a floating media page: the main window takes the page over, then the float window closes.
    fn media_to_strip(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if self.off_main(window, id, Self::media_to_strip, cx) {
            return;
        }
        let (Some(media), Some(owner)) = (self.media_entity(id, cx), self.owner.clone()) else {
            self.report("The page cannot return to the tab strip: its window owner is missing.", cx);
            return;
        };
        match Media::host_view(&media, &owner, self.session_dir.clone(), window, cx) {
            Ok(_) => {
                Self::bind_media_events(&media, window, cx);
                self.layout.restore(id);
                self.close_float(id, cx);
                if let Some(index) = self.page_index_of(id, cx) {
                    self.select(index, window, cx);
                }
            }
            Err(error) => self.report(format!("The page cannot return to the tab strip: {error}"), cx),
        }
    }
}
