//! The context-menu editor page: the entries of the editor's right-click menu, edited from the palette's commands.
use super::{
    context,
    intent::{self, Intent},
};
use gpui_kit::{
    AnyView, AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _, Styled as _,
    Subscription, Window,
    component::{
        ActiveTheme as _, Icon, IconName, Sizable as _,
        button::Button,
        h_flex,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        list::ListItem,
        scroll::ScrollableElement as _,
    },
    div, px,
};
use notepp_ui_gpui::settings::{Report, Value};

const VISIBLE_ROWS: usize = 80;

pub(super) struct ContextView {
    entries: Vec<String>,
    /// The authoritative file text; list edits and the text mode keep its comments.
    raw: String,
    selected: Option<usize>,
    picked: Option<String>,
    filter: Entity<InputState>,
    text: Entity<TextareaState>,
    text_mode: bool,
    report: Report,
    serial: u64,
    status: String,
    _subscription: Subscription,
}

impl std::fmt::Debug for ContextView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ContextView").field("entries", &self.entries.len()).finish_non_exhaustive()
    }
}

pub(super) fn build(raw: String, report: Report, window: &mut Window, cx: &mut gpui_kit::App) -> AnyView {
    cx.new(|cx| ContextView::new(raw, report, window, cx)).into()
}

impl ContextView {
    fn new(raw: String, report: Report, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter commands to add"));
        let subscription = cx.subscribe(&filter, |_, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        let text = cx.new(|cx| TextareaState::new(window, cx));
        Self {
            entries: context::names(&raw),
            raw,
            selected: None,
            picked: None,
            filter,
            text,
            text_mode: false,
            report,
            serial: 0,
            status: String::new(),
            _subscription: subscription,
        }
    }

    /// Persist the edited list; on refusal the previous list comes back.
    fn commit(&mut self, edited: Vec<String>, cx: &mut Context<Self>) {
        self.serial = self.serial.wrapping_add(1);
        let sent = intent::encode(self.serial, Intent::Context { names: edited.clone() })
            .map_err(|error| error.to_string())
            .and_then(|text| (self.report)(Value::Text(text), cx).map_err(|error| error.to_string()));
        match sent {
            Ok(()) => {
                if let Ok(raw) = context::rewrite(&self.raw, &edited) {
                    self.raw = raw;
                }
                self.entries = edited;
                self.status.clear();
            }
            Err(message) => self.status = message,
        }
        cx.notify();
    }

    fn add(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        let Some(name) = name else {
            self.status = "Pick a command to add.".into();
            return cx.notify();
        };
        let mut edited = self.entries.clone();
        let at = context::insert(&mut edited, self.selected, &[name]);
        self.selected = Some(at);
        self.commit(edited, cx);
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        let mut edited = self.entries.clone();
        if self.selected.is_some_and(|row| context::remove(&mut edited, row)) {
            self.selected = None;
            self.commit(edited, cx);
        }
    }

    fn shift(&mut self, up: bool, cx: &mut Context<Self>) {
        let mut edited = self.entries.clone();
        if let Some(to) = self.selected.and_then(|row| context::shift(&mut edited, row, up)) {
            self.selected = Some(to);
            self.commit(edited, cx);
        }
    }

    fn matching(&self, cx: &gpui_kit::App) -> Vec<&'static str> {
        let filter = self.filter.read(cx).value().to_lowercase();
        context::available().into_iter().filter(|name| filter.is_empty() || name.to_lowercase().contains(&filter)).collect()
    }

