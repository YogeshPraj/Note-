//! A cooperative worker's progress; completion is always supplied by its owner.
use crate::contract::{
    error::{Result, UiError},
    progress::{Progress, Snapshot},
};
use gpui::StatefulInteractiveElement as _;
use gpui::component::{ActiveTheme, Disableable, button::Button, progress::Progress as ProgressBar};
use gpui::{Context, EventEmitter, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled, Task, Window, div};
use std::{sync::Arc, time::Duration};

/// A cancellation request is not a job outcome, including when progress reached 100%.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Completion {
    Running,
    Succeeded,
    Cancelled,
    Failed(UiError),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProgressEvent {
    CancelRequested,
    Completed(Completion),
}

/// Dropping the entity cancels its polling task, not the worker or a committed write.
pub struct ProgressView {
    shared: Arc<Progress>,
    snapshot: Snapshot,
    completion: Completion,
    label: SharedString,
    cancel_label: SharedString,
    last_cancel_requested: bool,
    poll: Option<Task<()>>,
}

impl std::fmt::Debug for ProgressView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProgressView").field("snapshot", &self.snapshot).field("completion", &self.completion).finish_non_exhaustive()
    }
}

impl EventEmitter<ProgressEvent> for ProgressView {}

impl ProgressView {
    pub fn new(shared: Arc<Progress>, label: impl Into<SharedString>, cancel_label: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        let snapshot = shared.snapshot();
        let poll = cx.spawn(async move |owner, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let keep_polling = owner.update(cx, |view, cx| {
                    if view.completion != Completion::Running {
                        return false;
                    }
                    let next = view.shared.snapshot();
                    let cancel_requested = view.shared.cancelled();
                    if next != view.snapshot || cancel_requested != view.last_cancel_requested {
                        view.snapshot = next;
                        view.last_cancel_requested = cancel_requested;
                        cx.notify();
                    }
                    true
                });
                if !matches!(keep_polling, Ok(true)) {
                    break;
                }
            }
        });
        let last_cancel_requested = shared.cancelled();
        Self {
            shared,
            snapshot,
            completion: Completion::Running,
            label: label.into(),
            cancel_label: cancel_label.into(),
            last_cancel_requested,
            poll: Some(poll),
        }
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snapshot
    }

    pub fn completion(&self) -> &Completion {
        &self.completion
    }

    pub fn cancel_requested(&self) -> bool {
        self.shared.cancelled()
    }

    pub fn request_cancel(&mut self, cx: &mut Context<Self>) {
        if self.completion == Completion::Running && !self.shared.cancelled() {
            self.shared.request_cancel();
            self.last_cancel_requested = true;
            cx.emit(ProgressEvent::CancelRequested);
            cx.notify();
        }
    }

    /// Record the worker's actual result; a late Cancel cannot replace successful completion.
    ///
    /// # Errors
    /// Rejects `Running` and attempts to overwrite a previously reported result.
    pub fn complete(&mut self, outcome: Completion, cx: &mut Context<Self>) -> Result<()> {
        if outcome == Completion::Running || self.completion != Completion::Running {
            return Err(UiError::InvalidInput("Progress completion must be terminal and reported exactly once"));
        }
        self.snapshot = self.shared.snapshot();
        self.completion = outcome.clone();
        self.poll = None;
        cx.emit(ProgressEvent::Completed(outcome));
        cx.notify();
        Ok(())
    }
}

impl Render for ProgressView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = crate::contract::theme::Theme::default().spacing;
        let value = f32::from(u16::try_from(self.snapshot.percent.min(100)).unwrap_or(100));
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .p(crate::theme::length(spacing.xl))
            .gap(crate::theme::length(spacing.md))
            .text_size(cx.theme().font_size)
            .child(self.label.clone())
            .child(div().id("worker-status").role(gpui::Role::Status).text_color(cx.theme().muted_foreground).child(self.snapshot.text.clone()))
            .child(ProgressBar::new("worker-progress").accessibility_label(self.label.clone()).value(value))
            .children(
                (match &self.completion {
                    Completion::Running => None,
                    Completion::Succeeded => Some("Completed".to_owned()),
                    Completion::Cancelled => Some("Cancelled".to_owned()),
                    Completion::Failed(error) => Some(error.to_string()),
                })
                .map(|text| {
                    let failed = matches!(self.completion, Completion::Failed(_));
                    div()
                        .id("worker-completion")
                        .role(if failed { gpui::Role::Alert } else { gpui::Role::Status })
                        .text_color(if failed { cx.theme().danger } else { cx.theme().muted_foreground })
                        .child(text)
                }),
            )
            .child(
                div().flex().justify_end().child(
                    Button::new("cancel-worker")
                        .label(self.cancel_label.clone())
                        .accessibility_label(self.cancel_label.clone())
                        .disabled(self.completion != Completion::Running || self.shared.cancelled())
                        .on_click(cx.listener(|view, _, _, cx| view.request_cancel(cx))),
                ),
            )
    }
}
