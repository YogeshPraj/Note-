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
use notepp_core::search::Opts;
use std::sync::atomic::{AtomicBool, Ordering};

/// Incremental search runs on the UI thread, so it is limited to documents it can scan instantly.
const INCREMENTAL_LIMIT: usize = 1024 * 1024;

impl Application {
    pub(super) fn search_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<SearchView> {
        if let Some(view) = &self.search.view {
            return view.clone();
        }
        let (finds, replaces) = (self.settings.find_history.clone(), self.settings.replace_history.clone());
        let view = cx.new(|cx| {
            let mut view = SearchView::new(window, cx);
            (view.find_history, view.replace_history) = (finds, replaces);
            view
        });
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
        if self.document().is_none() {
            self.report(SearchError::NoDocument, cx);
            return;
        }
        let view = self.search_view(window, cx);
        // As Notepad++: one line of selected text becomes the Find text.
        let selected = self
            .document()
            .map(|doc| doc.editor.read(cx).model.selected_text())
            .filter(|text| !text.is_empty() && text.len() <= super::MAX_TOKEN && !text.contains(['\r', '\n']));
        view.update(cx, |view, cx| {
            view.start = None;
            if let Some(text) = &selected {
                view.set_find(text, window, cx);
            }
            view.set_mode(mode, window, cx);
        });
        self.search.shown = true;
        self.search_host(cx);
        self.search_follow(window, cx);
    }

    /// "Follow current doc.": in Find in Files, the folder is the selected document's folder. Called when the panel
    /// opens, when the option is turned on and when another tab is selected.
    pub(in crate::application) fn search_follow(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.search.view.clone().filter(|_| self.search.shown) else { return };
        let (mode, follow) = { (view.read(cx).mode, view.read(cx).settings(cx).follow) };
        let folder = self.document().and_then(|doc| doc.path.as_deref()).and_then(std::path::Path::parent).map(|dir| dir.display().to_string());
        if let (Mode::InFiles, true, Some(folder)) = (mode, follow, folder) {
            view.update(cx, |view, cx| view.set_directory(&folder, window, cx));
        }
    }

    /// Keep the history boxes with the settings, so they survive a restart.
    fn search_remember(&mut self, view: &Entity<SearchView>, cx: &mut Context<Self>) {
        let (finds, replaces) = { (view.read(cx).find_history.clone(), view.read(cx).replace_history.clone()) };
        if finds != self.settings.find_history || replaces != self.settings.replace_history {
            (self.settings.find_history, self.settings.replace_history) = (finds, replaces);
            self.recovery.changed = true;
        }
    }

    pub(in crate::application) fn close_search(&mut self, cx: &mut Context<Self>) {
        self.search.shown = false;
        self.search_host(cx);
    }

    /// The open Find panel's focus, which documents treat as their own for drawing the selection.
    pub(in crate::application) fn search_focus(&self, cx: &gpui_kit::App) -> Option<gpui_kit::FocusHandle> {
        self.search.view.as_ref().filter(|_| self.search.shown).map(|view| view.read(cx).focus.clone())
    }

    /// Dock or remove the panel under the tabs, and let every document keep its selection drawn while the panel has focus.
    pub(in crate::application) fn search_host(&mut self, cx: &mut Context<Self>) {
        let view = self.search.view.clone().filter(|_| self.search.shown);
        let focus = self.search_focus(cx);
        let editors: Vec<_> =
            self.pages.iter().filter_map(|page| if let super::super::Page::Document(doc) = page { Some(doc.editor.clone()) } else { None }).collect();
        for editor in editors {
            editor.update(cx, |editor, cx| editor.set_search_focus(focus.clone(), cx));
        }
        if let Some(bench) = self.bench(cx) {
            bench.update(cx, |bench, cx| bench.set_search(view.map(Into::into), cx));
        }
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
        self.search_remember(&view, cx);
        let settings = view.read(cx).settings(cx);
        let opts = settings.opts.clone();
        let tabs = !settings.current_tab;
        let run = |op: Op, app: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            if tabs { app.search_tabs(op, opts.clone(), window, cx) } else { app.search_job(op, opts.clone(), window, cx) }
        };
        match action {
            Action::Next | Action::Previous => {
                view.update(cx, |view, _| view.start = None);
                self.search_find_with(action == Action::Previous, window, cx);
            }
            // One replacement acts on the match selected in this tab.
            Action::Replace => self.search_job(Op::Replace, settings.opts.clone(), window, cx),
            Action::ReplaceAll => run(Op::ReplaceAll, self, window, cx),
            Action::Count => run(Op::Count, self, window, cx),
            Action::FindAll => run(Op::FindAll, self, window, cx),
            Action::MarkAll => run(Op::Mark, self, window, cx),
            Action::ClearMarks => run(Op::ClearMarks, self, window, cx),
            Action::CopyMarked => self.search_copy_marked(cx),
            Action::InFiles => self.search_in_files(&settings, window, cx),
            Action::ReplaceInFiles => self.search_replace_files(&settings, window, cx),
            Action::OpenAll => self.search_open_all(window, cx),
            Action::Follow => self.search_follow(window, cx),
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
                if settings.current_tab {
                    self.search_job(Op::Step(forward), settings.opts, window, cx);
                } else {
                    self.search_tabs(Op::Step(forward), settings.opts, window, cx);
                }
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
        let (opts, highlight) = { (view.read(cx).opts(cx), view.read(cx).settings(cx).highlight_all) };
        let status = if len > INCREMENTAL_LIMIT {
            "Document too large for incremental search; use Find.".to_owned()
        } else if opts.find.is_empty() {
            if highlight {
                editor.update(cx, |editor, cx| editor.set_search_marks(Vec::new(), cx));
            }
            self.search_restore(&editor, start, window, cx);
            String::new()
        } else {
            let text = editor.read(cx).model.text();
            // Every match, for the count in the bar and for "Highlight all".
            let all = engine::marks(&text, &Opts { in_selection: false, ..opts.clone() }, &(0..0), &AtomicBool::new(false)).unwrap_or_default();
            if highlight {
                editor.update(cx, |editor, cx| editor.set_search_marks(all.clone(), cx));
            }
            match engine::step(&text, &opts, &(start.start..start.start), true, &AtomicBool::new(false)) {
                Ok(Step::Found { range, .. }) => {
                    select_range(&editor, range, window, cx).map_or_else(|error| error.to_string(), |()| super::plural(all.len(), "match", "matches"))
                }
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
