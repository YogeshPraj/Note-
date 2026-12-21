//! Kit owns menu layout, pointer/arrow navigation, submenus and dismissal.
use crate::contract::{
    error::{Result, UiError},
    menu::{Entry, by_mnemonic},
};
use gpui::component::{
    ActiveTheme, Side,
    menu::{PopupMenu, PopupMenuItem},
};
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, Styled,
    Subscription, Window, div, prelude::FluentBuilder,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PopupEvent {
    Command(usize),
    Dismissed,
}

#[derive(Clone)]
struct Node {
    path: Vec<usize>,
    entries: Vec<Entry>,
    popup: Entity<PopupMenu>,
}

/// A popup renderer. Mount in a positioned/anchored overlay and call `focus`.
/// Labels and effective shortcut strings are rendered verbatim after mnemonic parsing.
pub struct MenuView {
    entries: Vec<Entry>,
    nodes: Vec<Node>,
    current: Vec<usize>,
    previous_focus: Option<FocusHandle>,
    closed: bool,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for MenuView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MenuView").field("entries", &self.entries).field("current", &self.current).field("closed", &self.closed).finish_non_exhaustive()
    }
}

impl EventEmitter<PopupEvent> for MenuView {}

impl MenuView {
    pub fn new(entries: Vec<Entry>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let nodes = Rc::new(RefCell::new(Vec::new()));
        let owner = cx.entity().downgrade();
        let handler: Handler = Rc::new(move |id, window, cx| {
            if let Some(owner) = owner.upgrade() {
                owner.update(cx, |view, cx| view.finish(PopupEvent::Command(id), window, cx));
            }
        });
        PopupMenu::build(window, cx, |popup, window, cx| fill(popup, &entries, &[], &handler, &nodes, window, cx));
        let nodes = nodes.take();
        let subscriptions = nodes
            .iter()
            .map(|node| {
                cx.subscribe_in(&node.popup, window, |view, _, _: &DismissEvent, window, cx| {
                    view.finish(PopupEvent::Dismissed, window, cx);
                })
            })
            .collect();
        Self { entries, nodes, current: Vec::new(), previous_focus: window.focused(cx), closed: false, _subscriptions: subscriptions }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(node) = self.nodes.iter().find(|node| node.path == self.current) {
            node.popup.focus_handle(cx).focus(window, cx);
        }
    }

    /// Activate a supplied menu path. Disabled rows and submenus never dispatch commands.
    ///
    /// # Errors
    /// Returns invalid input for missing paths, separators, disabled commands or submenu headings.
    pub fn activate(&mut self, path: &[usize], window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let entry = entry_at(&self.entries, path).ok_or(UiError::InvalidInput("Unknown menu path"))?;
        if let Entry::Item(item) = entry
            && item.enabled
            && !self.closed
        {
            self.finish(PopupEvent::Command(item.id), window, cx);
            return Ok(());
        }
        Err(UiError::InvalidInput("Menu path is not an enabled command"))
    }

    fn finish(&mut self, event: PopupEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        if let Some(focus) = &self.previous_focus {
            focus.focus(window, cx);
        }
        self.complete(event, cx);
    }

    pub(super) fn dismiss_for_native_input(&mut self, cx: &mut Context<Self>) {
        self.complete(PopupEvent::Dismissed, cx);
    }

    fn complete(&mut self, event: PopupEvent, cx: &mut Context<Self>) {
        if !self.closed {
            self.closed = true;
            cx.emit(event);
            cx.notify();
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "left" && !self.current.is_empty() {
            self.current.pop();
            self.focus(window, cx);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if event.keystroke.modifiers.control || event.keystroke.modifiers.platform {
            return;
        }
        let key = &event.keystroke.key;
        let mut chars = key.chars();
        let Some(ch) = chars.next().filter(|_| chars.next().is_none()) else { return };
        let Some(node) = self.nodes.iter().find(|node| node.popup.focus_handle(cx).is_focused(window)).cloned() else { return };
        let Some(index) = by_mnemonic(&node.entries, ch, None) else { return };
        let mut path = node.path;
        path.push(index);
        match node.entries.get(index) {
            Some(Entry::Sub { .. }) => {
                self.current = path;
                self.focus(window, cx);
                cx.notify();
            }
            Some(Entry::Item(item)) if item.enabled => self.finish(PopupEvent::Command(item.id), window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }
}

impl Focusable for MenuView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.nodes.iter().find(|node| node.path == self.current).map_or_else(|| cx.focus_handle(), |node| node.popup.focus_handle(cx))
    }
}

impl Render for MenuView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .items_start()
            .capture_key_down(cx.listener(Self::key))
            .children(self.nodes.iter().find(|node| node.path == self.current).filter(|_| !self.closed).map(|node| node.popup.clone()))
    }
}

