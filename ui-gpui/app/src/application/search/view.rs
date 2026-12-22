//! The Find panel: one GPUI Kit view for Find, Replace, Find in Files, Mark and Incremental search, with the result list.
//! It owns only what the user typed and chose; every action is an event the application runs against the live document.
use super::settings::{Mode, Settings};
use crate::application::results::ResultSet;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _,
        input::{InputEvent, InputState},
    },
    div,
};
use notepp_core::search::Opts;
use std::{collections::HashSet, ops::Range};

mod controls;
mod listing;

struct SearchBindings;
impl gpui_kit::Global for SearchBindings {}

/// Recent terms kept in each history box, as in Notepad++.
const HISTORY: usize = 10;
/// Earlier searches kept under the latest one in the result list.
const PAST: usize = 10;

/// What the user asked the panel to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Next,
    Previous,
    Replace,
    ReplaceAll,
    Count,
    FindAll,
    MarkAll,
    ClearMarks,
    CopyMarked,
    InFiles,
    ReplaceInFiles,
    Cancel,
    Browse,
    Close,
    Open(usize),
    /// Open every file in the current result list.
    OpenAll,
    /// "Follow current doc." was turned on.
    Follow,
    /// The Find text changed in Incremental mode.
    Typed,
}

impl Action {
    /// Actions that run a search, so their terms go into the history boxes.
    fn searches(self) -> bool {
        matches!(
            self,
            Self::Next | Self::Previous | Self::Replace | Self::ReplaceAll | Self::Count | Self::FindAll | Self::MarkAll | Self::InFiles | Self::ReplaceInFiles
        )
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SearchEvent(pub Action);

/// An earlier search, shown folded under the latest one.
#[derive(Debug)]
pub(crate) struct Past {
    pub set: ResultSet,
    pub query: String,
    pub open: bool,
}

pub(crate) struct SearchView {
    find: Entity<InputState>,
    replace: Entity<InputState>,
    directory: Entity<InputState>,
    filters: Entity<InputState>,
    pub(super) mode: Mode,
    flags: Settings,
    advanced: bool,
    /// Bumped whenever the pattern or an option changes, so a result computed for older terms is never applied.
    pub(super) generation: u64,
    pub(crate) status: String,
    pub(super) results: Option<ResultSet>,
    /// The Find text of the search that produced `results`.
    query: String,
    past: Vec<Past>,
    /// Folded file groups of the current results.
    folded: HashSet<String>,
    /// "Purge for every search" in the result list's menu: off keeps earlier searches.
    purge_results: bool,
    pub(super) find_history: Vec<String>,
    pub(super) replace_history: Vec<String>,
    pub(super) running: bool,
    /// Document and selection an incremental search started from.
    pub(super) start: Option<(u64, Range<usize>)>,
    /// Holds every control of the panel, so the editor keeps its found text highlighted while one has focus.
    pub(crate) focus: gpui_kit::FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for SearchView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SearchView").field("mode", &self.mode).finish_non_exhaustive()
    }
}

impl EventEmitter<SearchEvent> for SearchView {}

impl SearchView {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        if !cx.has_global::<SearchBindings>() {
            cx.bind_keys([gpui_kit::KeyBinding::new("escape", gpui_kit::NoAction, Some("NoteppSearch"))]);
            cx.set_global(SearchBindings);
        }
        let find = cx.new(|cx| InputState::new(window, cx).placeholder("Find"));
        let replace = cx.new(|cx| InputState::new(window, cx).placeholder("Replace with"));
        let directory = cx.new(|cx| InputState::new(window, cx).placeholder("Folder"));
        let filters = cx.new(|cx| InputState::new(window, cx).placeholder("Filters, e.g. *.rs;*.toml;!\\build"));
        filters.update(cx, |input, cx| input.set_value("*.*", window, cx));
        let mut subscriptions = vec![cx.subscribe(&find, |view, _, event, cx| view.find_event(event, cx))];
        for input in [&replace, &directory, &filters] {
            subscriptions.push(cx.subscribe(input, |view, _, event, _| {
                if matches!(event, InputEvent::Change) {
                    view.generation = view.generation.saturating_add(1);
                }
            }));
        }
        Self {
            focus: cx.focus_handle(),
            find,
            replace,
            directory,
            filters,
            mode: Mode::Find,
            flags: Settings::default(),
            advanced: false,
            generation: 0,
            status: String::new(),
            results: None,
            query: String::new(),
            past: Vec::new(),
            folded: HashSet::new(),
            purge_results: false,
            find_history: Vec::new(),
            replace_history: Vec::new(),
            running: false,
            start: None,
            _subscriptions: subscriptions,
        }
    }

