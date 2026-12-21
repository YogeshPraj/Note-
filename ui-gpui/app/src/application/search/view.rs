//! The Find panel: one GPUI Kit view for Find, Replace, Find in Files, Mark and Incremental search, with the result list.
//! It owns only what the user typed and chose; every action is an event the application runs against the live document.
use super::settings::{Mode, Settings};
use crate::application::results::ResultSet;
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, Focusable as _, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, Render,
    StatefulInteractiveElement as _, Styled as _, Subscription, TestSupportExt as _, Window,
    component::{
        ActiveTheme as _, Disableable as _, IconName, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputEvent, InputState},
        list::ListItem,
    },
    div,
};
use notepp_core::search::Opts;
use std::ops::Range;

struct SearchBindings;
impl gpui_kit::Global for SearchBindings {}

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
    InFiles,
    Cancel,
    Browse,
    Close,
    Open(usize),
    /// The Find text changed in Incremental mode.
    Typed,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SearchEvent(pub Action);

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
    pub(super) status: String,
    pub(super) results: Option<ResultSet>,
    pub(super) running: bool,
    /// Document and selection an incremental search started from.
    pub(super) start: Option<(u64, Range<usize>)>,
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
        let filters = cx.new(|cx| InputState::new(window, cx).placeholder("Filters, e.g. *.rs;*.toml"));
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
            InputEvent::PressEnter { shift, .. } => cx.emit(SearchEvent(self.enter_action(*shift))),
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

    pub(super) fn say(&mut self, status: impl Into<String>, cx: &mut Context<Self>) {
        self.status = status.into();
        cx.notify();
    }

    fn flag(&mut self, change: impl FnOnce(&mut Settings), cx: &mut Context<Self>) {
        change(&mut self.flags);
        self.generation = self.generation.saturating_add(1);
        if self.mode == Mode::Incremental {
            cx.emit(SearchEvent(Action::Typed));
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

/// A checkbox: element id, label, state and the setting it changes.
type Toggle = (&'static str, &'static str, bool, fn(&mut Settings, bool));

impl Render for SearchView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = notepp_ui_gpui::contract::theme::Theme::default().spacing;
        let mut panel = div()
            .id("search-panel")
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
            .overflow_y_scroll()
            .px(notepp_ui_gpui::theme::length(spacing.lg))
            .py(notepp_ui_gpui::theme::length(spacing.md))
            .gap(notepp_ui_gpui::theme::length(spacing.md))
            .border_b_1()
            .border_color(cx.theme().border)
            .text_sm()
            .bg(cx.theme().background)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| Self::key_down(event, cx)))
            .child(self.mode_row(cx))
            .child(self.input_rows(cx))
            .child(self.option_rows(cx));
        if !self.status.is_empty() {
            panel = panel.child(
                div().id("search-status").flex_shrink_0().role(gpui_kit::Role::Status).text_color(cx.theme().muted_foreground).child(self.status.clone()),
            );
        }
        if let Some(list) = self.result_list(cx) {
            panel = panel.child(list);
        }
        panel
    }
}

