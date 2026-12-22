//! The editing surface: GPUI Component's code editor (`EditorState`), a ready-made editor with its own typing, IME,
//! selection, multiple carets, undo, scrolling and painting. The model stays the document every Note++ command works
//! on. They are kept equal both ways:
//! - the surface's changes reach the model through its change events ([`Model::sync_from`]);
//! - the model's changes (a command, a file read, the application) reach the surface as one replacement, so a command
//!   is one undo step there; the model's selection and read-only state follow.

use std::ops::Range;

use gpui_kit::component::input::{EditorState, InputEvent, TabSize};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Window};
use notepp_core::settings::Settings;

use super::{Editor, EditorEvent, model::sync::common_ends};

/// The surface, and what it was last told.
pub(super) struct Bridge {
    pub(super) state: Entity<EditorState>,
    _events: Subscription,
    revision: u64,
    /// Every selection, as [`super::model::Model::selections`] gives them.
    selections: Vec<(Range<usize>, bool)>,
    read_only: bool,
    /// The language (lexer, label) and tab width the surface highlights and folds with.
    language: (&'static str, &'static str, usize),
    /// Hide Lines ranges, which fold like blocks (see `fold.rs`).
    pub(super) hidden: super::fold::Hidden,
    /// The view switches the surface shows: word wrap, visible whitespace, indent guides, line numbers.
    view: Option<[bool; 4]>,
}

fn tab_size(settings: &Settings) -> TabSize {
    TabSize { tab_size: usize::try_from(settings.tab_width.clamp(1, 16)).unwrap_or(4), hard_tabs: !settings.use_spaces }
}

impl Bridge {
    pub(super) fn new(text: &str, settings: &Settings, window: &mut Window, cx: &mut Context<Editor>) -> Self {
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .default_value(text.to_owned())
                .line_number(settings.line_numbers)
                .tab_size(tab_size(settings))
                .soft_wrap(false)
                .folding(true)
                // Right-click shows the application's editor menu instead.
                .context_menu(false)
        });
        let events = cx.subscribe_in(&state, window, |editor, _, event: &InputEvent, window, cx| {
            if matches!(event, InputEvent::Change) {
                editor.pull(window, cx);
            }
        });
        Self {
            state,
            _events: events,
            revision: 0,
            selections: Vec::new(),
            read_only: false,
            language: ("", "", 0),
            hidden: super::fold::Hidden::default(),
            view: None,
        }
    }
}

impl Editor {
    /// Bring the model up to the surface now, text and selection. Its change event arrives after the current update, and
    /// a mouse selection sends none, so whatever reads the model in the same update (closing, saving, a menu command such
    /// as Find taking the selected text) calls this first.
    pub(crate) fn sync_surface(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.bridge.state.read(cx).text();
        if shown.len() != self.model.len() || *shown != self.model.text().as_str() {
            self.pull(window, cx);
        } else {
            self.pull_selection(cx);
        }
    }

    /// The surface's text reached the model (typing, paste, the surface's own undo).
    fn pull(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.bridge.state.read(cx).text().to_string();
        if let Err(error) = super::limits::check_document(&text) {
            // The surface goes back to the model's text: the approved limits hold for every edit.
            Self::error(error, cx);
            self.bridge.revision = u64::MAX;
            self.push(window, cx);
            return;
        }
        let caret = self.bridge.state.read(cx).cursor();
        let differs = self.model.sync_from(&text, Some(caret));
        self.pull_selection(cx);
        self.bridge.revision = if differs { u64::MAX } else { self.model.revision() };
        if differs {
            self.push(window, cx);
        }
        let revision = self.model.revision();
        cx.emit(EditorEvent::Changed { content: revision != self.last_revision });
        self.last_revision = revision;
        cx.notify();
    }

    /// Select on the surface only, as a mouse drag does: the model learns of it when it next syncs.
    #[cfg(test)]
    pub(crate) fn select_on_surface(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        self.bridge.state.update(cx, |state, cx| state.set_selections(vec![(range, false)], cx));
    }

