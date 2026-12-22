use super::{Application, CloseKind, Closing, Page};
use gpui_kit::{Context, Window};
use std::collections::HashSet;

impl Application {
    pub(in super::super) fn request_close(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_editors(window, cx);
        if self.busy() || self.closing.is_some() {
            self.report("Finish or cancel the current operation before closing tabs.", cx);
            return;
        }
        match self.pages.get(index) {
            Some(Page::Document(doc)) => self.closing = Some(Closing { kind: CloseKind::Tabs, remaining: [doc.id].into(), discard: HashSet::new() }),
            Some(Page::Media(media)) => {
                let id = media.read(cx).id();
                self.documents.media_flush = None;
                self.closing = Some(Closing { kind: CloseKind::Tabs, remaining: [id].into(), discard: HashSet::new() });
            }
            Some(Page::Compare(view)) => {
                let id = view.read(cx).id();
                self.closing = Some(Closing { kind: CloseKind::Tabs, remaining: [id].into(), discard: HashSet::new() });
            }
            Some(_) => {
                self.active = index;
                self.remove_auxiliary(window, cx);
                return;
            }
            None => {
                self.report("The tab was already closed.", cx);
                return;
            }
        }
        self.continue_close(window, cx);
    }

    pub(in super::super) fn close_documents(&mut self, ids: Vec<u64>, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.closing.is_some() {
            self.report("Finish or cancel the current operation before closing tabs.", cx);
            return;
        }
        self.documents.media_flush = None;
        self.closing = Some(Closing { kind: CloseKind::Tabs, remaining: ids.into(), discard: HashSet::new() });
        self.continue_close(window, cx);
    }