impl SearchView {
    fn mode_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let modes = Mode::ALL.into_iter().map(|mode| {
            Button::new(("search-mode", mode as usize))
                .ghost()
                .small()
                .selected(mode == self.mode)
                .label(mode.label())
                .on_click(cx.listener(move |view, _, window, cx| view.set_mode(mode, window, cx)))
        });
        let close = Button::new("search-close")
            .ghost()
            .small()
            .icon(IconName::Close)
            .accessibility_label("Close")
            .tooltip("Close (Esc)")
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SearchEvent(Action::Close))));
        h_flex().flex_shrink_0().gap_2().child(h_flex().flex_1().min_w_0().flex_wrap().gap_1().children(modes)).child(close)
    }

    fn input_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = |input: &Entity<InputState>, id: &'static str, name: &'static str| {
            div().flex_basis(gpui_kit::px(240.)).flex_grow_1().min_w_0().max_w_full().child(Input::new(input).id(id).aria_label(name).w_full())
        };
        let mut rows = h_flex().flex_wrap().flex_shrink_0().gap_2().child(wide(&self.find, "search-find", "Find"));
        if self.mode == Mode::Replace {
            rows = rows.child(wide(&self.replace, "search-replace", "Replace with"));
        }
        let fields = div().flex().flex_col().flex_shrink_0().gap_2().child(rows.child(self.action_row(cx)));
        if self.mode == Mode::InFiles {
            fields.child(h_flex().flex_wrap().gap_2().child(wide(&self.directory, "search-directory", "Folder")).child(wide(
                &self.filters,
                "search-filters",
                "Filters",
            )))
        } else {
            fields
        }
    }

    fn option_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (opts, flags) = (&self.flags.opts, &self.flags);
        let boxes: [Toggle; 4] = [
            ("opt-case", "Match case", opts.match_case, |s, v| s.opts.match_case = v),
            ("opt-word", "Whole word", opts.whole_word, |s, v| s.opts.whole_word = v),
            ("opt-regex", "Regular expression", opts.regex, |s, v| s.opts.regex = v),
            ("opt-wrap", "Wrap around", opts.wrap, |s, v| s.opts.wrap = v),
        ];
        let mut row = h_flex().flex_shrink_0().gap_3().flex_wrap().children(boxes.into_iter().map(|(id, label, checked, set)| {
            Checkbox::new(id).label(label).checked(checked).on_click(cx.listener(move |view, value: &bool, _, cx| view.flag(|s| set(s, *value), cx)))
        }));
        if self.mode == Mode::InFiles {
            let files: [Toggle; 2] = [
                ("opt-recursive", "In subfolders", flags.recursive, |s, v| s.recursive = v),
                ("opt-hidden", "Hidden files", flags.hidden, |s, v| s.hidden = v),
            ];
            row = row.children(files.into_iter().map(|(id, label, checked, set)| {
                Checkbox::new(id).label(label).checked(checked).on_click(cx.listener(move |view, value: &bool, _, cx| view.flag(|s| set(s, *value), cx)))
            }));
        }
        let active = [opts.dot_all, opts.extended, flags.backward, opts.in_selection].into_iter().filter(|enabled| *enabled).count();
        let label = if active == 0 { "Advanced options".into() } else { format!("Advanced options ({active} active)") };
        let row =
            row.child(Button::new("search-advanced").ghost().small().label(label).aria_expanded(self.advanced).on_click(cx.listener(|view, _, _, cx| {
                view.advanced = !view.advanced;
                cx.notify();
            })));
        div().flex().flex_col().flex_shrink_0().gap_2().child(row).children(self.advanced.then(|| self.advanced_options(cx)))
    }

    fn advanced_options(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let opts = &self.flags.opts;
        let boxes: [Toggle; 4] = [
            ("opt-dot", ". matches newline", opts.dot_all, |s, v| s.opts.dot_all = v),
            ("opt-ext", "Extended (\\n, \\t, \\0)", opts.extended, |s, v| s.opts.extended = v),
            ("opt-back", "Backward", self.flags.backward, |s, v| s.backward = v),
            ("opt-sel", "In selection", opts.in_selection, |s, v| s.opts.in_selection = v),
        ];
        h_flex().flex_wrap().gap_3().children(boxes.into_iter().map(|(id, label, checked, set)| {
            Checkbox::new(id).label(label).checked(checked).on_click(cx.listener(move |view, value: &bool, _, cx| view.flag(|s| set(s, *value), cx)))
        }))
    }

    fn action_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let actions: &[(&'static str, Action)] = match self.mode {
            Mode::Find | Mode::Incremental => {
                &[("Next", Action::Next), ("Previous", Action::Previous), ("Count", Action::Count), ("Find All", Action::FindAll)]
            }
            Mode::Replace => &[
                ("Next", Action::Next),
                ("Previous", Action::Previous),
                ("Replace", Action::Replace),
                ("Replace All", Action::ReplaceAll),
                ("Count", Action::Count),
            ],
            Mode::InFiles => &[("Find in Files", Action::InFiles), ("Browse...", Action::Browse)],
            Mode::Mark => &[("Mark All", Action::MarkAll), ("Clear Marks", Action::ClearMarks), ("Count", Action::Count)],
        };
        let running = self.running;
        let mut row = h_flex().min_w_0().max_w_full().flex_wrap().gap_2().children(actions.iter().enumerate().map(|(index, (label, action))| {
            let action = *action;
            let busy = running && action != Action::Browse;
            let button = Button::new(("search-action", index)).label(*label).disabled(busy);
            let button = if action == self.enter_action(false) { button.primary() } else { button };
            button.on_click(cx.listener(move |_, _, _, cx| cx.emit(SearchEvent(action))))
        }));
        if running {
            row = row.child(Button::new("search-cancel").label("Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(SearchEvent(Action::Cancel)))));
        }
        row
    }

    fn result_list(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let results = self.results.as_ref()?;
        let rows = results.entries.iter().enumerate().map(|(index, entry)| {
            let label = entry.label();
            ListItem::new(("search-result", index))
                .selected(results.cursor == Some(index))
                .accessibility_label(label.clone())
                .child(div().flex_1().min_w_0().truncate().child(label))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(SearchEvent(Action::Open(index)))))
        });
        Some(
            div()
                .flex()
                .flex_col()
                .flex_shrink_0()
                .gap_1()
                .child(results.summary.clone())
                .child(div().id("search-results").max_h(gpui_kit::px(220.0)).overflow_y_scroll().children(rows)),
        )
    }
}
