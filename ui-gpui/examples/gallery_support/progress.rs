use gpui::component::{ActiveTheme, Disableable, button::Button};
use gpui::{AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, Task, Window, div};
use notepp_ui_gpui::{
    contract::{progress::Progress, theme::Theme},
    progress::{Completion, ProgressView},
    theme,
};
use std::{sync::Arc, time::Duration};

#[derive(Debug, Default)]
pub(super) struct ProgressDemo {
    view: Option<Entity<ProgressView>>,
    shared: Option<Arc<Progress>>,
    running: bool,
    task: Option<Task<()>>,
    error: Option<String>,
}

impl ProgressDemo {
    fn start(&mut self, window: &Window, cx: &mut Context<Self>) {
        let shared = Arc::new(Progress::default());
        shared.set(0, "Starting an in-memory example");
        self.view = Some(cx.new(|cx| ProgressView::new(shared.clone(), "Example task", "Cancel", cx)));
        self.shared = Some(shared.clone());
        self.running = true;
        self.error = None;
        let executor = cx.background_executor().clone();
        let worker = executor.clone().spawn(async move {
            for percent in (0..=100).step_by(5) {
                if shared.cancelled() {
                    return Completion::Cancelled;
                }
                shared.set(percent, &format!("Example step: {percent}%"));
                executor.timer(Duration::from_millis(100)).await;
            }
            Completion::Succeeded
        });
        self.task = Some(cx.spawn_in(window, async move |this, cx| {
            let outcome = worker.await;
            let result = cx.update(|_, cx| {
                this.update(cx, |this, cx| {
                    this.running = false;
                    if let Some(view) = &this.view
                        && let Err(error) = view.update(cx, |view, cx| view.complete(outcome, cx))
                    {
                        this.error = Some(error.to_string());
                    }
                    cx.notify();
                })
            });
            if !matches!(result, Ok(Ok(()))) {
                eprintln!("Progress example result could not reach its closed owner");
            }
        }));
        cx.notify();
    }
}

impl Render for ProgressDemo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = Theme::default().spacing;
        div()
            .flex()
            .flex_col()
            .p(theme::length(spacing.xl))
            .gap(theme::length(spacing.md))
            .child("This example runs a cancellable worker. It never reads or writes files.")
            .child(
                Button::new("start-progress-example")
                    .label("Run example task")
                    .disabled(self.running)
                    .on_click(cx.listener(|view, _, window, cx| view.start(window, cx))),
            )
            .children(self.view.iter().cloned())
            .children(self.error.iter().map(|error| div().text_color(cx.theme().danger).child(error.clone())))
    }
}

impl Drop for ProgressDemo {
    fn drop(&mut self) {
        if self.running
            && let Some(shared) = &self.shared
        {
            shared.request_cancel();
        }
    }
}
