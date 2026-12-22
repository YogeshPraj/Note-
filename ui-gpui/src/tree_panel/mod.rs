//! A side panel holding a Kit tree: a header with icon actions, an optional search box, the rows and an empty state.
//! The owner pushes nodes in and hears what the user did; Kit owns selection, expansion and keyboard movement.
mod nodes;

pub use nodes::{NodeKind, TreeNode};

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, Focusable as _, Global, Hsla, InteractiveElement as _, IntoElement, KeyBinding, ParentElement as _,
    Render, ScrollStrategy, SharedString, Styled as _, Subscription, WeakEntity, Window,
    base::actions::Confirm,
    component::{
        ActiveTheme as _, Icon, IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        h_flex,
        input::{Input, InputEvent, InputState},
        list::ListItem,
        tag::Tag,
        tree::{TreeEntry, TreeEvent, TreeState, tree},
        v_flex,
    },
    div,
    prelude::FluentBuilder as _,
    px,
};
use nodes::Facts;
use std::{collections::HashMap, rc::Rc};

const CONTEXT: &str = "NoteppTreePanel";
const ROW_HEIGHT: f32 = 28.;
const HEADING_HEIGHT: f32 = 32.;
const INDENT: f32 = 16.;
const TAGS_SHOWN: usize = 3;

struct Bindings;
impl Global for Bindings {}

/// Kit's tree binds only the arrows; Enter opens the selected row here.
fn bind_once(cx: &mut App) {
    if !cx.has_global::<Bindings>() {
        cx.bind_keys([KeyBinding::new("enter", Confirm { secondary: false }, Some("NoteppTreePanel > Tree"))]);
        cx.set_global(Bindings);
    }
}

/// A header button, or the empty state's button; `key` comes back in [`TreePanelEvent::Action`].
#[derive(Clone)]
pub struct HeaderAction {
    pub key: SharedString,
    pub icon: IconName,
    pub tooltip: SharedString,
}

impl std::fmt::Debug for HeaderAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HeaderAction").field("key", &self.key).field("tooltip", &self.tooltip).finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TreePanelEvent {
    /// An item row was clicked or Enter was pressed on it.
    Activate(SharedString),
    Expanded(SharedString),
    Collapsed(SharedString),
    /// The search text changed.
    Query(String),
    Action(SharedString),
    Close,
}

pub struct TreePanel {
    name: SharedString,
    title: SharedString,
    actions: Vec<HeaderAction>,
    tree: Entity<TreeState>,
    facts: Rc<HashMap<SharedString, Facts>>,
    search: Option<Entity<InputState>>,
    empty: SharedString,
    empty_action: Option<HeaderAction>,
    message: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

impl std::fmt::Debug for TreePanel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TreePanel").field("name", &self.name).field("rows", &self.facts.len()).finish_non_exhaustive()
    }
}

impl EventEmitter<TreePanelEvent> for TreePanel {}

impl TreePanel {
    /// `search` is the search box's placeholder; None leaves the panel without one.
    pub fn new(name: impl Into<SharedString>, title: impl Into<SharedString>, search: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        bind_once(cx);
        let tree = cx.new(|cx| TreeState::new(cx));
        let mut subscriptions = vec![cx.subscribe(&tree, |_, _, event: &TreeEvent, cx| {
            cx.emit(match event {
                TreeEvent::Expanded(id) => TreePanelEvent::Expanded(id.clone()),
                TreeEvent::Collapsed(id) => TreePanelEvent::Collapsed(id.clone()),
            });
        })];
        let search = search.map(|placeholder| {
            let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder.to_owned()));
            subscriptions.push(cx.subscribe(&input, |_, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.emit(TreePanelEvent::Query(input.read(cx).value().to_string()));
                }
            }));
            input
        });
        Self {
            name: name.into(),
            title: title.into(),
            actions: Vec::new(),
            tree,
            facts: Rc::default(),
            search,
            empty: SharedString::default(),
            empty_action: None,
            message: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn set_title(&mut self, title: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.title = title.into();
        cx.notify();
    }

    pub fn set_actions(&mut self, actions: Vec<HeaderAction>, cx: &mut Context<Self>) {
        self.actions = actions;
        cx.notify();
    }

    /// What the panel says, and the button it offers, while it has no rows.
    pub fn set_empty(&mut self, text: impl Into<SharedString>, action: Option<HeaderAction>, cx: &mut Context<Self>) {
        self.empty = text.into();
        self.empty_action = action;
        cx.notify();
    }

    /// A status line under the search box, such as progress.
    pub fn set_message(&mut self, message: Option<SharedString>, cx: &mut Context<Self>) {
        self.message = message;
        cx.notify();
    }

    /// Replace the rows, keeping the selected row selected when it is still there.
    pub fn set_nodes(&mut self, nodes: &[TreeNode], cx: &mut Context<Self>) {
        let mut facts = HashMap::new();
        let items = nodes::items(nodes, &mut facts);
        self.facts = Rc::new(facts);
        self.tree.update(cx, |tree, cx| {
            let selected = tree.selected_item().map(|item| item.id.clone());
            tree.set_items(items, cx);
            let index = selected.and_then(|id| tree.index_of(&id));
            tree.set_selected_index(index, cx);
        });
        cx.notify();
    }

    /// Select a visible row and scroll it into the middle; false when no visible row has that id.
    pub fn reveal(&mut self, id: &SharedString, cx: &mut Context<Self>) -> bool {
        self.tree.update(cx, |tree, cx| {
            let Some(index) = tree.index_of(id) else { return false };
            tree.set_selected_index(Some(index), cx);
            tree.scroll_to_item(index, ScrollStrategy::Center);
            true
        })
    }

    pub fn selected(&self, cx: &App) -> Option<SharedString> {
        self.tree.read(cx).selected_item().map(|item| item.id.clone())
    }

    /// The selected row when it is an item, the one Enter would open.
    pub fn selected_item(&self, cx: &App) -> Option<SharedString> {
        self.selected(cx).filter(|id| self.facts.get(id).is_some_and(|facts| facts.kind == NodeKind::Item))
    }

    pub fn query(&self, cx: &App) -> String {
        self.search.as_ref().map(|input| input.read(cx).value().to_string()).unwrap_or_default()
    }

    pub fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, cx| tree.focus(window, cx));
    }

    /// Put the caret in the search box, when there is one.
    pub fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(input) = &self.search {
            input.focus_handle(cx).focus(window, cx);
        }
    }

    fn confirm(&mut self, _: &Confirm, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected_item(cx) {
            cx.emit(TreePanelEvent::Activate(id));
        }
    }

    fn button(&self, action: &HeaderAction, labelled: bool, cx: &mut Context<Self>) -> Button {
        let key = action.key.clone();
        Button::new(SharedString::from(format!("{}-{}{}", self.name, action.key, if labelled { "-offer" } else { "" })))
            .small()
            .icon(action.icon.clone())
            .accessibility_label(action.tooltip.clone())
            .map(|button| if labelled { button.label(action.tooltip.clone()) } else { button.ghost().tooltip(action.tooltip.clone()) })
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(TreePanelEvent::Action(key.clone()))))
    }

    fn header(&self, muted: Hsla, border: Hsla, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let close = format!("Close {}", self.title);
        h_flex()
            .h(px(HEADING_HEIGHT))
            .flex_none()
            .px_2()
            .gap_1()
            .justify_between()
            .border_b_1()
            .border_color(border)
            .text_color(muted)
            .child(div().min_w_0().truncate().text_sm().child(self.title.clone()))
            .child(
                h_flex().flex_none().children(self.actions.iter().map(|action| self.button(action, false, cx))).child(
                    Button::new(SharedString::from(format!("{}-close", self.name)))
                        .ghost()
                        .small()
                        .icon(IconName::Close)
                        .accessibility_label(close.clone())
                        .tooltip(close)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(TreePanelEvent::Close))),
                ),
            )
    }

    fn empty_state(&self, muted: Hsla, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        v_flex()
            .flex_1()
            .items_center()
            .gap_2()
            .p_4()
            .text_sm()
            .text_color(muted)
            .child(div().text_center().child(self.empty.clone()))
            .children(self.empty_action.as_ref().map(|action| self.button(action, true, cx)))
    }
}