    /// The surface's caret and selection (moved by the user, which sends no event) reach the model before a command.
    pub(super) fn pull_selection(&mut self, cx: &mut Context<Self>) {
        let selections = self.bridge.state.read(cx).selections();
        // Unchanged on the surface: the model's own (a command's, not yet shown) stands.
        if selections == self.bridge.selections {
            return;
        }
        if self.model.set_selections(&selections).is_ok() {
            self.bridge.selections = selections;
        }
    }

    /// Scroll the surface so `line` is at the top.
    // shortcut: assumes one row per line, so wrapped lines above it land it lower; ask the display map once it matters.
    pub(super) fn scroll_to_line(&mut self, line: usize, cx: &mut Context<Self>) {
        self.bridge.state.update(cx, |state, cx| {
            let height = f64::from(f32::from(state.line_height().unwrap_or_default()));
            state.set_scroll_y_f64(-height * f64::from(u32::try_from(line).unwrap_or(u32::MAX)), cx);
        });
    }

    /// The first line the surface shows, and how many fit.
    pub(super) fn visible_lines(&self, cx: &gpui_kit::App) -> (usize, usize) {
        let state = self.bridge.state.read(cx);
        let height = f32::from(state.line_height().unwrap_or_default()).max(1.0);
        let rows = |pixels: f32| usize::try_from(crate::platform::pixel_integer((pixels / height).floor())).unwrap_or(0);
        (rows(-f32::from(state.scroll_offset().y)), rows(f32::from(state.input_bounds().size.height)).max(1))
    }

    /// The model's changes reach the surface: text as one replacement, then selection and read-only state.
    pub(super) fn push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.revision() != self.bridge.revision {
            let text = self.model.text();
            let shown = self.bridge.state.read(cx).text().to_string();
            if shown != text {
                let (prefix, suffix) = common_ends(&shown, &text);
                let inserted = text[prefix..text.len() - suffix].to_owned();
                self.bridge.state.update(cx, |state, cx| {
                    state.set_selected_range(prefix..shown.len() - suffix, cx);
                    state.replace(inserted, window, cx);
                });
            }
            self.bridge.revision = self.model.revision();
            self.bridge.selections.clear();
        }
        let selections = self.model.selections();
        if selections != self.bridge.selections {
            self.bridge.state.update(cx, |state, cx| state.set_selections(selections.clone(), cx));
            self.bridge.selections = selections;
        }
        let language = (self.state.lexer, self.state.label, self.tab_width());
        if language != self.bridge.language {
            let (lexer, label, tab) = language;
            let hidden = self.bridge.hidden.clone();
            self.bridge.state.update(cx, |state, cx| {
                state.set_highlighter_factory(super::highlight::factory(lexer, label, tab, hidden), cx);
                state.set_highlighter(label, cx);
            });
            self.bridge.language = language;
        }
        let view = [self.state.flow.wrap, self.state.symbols.whitespace, self.state.flow.guides, self.settings.line_numbers && self.state.margins];
        if self.bridge.view != Some(view) {
            let [wrap, whitespace, guides, numbers] = view;
            self.bridge.state.update(cx, |state, cx| {
                state.set_soft_wrap(wrap, window, cx);
                state.set_show_whitespaces(whitespace, window, cx);
                state.set_indent_guides(guides, window, cx);
                state.set_line_number(numbers, window, cx);
            });
            self.bridge.view = Some(view);
        }
        let read_only = self.model.is_read_only();
        if read_only != self.bridge.read_only {
            self.bridge.state.update(cx, |state, cx| state.set_readonly(read_only, cx));
            self.bridge.read_only = read_only;
        }
    }

    /// Settings that the surface draws: line numbers and tab stops.
    pub(super) fn configure_surface(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (numbers, tabs) = (self.settings.line_numbers, tab_size(&self.settings));
        self.bridge.state.update(cx, |state, cx| {
            state.set_line_number(numbers, window, cx);
            state.set_tab_size(tabs, cx);
        });
    }
}