    /// The original editable `contextmenu.txt` text, with its comment header.
    fn show_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.raw.clone();
        self.text.update(cx, |input, cx| input.set_value(text, window, cx));
        self.text_mode = true;
        self.status.clear();
        cx.notify();
    }

    fn apply_text(&mut self, cx: &mut Context<Self>) {
        let text = self.text.read(cx).value().to_string();
        self.serial = self.serial.wrapping_add(1);
        let sent = intent::encode(self.serial, Intent::ContextText { text: text.clone() })
            .map_err(|error| error.to_string())
            .and_then(|payload| (self.report)(Value::Text(payload), cx).map_err(|error| error.to_string()));
        match sent {
            Ok(()) => {
                self.entries = context::names(&text);
                self.raw = text;
                self.selected = None;
                self.text_mode = false;
                self.status.clear();
            }
            Err(message) => self.status = message,
        }
        cx.notify();
    }

    fn text_page(&mut self, cx: &mut Context<Self>) -> gpui_kit::Div {
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .child(div().child("One command per line, as named in the Command Palette; a line with just - is a separator. Lines starting with # are comments."))
            .child(Textarea::new(&self.text).h(px(300.0)).aria_label("Context menu file text"))
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(Button::new("context-text-apply").label("Apply text").on_click(cx.listener(|view, _, _, cx| view.apply_text(cx))))
                    .child(Button::new("context-text-back").label("Back to list").on_click(cx.listener(|view, _, _, cx| {
                        view.text_mode = false;
                        view.status.clear();
                        cx.notify();
                    }))),
            )
            .children(
                (!self.status.is_empty())
                    .then(|| div().id("context-error").role(gpui_kit::Role::Alert).text_color(cx.theme().danger).child(self.status.clone())),
            )
    }
}

fn framed(id: &'static str, rows: Vec<gpui_kit::AnyElement>, cx: &Context<ContextView>) -> impl IntoElement {
    div().id(id).h(px(180.0)).border_1().border_color(cx.theme().border).child(div().size_full().children(rows).overflow_y_scrollbar().id((id, 1usize)))
}

impl ContextView {
    fn entry_rows(&self, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        self.entries
            .iter()
            .enumerate()
            .map(|(row, name)| {
                let shown = if name == context::SEPARATOR { "Separator".to_string() } else { name.clone() };
                ListItem::new(("context-entry", row))
                    .selected(self.selected == Some(row))
                    .min_h(px(32.0))
                    .text_sm()
                    .accessibility_label(shown.clone())
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.selected = Some(row);
                        cx.notify();
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(shown))
                    .into_any_element()
            })
            .collect()
    }

    fn candidate_rows(&self, cx: &mut Context<Self>) -> Vec<gpui_kit::AnyElement> {
        self.matching(cx)
            .into_iter()
            .take(VISIBLE_ROWS)
            .enumerate()
            .map(|(row, name)| {
                ListItem::new(("context-candidate", row))
                    .selected(self.picked.as_deref() == Some(name))
                    .min_h(px(32.0))
                    .text_sm()
                    .accessibility_label(name)
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.picked = Some(name.to_string());
                        cx.notify();
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .into_any_element()
            })
            .collect()
    }

    fn edit_buttons(cx: &mut Context<Self>) -> gpui_kit::Div {
        h_flex()
            .flex_wrap()
            .gap_2()
            .child(Button::new("context-up").label("Up").on_click(cx.listener(|view, _, _, cx| view.shift(true, cx))))
            .child(Button::new("context-down").label("Down").on_click(cx.listener(|view, _, _, cx| view.shift(false, cx))))
            .child(Button::new("context-remove").label("Remove").on_click(cx.listener(|view, _, _, cx| view.remove(cx))))
            .child(
                Button::new("context-separator")
                    .label("Add separator")
                    .on_click(cx.listener(|view, _, _, cx| view.add(Some(context::SEPARATOR.to_string()), cx))),
            )
            .child(Button::new("context-reset").label("Default menu").on_click(cx.listener(|view, _, _, cx| view.commit(context::default_names(), cx))))
            .child(Button::new("context-text").label("Edit as text").on_click(cx.listener(|view, _, window, cx| view.show_text(window, cx))))
    }
}

impl Render for ContextView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.text_mode {
            return self.text_page(cx);
        }
        let (current, candidates) = (self.entry_rows(cx), self.candidate_rows(cx));
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .gap_2()
            .child(div().child("Menu entries"))
            .child(framed("context-entries", current, cx))
            .child(Self::edit_buttons(cx))
            .child("Available commands")
            .child(
                Input::new(&self.filter).prefix(Icon::new(IconName::Search).small()).cleanable(true).id("context-filter").aria_label("Filter commands to add"),
            )
            .child(framed("context-candidates", candidates, cx))
            .child(Button::new("context-add").label("Add selected command").on_click(cx.listener(|view, _, _, cx| view.add(view.picked.clone(), cx))))
            .children(
                (!self.status.is_empty())
                    .then(|| div().id("context-error").role(gpui_kit::Role::Alert).text_color(cx.theme().danger).child(self.status.clone())),
            )
    }
}
