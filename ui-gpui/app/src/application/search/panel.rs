//! Hosting the panel above the editor, dispatching its actions and incremental search.
use super::{
    engine::{self, Step},
    error::SearchError,
    ops::{Op, select_range},
    settings::Mode,
    view::{Action, SearchEvent, SearchView},
};
use crate::application::Application;
use gpui_kit::{AppContext as _, Context, Entity, Window};
use std::sync::atomic::{AtomicBool, Ordering};

/// Incremental search runs on the UI thread, so it is limited to documents it can scan instantly.
const INCREMENTAL_LIMIT: usize = 1024 * 1024;

impl Application {
    pub(super) fn search_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<SearchView> {
        if let Some(view) = &self.search.view {
            return view.clone();
        }
        let view = cx.new(|cx| SearchView::new(window, cx));
        self.subscriptions.push(cx.subscribe_in(&view, window, |app, _, event: &SearchEvent, window, cx| app.search_action(event.0, window, cx)));
        self.search.view = Some(view.clone());
        view
    }

    /// Show the panel in `mode` above the selected document and focus it.
    pub(super) fn open_search(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        if self.document().is_none()
            && let Some(index) = self.last_document.and_then(|id| self.document_index(id))
        {
            self.select(index, window, cx);
        }
        let Some(editor) = self.document().map(|doc| doc.editor.clone()) else {
            self.report(SearchError::NoDocument, cx);
            return;
        };
        let view = self.search_view(window, cx);
        view.update(cx, |view, cx| {
            view.start = None;
            view.set_mode(mode, window, cx);
        });
        editor.update(cx, |editor, cx| editor.show_search(Some(view), cx));
        self.search.shown = true;
    }

    pub(super) fn close_search(&mut self, cx: &mut Context<Self>) {
        let editors: Vec<_> =
            self.pages.iter().filter_map(|page| if let super::super::Page::Document(doc) = page { Some(doc.editor.clone()) } else { None }).collect();
        for editor in editors {
            editor.update(cx, |editor, cx| editor.show_search(None, cx));
        }
        self.search.shown = false;
    }

    pub(super) fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.shown {
            self.close_search(cx);
        } else {
            let mode = self.search.view.as_ref().map_or(Mode::Find, |view| view.read(cx).mode);
            self.open_search(mode, window, cx);
        }
    }

    /// Find Next / Previous with the panel's options; opens the panel when there is nothing to search for yet.
    pub(super) fn search_find(&mut self, previous: bool, window: &mut Window, cx: &mut Context<Self>) {
        let has_terms = self.search.view.as_ref().is_some_and(|view| !view.read(cx).settings(cx).opts.find.is_empty());
        if has_terms {
            self.search_find_with(previous, window, cx);
        } else {
            self.open_search(Mode::Find, window, cx);
        }
    }

    pub(super) fn search_action(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.search.view.clone() else {
            return;
        };
        let settings = view.read(cx).settings(cx);
        let opts = settings.opts.clone();
        match action {
            Action::Next | Action::Previous => {
                view.update(cx, |view, _| view.start = None);
                self.search_find_with(action == Action::Previous, window, cx);
            }
            Action::Replace => self.search_job(Op::Replace, opts, window, cx),
            Action::ReplaceAll => self.search_job(Op::ReplaceAll, opts, window, cx),
            Action::Count => self.search_job(Op::Count, opts, window, cx),
            Action::FindAll => self.search_job(Op::FindAll, opts, window, cx),
            Action::MarkAll => self.search_job(Op::Mark, opts, window, cx),
            Action::ClearMarks => self.search_job(Op::ClearMarks, opts, window, cx),
            Action::InFiles => self.search_in_files(&settings, window, cx),
            Action::Cancel => self.search_cancel(),
            Action::Browse => self.search_browse(window, cx),
            Action::Close => self.close_search(cx),
            Action::Open(index) => self.search_open(index, window, cx),
            Action::Typed => self.search_incremental(window, cx),
        }
    }

    /// A button or Enter press: an empty Find box is reported rather than reopening the panel.
    fn search_find_with(&mut self, previous: bool, window: &mut Window, cx: &mut Context<Self>) {
        match self.search.view.as_ref().map(|view| view.read(cx).settings(cx)) {
            Some(settings) => {
                // "Backward" makes Next go backwards and Previous forwards.
                let forward = previous == settings.backward;
                self.search_job(Op::Step(forward), settings.opts, window, cx);
            }
            None => self.open_search(Mode::Find, window, cx),
        }
    }

    fn search_cancel(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    /// Incremental search: each keystroke searches again from where the search started; no match restores the selection.
    fn search_incremental(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(view), Some(doc)) = (self.search.view.clone(), self.document()) else {
            return;
        };
        let (id, editor) = (doc.id, doc.editor.clone());
        let (selection, len) = editor.read_with(cx, |editor, _| (editor.model.selection(), editor.model.len()));
        let start = view.update(cx, |view, _| match &view.start {
            Some((owner, range)) if *owner == id => range.clone(),
            _ => {
                view.start = Some((id, selection.clone()));
                selection.clone()
            }
        });
        let opts = view.read(cx).opts(cx);
        let status = if len > INCREMENTAL_LIMIT {
            "Document too large for incremental search; use Find.".to_owned()
        } else if opts.find.is_empty() {
            self.search_restore(&editor, start, window, cx);
            String::new()
        } else {
            let text = editor.read(cx).model.text();
            match engine::step(&text, &opts, &(start.start..start.start), true, &AtomicBool::new(false)) {
                Ok(Step::Found { range, .. }) => select_range(&editor, range, window, cx).map_or_else(|error| error.to_string(), |()| String::new()),
                Ok(Step::NotFound) => {
                    self.search_restore(&editor, start, window, cx);
                    "Phrase not found".to_owned()
                }
                Err(error) => error.to_string(),
            }
        };
        view.update(cx, |view, cx| view.say(status, cx));
    }

    fn search_restore(&mut self, editor: &Entity<crate::rust_editor::Editor>, range: std::ops::Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = select_range(editor, range, window, cx) {
            self.report(error, cx);
        }
    }
}
