//! Layout persistence: `layout.json` is read once after the documents are restored and rewritten, off the UI thread and
//! debounced, whenever the placement or the workspace folder changes. The final state is flushed at exit.
use super::{bench::Workbench, host::State};
use crate::application::{
    Application,
    layout::{
        clamp_float,
        store::{self, DocKey, SavedModes, StoreError, Stored},
    },
};
use gpui_kit::{AppContext as _, Context, Entity, Window};
use notepp_core::session::FloatRect;
use std::time::Duration;

const DEBOUNCE: Duration = Duration::from_millis(600);

impl State {
    fn captured(&self, stored: &Stored) -> bool {
        self.saved.as_ref() == Some(stored)
    }
}

fn rect_of(window: &Window) -> FloatRect {
    let bounds = window.bounds();
    let whole = |pixels: gpui_kit::Pixels| crate::platform::pixel_integer(f32::from(pixels));
    FloatRect {
        x: whole(bounds.origin.x),
        y: whole(bounds.origin.y),
        w: whole(bounds.size.width),
        h: whole(bounds.size.height),
        maximized: window.is_maximized(),
    }
}

impl Application {
    fn document_ids(&self, cx: &gpui_kit::App) -> Vec<DocKey> {
        self.pages
            .iter()
            .filter_map(|page| match page {
                crate::application::Page::Document(doc) => Some(DocKey { id: doc.id, token: doc.id, path: doc.path.clone() }),
                crate::application::Page::Media(media) => {
                    let media = media.read(cx);
                    Some(DocKey { id: media.id(), token: media.id(), path: media.path().map(std::path::Path::to_path_buf) })
                }
                _ => None,
            })
            .collect()
    }

    fn capture_layout(&self, cx: &gpui_kit::App) -> Stored {
        let modes = SavedModes {
            on_top: self.modes.on_top,
            postit: self.modes.postit,
            distraction: self.modes.distraction,
            tree_hidden: self.workbench.as_ref().is_some_and(|bench| bench.read(cx).tree_hidden()),
        };
        Stored { workspace: self.workspace.as_ref().map(|tree| tree.root().to_path_buf()), modes, ..Stored::capture(&self.layout, &self.document_ids(cx)) }
    }

    /// Read `layout.json` and rebuild the layout for the open documents. Call once after the session's documents exist; no
    /// layout is written before it has finished.
    pub(in crate::application) fn layout_restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        bench.update(cx, |bench, _| bench.set_main_window(window.window_handle()));
        if bench.read(cx).state.restoring || bench.read(cx).state.restored {
            return;
        }
        bench.update(cx, |bench, _| bench.state.restoring = true);
        let profile = self.profile.clone();
        let work = cx.background_spawn(async move { store::load(&profile) });
        cx.spawn_in(window, async move |app, cx| {
            let result = work.await;
            if let Err(error) = app.update_in(cx, |app, window, cx| app.finish_restore(result, window, cx)) {
                eprintln!("Cannot apply the saved layout: {error}");
            }
        })
        .detach();
    }

    fn finish_restore(&mut self, result: Result<Stored, StoreError>, window: &mut Window, cx: &mut Context<Self>) {
        let stored = result.unwrap_or_else(|error| {
            self.report(error, cx);
            Stored::default()
        });
        let Some(bench) = self.bench(cx) else { return };
        self.layout = stored.restore(&self.document_ids(cx));
        let mut problem = None;
        for float in &mut self.layout.floats {
            match clamp_float(float.rect, cx) {
                Ok(rect) => float.rect = rect,
                Err(error) => problem = Some(error),
            }
        }
        if let Some(error) = problem {
            self.report(format!("A saved window position could not be fitted to the screen: {error}"), cx);
        }
        for float in self.layout.floats.clone() {
            self.open_float(float.doc, float.rect, window, cx);
        }
        if let Some(root) = stored.workspace.clone().filter(|root| root.is_dir()) {
            self.set_workspace(root, cx);
        }
        self.layout_apply_modes(stored.modes, window, cx);
        bench.update(cx, |bench, _| bench.state.tree_hidden = stored.modes.tree_hidden && stored.workspace.is_some());
        Self::mark_restored(&bench, stored, cx);
        self.sync(cx);
    }

    fn mark_restored(bench: &Entity<Workbench>, stored: Stored, cx: &mut Context<Self>) {
        bench.update(cx, |bench, _| {
            bench.state.restored = true;
            bench.state.saved = Some(stored);
        });
    }

    /// Schedule a write when the layout differs from what is on disk. Called from `workbench_show`.
    pub(super) fn layout_autosave(&mut self, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        let current = self.capture_layout(cx);
        let state = &bench.read(cx).state;
        // A write already waiting for this same layout stands: restarting it on every refresh would never let it run.
        let pending = state.debounce.as_ref().is_some_and(|(waiting, _)| *waiting == current);
        if !state.restored || state.captured(&current) || pending {
            return;
        }
        let task = cx.spawn(async move |app, cx| {
            cx.background_executor().timer(DEBOUNCE).await;
            if let Err(error) = app.update(cx, Application::write_layout) {
                eprintln!("Cannot start the layout write: {error}");
            }
        });
        bench.update(cx, |bench, _| bench.state.debounce = Some((current, task)));
    }

    /// Bring the floating windows' rectangles up to date and capture the whole layout.
    fn snapshot_layout(&mut self, cx: &mut Context<Self>) -> Stored {
        if let Some(bench) = self.bench(cx) {
            for (doc, handle) in bench.read(cx).floats() {
                if let Ok(rect) = handle.update(cx, |_, window, _| rect_of(window)) {
                    self.layout.set_rect(doc, rect);
                }
            }
        }
        self.capture_layout(cx)
    }

    fn write_layout(&mut self, cx: &mut Context<Self>) {
        let Some(bench) = self.bench(cx) else { return };
        let stored = self.snapshot_layout(cx);
        let (profile, saving) = (self.profile.clone(), stored.clone());
        let work = cx.background_spawn(async move { store::save(&profile, &saving) });
        let task = cx.spawn(async move |app, cx| {
            let result = work.await;
            let delivered = app.update(cx, |app, cx| match result {
                Ok(()) => {
                    if let Some(bench) = app.bench(cx) {
                        bench.update(cx, |bench, _| bench.state.saved = Some(stored));
                    }
                }
                Err(error) => app.report(error, cx),
            });
            if let Err(error) = delivered {
                eprintln!("Cannot deliver the layout write result: {error}");
            }
        });
        bench.update(cx, |bench, _| bench.state.writing = Some(task));
    }

    /// Capture the final layout and write it off the UI thread. Returns None when nothing needs writing (restore not finished or
    /// unchanged); otherwise a task the exit path awaits before quitting, resolving to the atomic write's result. Call only
    /// once the close is committed.
    pub(in crate::application) fn layout_flush(&mut self, cx: &mut Context<Self>) -> Option<gpui_kit::Task<Result<(), StoreError>>> {
        let bench = self.bench(cx)?;
        if !bench.read(cx).state.restored {
            return None;
        }
        let stored = self.snapshot_layout(cx);
        if bench.read(cx).state.captured(&stored) {
            return None;
        }
        let profile = self.profile.clone();
        bench.update(cx, |bench, _| bench.state.saved = Some(stored.clone()));
        Some(cx.background_spawn(async move { store::save(&profile, &stored) }))
    }
}