impl Render for TreePanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (muted, border) = (cx.theme().muted_foreground, cx.theme().border);
        let body = if self.facts.is_empty() {
            self.empty_state(muted, cx).into_any_element()
        } else {
            let (facts, panel) = (self.facts.clone(), cx.entity().downgrade());
            div()
                .flex_1()
                .min_h_0()
                .child(tree(&self.tree, move |index, entry, _, _, _| row(index, entry, facts.get(&entry.item().id), muted, &panel)))
                .into_any_element()
        };
        v_flex()
            .id(self.name.clone())
            .key_context(CONTEXT)
            .size_full()
            .min_h_0()
            .capture_action(cx.listener(Self::confirm))
            .child(self.header(muted, border, cx))
            .when_some(self.search.clone(), |panel, search| {
                let name = format!("Search {}", self.title);
                panel.child(div().p_2().child(Input::new(&search).small().cleanable(true).aria_label(name).prefix(Icon::new(IconName::Search).small())))
            })
            .when_some(self.message.clone(), |panel, message| panel.child(div().px_2().pb_1().text_xs().text_color(muted).child(message)))
            .child(body)
    }
}

fn row(index: usize, entry: &TreeEntry, facts: Option<&Facts>, muted: Hsla, panel: &WeakEntity<TreePanel>) -> ListItem {
    let kind = facts.map_or(NodeKind::Item, |facts| facts.kind);
    let open = entry.is_expanded();
    let (arrow, icon) = match kind {
        NodeKind::Folder { .. } => {
            (Some(if open { IconName::ChevronDown } else { IconName::ChevronRight }), Some(if open { IconName::FolderOpen } else { IconName::Folder }))
        }
        NodeKind::Item => (None, Some(IconName::File)),
        NodeKind::Notice => (None, None),
    };
    let depth = f32::from(u16::try_from(entry.depth()).unwrap_or(u16::MAX));
    let tags = facts.map(|facts| facts.tags.iter().take(TAGS_SHOWN).cloned().collect::<Vec<_>>()).unwrap_or_default();
    let (id, panel) = (entry.item().id.clone(), panel.clone());
    ListItem::new(("tree-panel-row", index))
        .h(px(ROW_HEIGHT))
        .pl(px(INDENT * depth + 8.))
        .text_sm()
        .when(kind == NodeKind::Notice, |line| line.text_color(muted))
        .child(
            h_flex()
                .gap_1()
                .min_w_0()
                .child(div().flex_none().size_4().children(arrow.map(|name| Icon::new(name).small().text_color(muted))))
                .children(icon.map(|name| Icon::new(name).small().text_color(muted)))
                .child(div().min_w_0().flex_1().truncate().child(entry.item().label.clone()))
                .children(tags.into_iter().map(|tag| Tag::secondary().small().child(tag))),
        )
        .when(kind == NodeKind::Item, |line| {
            line.on_click(move |_, _, cx| {
                // A panel already dropped has nobody to tell.
                let _panel_gone = panel.update(cx, |_, cx| cx.emit(TreePanelEvent::Activate(id.clone())));
            })
        })
}