    fn find_event(&mut self, event: &InputEvent, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => {
                self.generation = self.generation.saturating_add(1);
                if self.mode == Mode::Incremental {
                    cx.emit(SearchEvent(Action::Typed));
                }
            }
            InputEvent::PressEnter { shift, .. } => self.act(self.enter_action(*shift), cx),
            _ => {}
        }
    }

    fn enter_action(&self, shift: bool) -> Action {
        match (self.mode, shift) {
            (Mode::InFiles, _) => Action::InFiles,
            (Mode::Mark, _) => Action::MarkAll,
            (_, true) => Action::Previous,
            _ => Action::Next,
        }
    }

    /// Run `action`; a search first puts its terms at the top of the history boxes.
    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        if action.searches() {
            let (find, replace) = (self.find.read(cx).value().to_string(), self.replace.read(cx).value().to_string());
            remember(&mut self.find_history, find);
            if matches!(action, Action::Replace | Action::ReplaceAll | Action::ReplaceInFiles) {
                remember(&mut self.replace_history, replace);
            }
        }
        cx.emit(SearchEvent(action));
    }

    /// The panel's current terms and options.
    pub(crate) fn settings(&self, cx: &gpui_kit::App) -> Settings {
        let mut settings = self.flags.clone();
        settings.opts.find = self.find.read(cx).value().to_string();
        settings.opts.replace = self.replace.read(cx).value().to_string();
        settings.directory = self.directory.read(cx).value().to_string();
        settings.filters = self.filters.read(cx).value().to_string();
        settings
    }

    pub(super) fn opts(&self, cx: &gpui_kit::App) -> Opts {
        self.settings(cx).opts
    }

    pub(super) fn set_find(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.find.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        self.generation = self.generation.saturating_add(1);
    }

    fn set_replace(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
        self.generation = self.generation.saturating_add(1);
    }

    /// The ↕ button: the Find and Replace texts trade places.
    fn swap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (find, replace) = (self.find.read(cx).value().to_string(), self.replace.read(cx).value().to_string());
        self.set_find(&replace, window, cx);
        self.set_replace(&find, window, cx);
        cx.notify();
    }

    /// Select and Find: the token becomes the remembered search with plain-text options (only the case choice is kept).
    pub(super) fn set_token(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.flags.opts = self.flags.token(String::new());
        self.set_find(text, window, cx);
        cx.notify();
    }

    pub(super) fn set_directory(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.directory.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
    }

    pub(super) fn set_mode(&mut self, mode: Mode, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = mode;
        let focus = if mode == Mode::InFiles && self.directory.read(cx).value().is_empty() { &self.directory } else { &self.find };
        focus.focus_handle(cx).focus(window, cx);
        cx.notify();
    }

    /// New results become the current list; the previous one is kept folded below unless results are purged.
    pub(super) fn set_results(&mut self, set: ResultSet, query: String, cx: &mut Context<Self>) {
        if let Some(old) = self.results.take()
            && !self.purge_results
        {
            self.past.insert(0, Past { set: old, query: std::mem::take(&mut self.query), open: false });
            self.past.truncate(PAST);
        }
        self.results = Some(set);
        self.query = query;
        self.folded.clear();
        cx.notify();
    }

    pub(super) fn say(&mut self, status: impl Into<String>, cx: &mut Context<Self>) {
        self.status = status.into();
        cx.notify();
    }

    fn flag(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        let follow = self.flags.follow;
        change(&mut self.flags);
        self.generation = self.generation.saturating_add(1);
        if self.mode == Mode::Incremental {
            cx.emit(SearchEvent(Action::Typed));
        }
        if self.flags.follow && !follow {
            cx.emit(SearchEvent(Action::Follow));
        }
        cx.notify();
    }

    fn key_down(event: &KeyDownEvent, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.emit(SearchEvent(Action::Close));
            cx.stop_propagation();
        }
    }
}

/// Put `term` first in `history`, without repeats; empty terms are not kept.
fn remember(history: &mut Vec<String>, term: String) {
    if term.is_empty() {
        return;
    }
    history.retain(|old| *old != term);
    history.insert(0, term);
    history.truncate(HISTORY);
}

impl Render for SearchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = notepp_ui_gpui::contract::theme::Theme::default().spacing;
        let mut content = div()
            .flex()
            .flex_col()
            .min_w_0()
            .px(notepp_ui_gpui::theme::length(spacing.lg))
            .py(notepp_ui_gpui::theme::length(spacing.md))
            .gap(notepp_ui_gpui::theme::length(spacing.md))
            .child(self.mode_row(cx))
            .child(self.input_rows(cx))
            .child(self.option_rows(cx));
        if !self.status.is_empty() {
            content = content.child(
                div().id("search-status").flex_shrink_0().role(gpui_kit::Role::Status).text_color(cx.theme().muted_foreground).child(self.status.clone()),
            );
        }
        // The scrolling part is a child: Kit moves a scrollable's own id, border and role into its content.
        div()
            .id("search-panel")
            .track_focus(&self.focus)
            .test_support()
            .key_context("NoteppSearch")
            .role(gpui_kit::Role::Group)
            .aria_label(self.mode.label())
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .max_h(window.viewport_size().height * 0.5)
            .flex_shrink_0()
            .border_t_1()
            .border_color(cx.theme().border)
            .text_sm()
            .bg(cx.theme().background)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| Self::key_down(event, cx)))
            .child(gpui_kit::component::scroll::ScrollableElement::overflow_y_scrollbar(content.children(self.result_list(cx))))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn history_keeps_the_newest_term_first_without_repeats() {
        let mut history = Vec::new();
        for term in ["a", "b", "a", ""] {
            super::remember(&mut history, term.into());
        }
        assert_eq!(history, ["a", "b"]);
        for n in 0..20 {
            super::remember(&mut history, n.to_string());
        }
        assert_eq!(history.len(), super::HISTORY);
    }
}
