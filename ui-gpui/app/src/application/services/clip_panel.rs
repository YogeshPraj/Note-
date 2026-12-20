//! The clipboard history as the application offers it: the monitor, and what the side panel needs (rows, insert, delete).
use super::Application;
use crate::platform::services_secret;
use gpui_kit::{Context, Window};

impl Application {
    /// Look at the clipboard (cheap while its sequence number is unchanged). Call from the application's periodic clock, never from a headless test.
    pub(in crate::application) fn clip_poll(&mut self, cx: &mut Context<Self>) {
        let sequence = services_secret::sequence();
        if sequence.is_none() && cfg!(windows) {
            return;
        }
        let excluded = services_secret::excluded();
        let changed = self.services.clip.observe(sequence, excluded, || cx.read_from_clipboard().and_then(|item| item.text()));
        if changed {
            cx.notify();
            self.side_clip_changed(cx);
        }
    }

    /// The one-line forms of the entries, newest first.
    pub(in crate::application) fn clip_rows(&self) -> Vec<String> {
        self.services.clip.previews()
    }

    /// Insert the full text of `row` where the active document's selection is, as one undo step.
    pub(in crate::application) fn clip_insert(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.services.clip.get(row).map(str::to_owned) else {
            self.report("That clipboard entry is gone.", cx);
            return;
        };
        let Some(id) = self.document().map(|doc| doc.id) else {
            self.report("Open a text document to insert into.", cx);
            return;
        };
        if let Err(error) = self.replace_in(super::dialog::Target { id, revision: None, range: None }, &text, window, cx) {
            self.report(error, cx);
        }
    }

    /// Drop `row` from the history; false when there is no such row.
    pub(in crate::application) fn clip_remove(&mut self, row: usize, cx: &mut Context<Self>) -> bool {
        let removed = self.services.clip.remove(row);
        if removed {
            cx.notify();
            self.side_clip_changed(cx);
        }
        removed
    }
}