type Handler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type Nodes = Rc<RefCell<Vec<Node>>>;

fn fill(
    mut popup: PopupMenu,
    entries: &[Entry],
    path: &[usize],
    handler: &Handler,
    nodes: &Nodes,
    window: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    nodes.borrow_mut().push(Node { path: path.to_vec(), entries: entries.to_vec(), popup: cx.entity() });
    popup = popup.check_side(Side::Right).scrollable(true).max_h(window.viewport_size().height * 0.9);
    for (index, entry) in entries.iter().enumerate() {
        popup = match entry {
            Entry::Sep => popup.separator(),
            Entry::Item(item) => popup.item(command_row(entry, item, handler.clone())),
            Entry::Sub { items, .. } => {
                let (items, handler, nodes) = (items.clone(), handler.clone(), nodes.clone());
                let mut child_path = path.to_vec();
                child_path.push(index);
                popup.submenu(entry.display().0, window, cx, move |popup, window, cx| fill(popup, &items, &child_path, &handler, &nodes, window, cx))
            }
        };
    }
    popup
}

fn command_row(entry: &Entry, item: &crate::contract::menu::Item, handler: Handler) -> PopupMenuItem {
    let (label, mnemonic) = entry.display();
    let (shortcut, swatch, id, checked) = (item.accel.clone(), item.swatch, item.id, item.check == Some(true));
    PopupMenuItem::element(move |_, cx| {
        let spacing = crate::contract::theme::Theme::default().spacing;
        div()
            .flex()
            .flex_1()
            .items_center()
            .gap(crate::theme::length(spacing.md))
            .when_some(swatch, |row, color| {
                row.child(
                    div()
                        .size(crate::theme::length(spacing.md))
                        .bg(super::color(color))
                        .border_1()
                        .border_color(cx.theme().border)
                        .when(checked, |swatch| swatch.border_2().border_color(cx.theme().ring)),
                )
            })
            .child(mnemonic_text(&label, mnemonic))
            .child(div().flex_1())
            .child(div().text_color(cx.theme().muted_foreground).child(shortcut.clone()))
    })
    .accessibility_label(command_name(entry, item))
    .checked(item.check == Some(true))
    .disabled(!item.enabled)
    .on_click(move |_, window, cx| handler(id, window, cx))
}

fn command_name(entry: &Entry, item: &crate::contract::menu::Item) -> String {
    let mut name = entry.display().0;
    if !item.accel.is_empty() {
        name.push(' ');
        name.push_str(&item.accel);
    }
    if item.check == Some(false) {
        name.push_str(", not checked");
    }
    name
}

fn mnemonic_text(label: &str, mnemonic: Option<usize>) -> gpui::StyledText {
    let range = mnemonic.and_then(|index| label.char_indices().nth(index).map(|(start, ch)| start..start + ch.len_utf8()));
    gpui::StyledText::new(label.to_owned()).with_highlights(
        range.into_iter().map(|range| (range, gpui::HighlightStyle { underline: Some(gpui::UnderlineStyle::default()), ..Default::default() })),
    )
}

fn entry_at<'a>(entries: &'a [Entry], path: &[usize]) -> Option<&'a Entry> {
    let (head, rest) = path.split_first()?;
    let entry = entries.get(*head)?;
    if rest.is_empty() {
        Some(entry)
    } else if let Entry::Sub { items, .. } = entry {
        entry_at(items, rest)
    } else {
        None
    }
}