    pub(in super::super) fn request_exit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_editors(window, cx);
        self.begin_close(CloseKind::Exit, window, cx);
    }

    pub(in super::super) fn close_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.begin_close(CloseKind::Tabs, window, cx);
    }

    pub(in super::super) fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_editors(window, cx);
        self.begin_close(CloseKind::SaveAll, window, cx);
    }

    fn begin_close(&mut self, kind: CloseKind, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy() || self.closing.is_some() {
            self.report("Finish or cancel the current operation first.", cx);
            return;
        }
        let remaining = self
            .pages
            .iter()
            .filter_map(|page| match page {
                Page::Document(doc) => Some(doc.id),
                Page::Media(media) => Some(media.read(cx).id()),
                Page::Compare(view) => Some(view.read(cx).id()),
                Page::Preferences(_) => None,
            })
            .collect();
        self.documents.media_flush = None;
        self.closing = Some(Closing { kind, remaining, discard: HashSet::new() });
        self.continue_close(window, cx);
    }

    fn continue_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(closing) = &self.closing {
            let Some(id) = closing.remaining.front().copied() else {
                self.finish_close(window, cx);
                return;
            };
            let kind = closing.kind;
            let discarded = closing.discard.contains(&id);
            let Some(index) = self.closing_index(id, cx) else {
                self.report("Document close state lost its owner.", cx);
                self.closing = None;
                return;
            };
            self.select(index, window, cx);
            if self.await_media_flush(id, index, cx) {
                return;
            }
            if !discarded && self.page_dirty(index, cx) {
                if kind == CloseKind::SaveAll {
                    self.save_page(id, window, cx);
                } else {
                    self.prompt_close(id, window, cx);
                }
                return;
            }
            self.complete_close(id, cx);
        }
    }

    /// A media tab is never judged clean (or removed, releasing its native host) until its page has confirmed the latest scene:
    /// the dirty flag can lag a fast edit. Returns true while waiting for `media_close_ready`.
    fn await_media_flush(&mut self, id: u64, index: usize, cx: &mut Context<Self>) -> bool {
        let Some(Page::Media(media)) = self.pages.get(index) else {
            return false;
        };
        if self.documents.media_flush == Some((id, true)) {
            return false;
        }
        let media = media.clone();
        self.documents.media_flush = Some((id, false));
        media.update(cx, crate::media::Media::begin_move);
        true
    }

    /// The media event handler reports the flush barrier: `true` on `MoveReady`, `false` on `MoveFailed`/`Error`.
    /// A failure keeps the tab and its model; only an explicit Discard in the close prompt may drop unconfirmed edits.
    pub(in super::super) fn media_close_ready(&mut self, id: u64, ready: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.documents.media_flush != Some((id, false)) {
            return;
        }
        if ready {
            self.documents.media_flush = Some((id, true));
            self.continue_close(window, cx);
        } else {
            self.documents.media_flush = None;
            self.closing = None;
            self.report("The page did not confirm its latest edits, so the tab stays open.", cx);
        }
    }

    fn closing_index(&self, id: u64, cx: &Context<Self>) -> Option<usize> {
        self.pages.iter().position(|page| match page {
            Page::Document(doc) => doc.id == id,
            Page::Media(media) => media.read(cx).id() == id,
            Page::Compare(view) => view.read(cx).id() == id,
            Page::Preferences(_) => false,
        })
    }

    fn page_dirty(&self, index: usize, cx: &Context<Self>) -> bool {
        match self.pages.get(index) {
            Some(Page::Document(doc)) => doc.editor.read(cx).model.is_dirty(),
            Some(Page::Media(media)) => media.read(cx).dirty(),
            _ => false,
        }
    }

    /// Media saves are asynchronous: the pending close waits for `media_close_progress`. An untitled tab opens
    /// its Save As dialog and the bulk close stops so cancelling can never leave it pending.
    pub(in super::super) fn save_page(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Page::Media(media)) = self.closing_index(id, cx).and_then(|index| self.pages.get(index)) else {
            return self.save_document(id, false, window, cx);
        };
        let (busy, titled) = (media.read(cx).busy(), media.read(cx).path().is_some());
        if busy || !titled {
            self.closing = None;
            self.report("Finish or Save As the picture or whiteboard first, then close it again.", cx);
        }
        if !busy {
            self.media_command(notepp_core::commands::ID_SAVE, window, cx);
        }
    }

    /// Called by the media event handler when a tab saved (`true`) or failed (`false`). A committed save may predate newer edits, so it
    /// never removes the tab by itself: the barrier restarts and the tab closes only if the confirmed latest scene is clean.
    pub(in super::super) fn media_close_progress(&mut self, id: u64, saved: bool, window: &mut Window, cx: &mut Context<Self>) {
        let waiting = self.closing.as_ref().and_then(|closing| closing.remaining.front().copied()) == Some(id);
        self.documents.media_flush = None;
        if waiting && saved {
            self.continue_close(window, cx);
        } else if waiting {
            self.closing = None;
            self.sync(cx);
        }
    }

    /// Explicit Discard: the tab is removed only after a fresh barrier confirms the page can release its host, with edits ignored.
    pub(in super::super) fn discard_close(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(closing) = &mut self.closing {
            closing.discard.insert(id);
        }
        self.documents.media_flush = None;
        self.continue_close(window, cx);
    }

    pub(in super::super) fn advance_close(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.complete_close(id, cx);
        self.continue_close(window, cx);
    }

    fn complete_close(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(closing) = &mut self.closing else {
            return;
        };
        if closing.remaining.front() != Some(&id) {
            self.closing = None;
            self.report("Document completion does not match the pending close; closing was stopped.", cx);
            return;
        }
        closing.remaining.pop_front();
        self.documents.media_flush = None;
        if closing.kind == CloseKind::Tabs
            && let Some(index) = self.closing_index(id, cx)
        {
            if let Page::Document(doc) = &self.pages[index]
                && let Some(path) = doc.path.clone()
            {
                self.documents.lists.note_closed(&path);
            }
            self.pages.remove(index);
            self.active = self.active.min(self.pages.len().saturating_sub(1));
            self.recovery.changed = true;
        }
    }

    fn finish_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(closing) = self.closing.take() else {
            return;
        };
        if closing.kind == CloseKind::Exit {
            self.checkpoint_exit(closing.discard, window, cx);
            return;
        }
        if self.pages.is_empty() {
            self.new_document("", None, window, cx);
        }
        self.message = if closing.kind == CloseKind::SaveAll { "All documents saved." } else { "Documents closed." }.into();
        self.sync(cx);
    }
}
