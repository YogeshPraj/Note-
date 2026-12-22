//! The panel's controls: mode buttons, the term boxes with their history, the options and the action buttons.
use super::{Action, SearchEvent, SearchView};
use crate::application::search::settings::{Mode, Settings};
use gpui_kit::{
    Context, Entity, IntoElement, ParentElement as _, Styled as _,
    component::{
        Disableable as _, IconName, Selectable as _, Sizable as _,
        button::{Button, ButtonVariants as _},
        checkbox::Checkbox,
        h_flex,
        input::{Input, InputState},
        menu::{DropdownMenu as _, PopupMenuItem},
    },
    div,
};

/// A checkbox: element id, label, state and the setting it changes.
type Toggle = (&'static str, &'static str, bool, fn(&mut Settings, bool));

/// Which history box a drop-down fills.
#[derive(Clone, Copy)]
enum Term {
    Find,
    Replace,
}

impl SearchView {
    pub(super) fn mode_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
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

    /// A drop-down of the recent terms for one box; choosing one puts it in the box.
    fn history_button(&self, which: Term, cx: &mut Context<Self>) -> impl IntoElement {
        let (id, terms) = match which {
            Term::Find => ("search-find-history", self.find_history.clone()),
            Term::Replace => ("search-replace-history", self.replace_history.clone()),
        };
        let view = cx.entity().downgrade();
        Button::new(id)
            .ghost()
            .small()
            .icon(IconName::ChevronDown)
            .accessibility_label("Recent terms")
            .tooltip("Recent terms")
            .disabled(terms.is_empty())
            .dropdown_menu(move |mut menu, _, _| {
                for term in &terms {
                    let (view, text) = (view.clone(), term.clone());
                    menu = menu.item(PopupMenuItem::new(term.clone()).on_click(move |_, window, cx| {
                        let _ = view.update(cx, |view, cx| match which {
                            Term::Find => view.set_find(&text, window, cx),
                            Term::Replace => view.set_replace(&text, window, cx),
                        });
                    }));
                }
                menu
            })
    }

