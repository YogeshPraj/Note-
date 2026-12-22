//! A Kit input/list with the shared picker's ranking and keyboard semantics.
mod rows;

use crate::contract::{
    error::{Result, UiError},
    quick_pick::{Item, Nav, navigate},
};
use gpui::TestSupportExt as _;
use gpui::component::{
    Icon, IconName, IndexPath, Sizable,
    input::{Input, InputEvent, InputState},
    list::{List, ListEvent, ListState},
};
use gpui::{
    AppContext, Context, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString,
    Styled, Subscription, Window, div,
};
use gpui::{Global, KeyBinding, NoAction};
use rows::Rows;

struct PickerBindings;
impl Global for PickerBindings {}

fn bind_navigation(cx: &mut gpui::App) {
    if !cx.has_global::<PickerBindings>() {
        cx.bind_keys(["escape", "enter", "up", "down", "pageup", "pagedown"].into_iter().map(|key| KeyBinding::new(key, NoAction, Some("NoteppQuickPick"))));
        cx.set_global(PickerBindings);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QuickPickEvent {
    Activated(usize),
    Cancelled,
}

pub struct QuickPickView {
    input: Entity<InputState>,
    list: Entity<ListState<Rows>>,
    name: SharedString,
    query: String,
    page: i32,
    closed: bool,
    previous_focus: Option<FocusHandle>,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for QuickPickView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QuickPickView").field("query", &self.query).field("closed", &self.closed).finish_non_exhaustive()
    }
}

impl EventEmitter<QuickPickEvent> for QuickPickView {}

impl QuickPickView {
    /// # Errors
    /// The visible limit and keyboard page size must be positive and fit the shared navigation model.
    pub fn new(name: impl Into<SharedString>, items: Vec<Item>, limit: usize, page: i32, window: &mut Window, cx: &mut Context<Self>) -> Result<Self> {
        Self::validate(limit, page)?;
        Ok(Self::build(name.into(), items, limit, page, window, cx))
    }

    /// Fallible entity construction without an infallible `AppContext::new` callback at the call site.
    ///
    /// # Errors
    /// The visible limit and keyboard page size must be positive and fit the shared navigation model.
    pub fn mount(name: impl Into<SharedString>, items: Vec<Item>, limit: usize, page: i32, window: &mut Window, cx: &mut gpui::App) -> Result<Entity<Self>> {
        Self::validate(limit, page)?;
        let name = name.into();
        Ok(cx.new(|cx| Self::build(name, items, limit, page, window, cx)))
    }

    fn build(name: SharedString, items: Vec<Item>, limit: usize, page: i32, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_navigation(cx);
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter"));
        let mut rows = Rows { items, ranked: Vec::new(), selected: None, limit };
        rows.filter("");
        let list = cx.new(|cx| ListState::new(rows, window, cx).searchable(false));
        list.update(cx, |list, cx| {
            let selected = list.delegate().selected;
            list.set_selected_index(selected, window, cx);
        });
        let subscriptions = vec![
            cx.subscribe_in(&input, window, |view, input, event, window, cx| {
                if matches!(event, InputEvent::Change) {
                    let query = input.read(cx).value().to_string();
                    view.refilter(&query, window, cx);
                }
            }),
            cx.subscribe_in(&list, window, |view, list, event, window, cx| {
                if let ListEvent::Confirm(index) = event {
                    let id = list.read(cx).delegate().item(index.row).map(|item| item.id);
                    if let Some(id) = id {
                        view.finish(QuickPickEvent::Activated(id), window, cx);
                    }
                }
            }),
        ];
        Self { input, list, name, query: String::new(), page, closed: false, previous_focus: window.focused(cx), _subscriptions: subscriptions }
    }

    fn validate(limit: usize, page: i32) -> Result<()> {
        if limit == 0 || i32::try_from(limit).is_err() || page <= 0 {
            return Err(UiError::InvalidInput("Quick pick needs a positive bounded limit and page size"));
        }
        Ok(())
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.focus_handle(cx).focus(window, cx);
    }

    pub fn selected_id(&self, cx: &gpui::App) -> Option<usize> {
        let rows = self.list.read(cx).delegate();
        rows.selected.and_then(|index| rows.item(index.row)).map(|item| item.id)
    }

    pub fn ranked_ids(&self, cx: &gpui::App) -> Vec<usize> {
        let rows = self.list.read(cx).delegate();
        rows.ranked.iter().filter_map(|index| rows.items.get(*index).map(|item| item.id)).collect()
    }

    pub fn set_items(&mut self, items: Vec<Item>, window: &mut Window, cx: &mut Context<Self>) {
        self.list.update(cx, |list, _| list.delegate_mut().items = items);
        self.refilter(&self.query.clone(), window, cx);
    }

    pub fn set_query(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value(query.to_owned(), window, cx));
        self.refilter(query, window, cx);
    }

    fn refilter(&mut self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        query.clone_into(&mut self.query);
        self.list.update(cx, |list, cx| {
            list.delegate_mut().filter(query);
            list.set_selected_index(list.delegate().selected, window, cx);
            cx.notify();
        });
        cx.notify();
    }

    fn finish(&mut self, event: QuickPickEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.closed {
            self.closed = true;
            if let Some(focus) = &self.previous_focus {
                focus.focus(window, cx);
            }
            cx.emit(event);
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let nav = match event.keystroke.key.as_str() {
            "up" => Some(Nav::Up),
            "down" => Some(Nav::Down),
            "pageup" => Some(Nav::PageUp),
            "pagedown" => Some(Nav::PageDown),
            "enter" => {
                if let Some(id) = self.selected_id(cx) {
                    self.finish(QuickPickEvent::Activated(id), window, cx);
                }
                cx.stop_propagation();
                return;
            }
            "escape" => {
                self.finish(QuickPickEvent::Cancelled, window, cx);
                cx.stop_propagation();
                return;
            }
            _ => None,
        };
        if let Some(nav) = nav {
            self.navigate(nav, window, cx);
            cx.stop_propagation();
        }
    }

    pub fn navigate(&mut self, nav: Nav, window: &mut Window, cx: &mut Context<Self>) {
        self.list.update(cx, |list, cx| {
            let rows = list.delegate();
            let selected = rows.selected.and_then(|index| i32::try_from(index.row).ok()).unwrap_or(-1);
            let count = i32::try_from(rows.ranked.len()).unwrap_or(i32::MAX);
            let next = navigate(selected, count, self.page, nav);
            list.set_selected_index(usize::try_from(next).ok().map(IndexPath::new), window, cx);
            cx.notify();
        });
        cx.notify();
    }
}

impl Focusable for QuickPickView {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for QuickPickView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.closed {
            return div().into_any_element();
        }
        let spacing = crate::contract::theme::Theme::default().spacing;
        div()
            .id("quick-pick")
            .test_support()
            .key_context("NoteppQuickPick")
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .p(crate::theme::length(spacing.xl))
            .gap(crate::theme::length(spacing.md))
            .text_sm()
            .capture_key_down(cx.listener(Self::key))
            .child(self.name.clone())
            .child(Input::new(&self.input).prefix(Icon::new(IconName::Search).small()).cleanable(true).id("quick-pick-filter").aria_label(self.name.clone()))
            .child(div().flex_1().min_h_0().child(List::new(&self.list)))
            .into_any_element()
    }
}
