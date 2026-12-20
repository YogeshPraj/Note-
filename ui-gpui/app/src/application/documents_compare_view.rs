//! The Compare tab: the retained side-by-side HTML page from core, shown by the retained preview host (an `html` payload in its
//! script-less sandboxed frame). The page is a snapshot taken when the command ran; it never reads or changes the compared documents.
use crate::preview::{Binding, Content, Preview, PreviewEvent};
use gpui_kit::{AppContext as _, Context, Entity, EventEmitter, IntoElement, ParentElement as _, Render, Styled as _, Subscription, Window, div};
use notepp_ui_gpui::GpuiWindow;
use std::{io, path::PathBuf};

#[derive(Clone, Debug)]
pub(crate) enum CompareEvent {
    Error(String),
}

/// What the page shows: its tab identity, title and the core-built HTML.
#[derive(Debug)]
pub(crate) struct Snapshot {
    pub id: u64,
    pub title: String,
    pub html: String,
    pub dark: bool,
}

/// A read-only comparison page. It holds no document, so closing it can never lose work.
pub(crate) struct CompareView {
    id: u64,
    title: String,
    preview: Entity<Preview>,
    _errors: Subscription,
}

impl std::fmt::Debug for CompareView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompareView").field("id", &self.id).field("title", &self.title).finish_non_exhaustive()
    }
}

impl EventEmitter<CompareEvent> for CompareView {}

impl CompareView {
    /// # Errors
    /// The native preview host cannot be created.
    pub(crate) fn mount(owner: &GpuiWindow, profile: PathBuf, snapshot: Snapshot, window: &mut Window, cx: &mut gpui_kit::App) -> io::Result<Entity<Self>> {
        let Snapshot { id, title, html, dark } = snapshot;
        let preview = Preview::mount(owner, profile, false, window, cx)?;
        let binding = Binding { document: id, revision: 1 };
        preview.update(cx, |preview, cx| preview.set_content(Content { binding, kind: "html", payload: html, dark }, cx));
        Ok(cx.new(|cx| {
            let errors = cx.subscribe(&preview, |_, _, event: &PreviewEvent, cx| {
                if let PreviewEvent::Error(error) = event {
                    cx.emit(CompareEvent::Error(error.clone()));
                }
            });
            Self { id, title, preview, _errors: errors }
        }))
    }

    pub(crate) fn id(&self) -> u64 {
        self.id
    }

    pub(crate) fn title(&self) -> &str {
        &self.title
    }

    /// The native page is visible only while this tab is the active page and no overlay covers it.
    pub(crate) fn set_active(&self, active: bool, cx: &mut Context<Self>) {
        self.preview.update(cx, |preview, cx| preview.set_active(active, cx));
    }
}

impl Render for CompareView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.preview.clone())
    }
}