    pub(super) fn input_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let wide = |input: &Entity<InputState>, id: &'static str, name: &'static str| {
            div().flex_basis(gpui_kit::px(240.)).flex_grow_1().min_w_0().max_w_full().child(Input::new(input).cleanable(true).id(id).aria_label(name).w_full())
        };
        let find = wide(&self.find, "search-find", "Find").flex().gap_1().child(self.history_button(Term::Find, cx));
        let mut rows = h_flex().flex_wrap().flex_shrink_0().gap_2().child(find);
        if matches!(self.mode, Mode::Replace | Mode::InFiles) {
            let swap = Button::new("search-swap")
                .ghost()
                .small()
                .icon(IconName::ChevronsUpDown)
                .accessibility_label("Swap Find and Replace")
                .tooltip("Swap Find and Replace")
                .on_click(cx.listener(|view, _, window, cx| view.swap(window, cx)));
            let replace = wide(&self.replace, "search-replace", "Replace with").flex().gap_1().child(self.history_button(Term::Replace, cx)).child(swap);
            rows = rows.child(replace);
        }
        let fields = div().flex().flex_col().flex_shrink_0().gap_2().child(rows.child(self.action_row(cx)));
        if self.mode == Mode::InFiles {
            let browse = Button::new("search-browse").label("Browse...").on_click(cx.listener(|view, _, _, cx| view.act(Action::Browse, cx)));
            let folder = wide(&self.directory, "search-directory", "Folder").flex().gap_2().child(browse);
            fields.child(h_flex().flex_wrap().gap_2().child(folder).child(wide(&self.filters, "search-filters", "Filters")))
        } else {
            fields
        }
    }

    fn checkboxes(boxes: Vec<Toggle>, cx: &mut Context<Self>) -> Vec<Checkbox> {
        boxes
            .into_iter()
            .map(|(id, label, checked, set)| {
                Checkbox::new(id).label(label).checked(checked).on_click(cx.listener(move |view, value: &bool, _, cx| view.flag(|s| set(s, *value), cx)))
            })
            .collect()
    }

    /// The options that belong to the current mode, after the four every mode has.
    fn mode_options(&self) -> Vec<Toggle> {
        let flags = &self.flags;
        let mut boxes: Vec<Toggle> = Vec::new();
        if !matches!(self.mode, Mode::InFiles | Mode::Incremental) {
            boxes.push(("opt-tab", "Current tab", flags.current_tab, |s, v| s.current_tab = v));
        }
        match self.mode {
            Mode::InFiles => boxes.extend::<[Toggle; 3]>([
                ("opt-recursive", "In subfolders", flags.recursive, |s, v| s.recursive = v),
                ("opt-hidden", "Hidden files", flags.hidden, |s, v| s.hidden = v),
                ("opt-follow", "Follow current doc.", flags.follow, |s, v| s.follow = v),
            ]),
            Mode::Mark => boxes.extend::<[Toggle; 2]>([
                ("opt-bookmark", "Bookmark line", flags.bookmark, |s, v| s.bookmark = v),
                ("opt-purge", "Purge for each search", flags.purge, |s, v| s.purge = v),
            ]),
            Mode::Incremental => boxes.push(("opt-highlight", "Highlight all", flags.highlight_all, |s, v| s.highlight_all = v)),
            Mode::Find | Mode::Replace => {}
        }
        boxes
    }

    pub(super) fn option_rows(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (opts, flags) = (&self.flags.opts, &self.flags);
        let mut boxes: Vec<Toggle> = vec![
            ("opt-case", "Match case", opts.match_case, |s, v| s.opts.match_case = v),
            ("opt-word", "Whole word", opts.whole_word, |s, v| s.opts.whole_word = v),
            ("opt-regex", "Regular expression", opts.regex, |s, v| s.opts.regex = v),
            ("opt-wrap", "Wrap around", opts.wrap, |s, v| s.opts.wrap = v),
        ];
        boxes.extend(self.mode_options());
        let row = h_flex().flex_shrink_0().gap_3().flex_wrap().children(Self::checkboxes(boxes, cx));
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
        let boxes: Vec<Toggle> = vec![
            ("opt-dot", ". matches newline", opts.dot_all, |s, v| s.opts.dot_all = v),
            ("opt-ext", "Extended (\\n, \\t, \\0)", opts.extended, |s, v| s.opts.extended = v),
            ("opt-back", "Backward", self.flags.backward, |s, v| s.backward = v),
            ("opt-sel", "In selection", opts.in_selection, |s, v| s.opts.in_selection = v),
        ];
        h_flex().flex_wrap().gap_3().children(Self::checkboxes(boxes, cx))
    }

    fn actions(&self) -> &'static [(&'static str, Action)] {
        match self.mode {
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
            Mode::InFiles => &[("Find in Files", Action::InFiles), ("Replace in Files", Action::ReplaceInFiles)],
            Mode::Mark => {
                &[("Mark All", Action::MarkAll), ("Clear Marks", Action::ClearMarks), ("Count", Action::Count), ("Copy Marked Text", Action::CopyMarked)]
            }
        }
    }

    fn action_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let running = self.running;
        let mut row = h_flex().min_w_0().max_w_full().flex_wrap().gap_2().children(self.actions().iter().enumerate().map(|(index, (label, action))| {
            let action = *action;
            let button = Button::new(("search-action", index)).label(*label).disabled(running);
            let button = if action == self.enter_action(false) { button.primary() } else { button };
            button.on_click(cx.listener(move |view, _, _, cx| view.act(action, cx)))
        }));
        if running {
            row = row.child(Button::new("search-cancel").label("Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(SearchEvent(Action::Cancel)))));
        }
        row
    }
}
