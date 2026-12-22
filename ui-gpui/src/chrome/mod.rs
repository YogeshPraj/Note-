//! Window chrome composed from Kit controls, tabs, menus and notifications.
mod menu;
mod navigation;
mod render;
mod tabs;
mod tools;

use crate::contract::{
    accessibility::{Bar, Exit},
    chrome::{HeaderEvent, MenuEvent, Pill, Segment, StatusEvent, Tab, TabEvent, ToolEvent, ToolItem},
    error::{Result, UiError},
    menu::Entry,
};
use crate::theme::color;
use gpui::component::Icon;
use gpui::{AnyView, AppContext, Context, Entity, EventEmitter, FocusHandle, Render, ScrollHandle, SharedString, Subscription, Window};
pub use menu::{MenuView, PopupEvent};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq)]
pub struct MenuHeading {
    /// Ampersands mark mnemonics, exactly as in the shared popup contract.
    pub label: String,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Default)]
pub struct Header {
    pub title: String,
    pub badge: Option<String>,
    pub dirty: bool,
    pub current: bool,
    /// `None` means the pane cannot be closed; a supplied label is announced verbatim.
    pub close_label: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ChromeLabels {
    pub new_tab: String,
    pub close_tab: String,
    pub tabs: String,
    pub tools: String,
    pub menus: String,
    pub status: String,
}

impl Default for ChromeLabels {
    fn default() -> Self {
        Self {
            new_tab: "New tab".into(),
            close_tab: "Close tab".into(),
            tabs: "Tabs".into(),
            tools: "Tools".into(),
            menus: "Menus".into(),
            status: "Status".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChromeEvent {
    Tab(TabEvent),
    Tool(ToolEvent),
    Menu(MenuEvent),
    Command(usize),
    Header(HeaderEvent),
    Status(StatusEvent),
    Exit(Exit),
    Error(UiError),
    /// Whether an in-window popup requires native child content to be hidden.
    Overlay(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools, reason = "Each chrome area has an independent visibility preference.")]
pub struct Visibility {
    pub menus: bool,
    pub tools: bool,
    pub tabs: bool,
    pub status: bool,
}

impl Default for Visibility {
    fn default() -> Self {
        Self { menus: true, tools: true, tabs: true, status: true }
    }
}

/// One composition root; all commands and their enabled state come from the caller.
/// Subscribe to `ChromeEvent`, mount the entity and update it on the owning UI thread.
pub struct ChromeView {
    labels: ChromeLabels,
    visibility: Visibility,
    tabs: Vec<Tab>,
    tabs_revision: u64,
    selected: Option<usize>,
    tools: Vec<ToolItem<Icon>>,
    disabled: HashSet<usize>,
    pressed: HashSet<usize>,
    /// Tools from this one on belong to the open page: they sit below the tabs.
    page_tools: usize,
    pills: Vec<Pill>,
    menus: Vec<MenuHeading>,
    header: Option<Header>,
    status_left: String,
    segments: Vec<Segment>,
    content: Option<AnyView>,
    menu: Option<Entity<MenuView>>,
    menu_at: gpui::Point<gpui::Pixels>,
    menu_native: bool,
    /// The popup's bottom sits at `menu_at` (the status bar's menus open upwards).
    menu_up: bool,
    /// The mode the title bar was last coloured for.
    dark_title: Option<bool>,
    menu_subscription: Option<Subscription>,
    tabs_focus: FocusHandle,
    new_focus: FocusHandle,
    tool_focus: Vec<Option<FocusHandle>>,
    tool_bounds: Vec<std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>>,
    pill_focus: Vec<FocusHandle>,
    menu_focus: Vec<FocusHandle>,
    menu_bounds: Vec<std::rc::Rc<std::cell::Cell<gpui::Bounds<gpui::Pixels>>>>,
    status_focus: Vec<Option<FocusHandle>>,
    scroll: ScrollHandle,
    /// Hover text for the tab at a strip position; made only when the pointer rests on that tab.
    tab_preview: Option<TabPreview>,
}

type TabPreview = std::rc::Rc<dyn Fn(usize, &gpui::App) -> String>;

impl std::fmt::Debug for ChromeView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChromeView").field("tabs", &self.tabs).field("selected", &self.selected).field("menus", &self.menus).finish_non_exhaustive()
    }
}

impl EventEmitter<ChromeEvent> for ChromeView {}

impl ChromeView {
    pub fn new(labels: ChromeLabels, cx: &mut Context<Self>) -> Self {
        Self {
            labels,
            visibility: Visibility::default(),
            tabs: Vec::new(),
            tabs_revision: 0,
            selected: None,
            tools: Vec::new(),
            disabled: HashSet::new(),
            pressed: HashSet::new(),
            page_tools: usize::MAX,
            pills: Vec::new(),
            menus: Vec::new(),
            header: None,
            status_left: String::new(),
            segments: Vec::new(),
            content: None,
            menu: None,
            menu_at: gpui::Point::default(),
            menu_native: false,
            menu_up: false,
            dark_title: None,
            menu_subscription: None,
            tabs_focus: cx.focus_handle().tab_stop(false),
            new_focus: cx.focus_handle(),
            tool_focus: Vec::new(),
            tool_bounds: Vec::new(),
            pill_focus: Vec::new(),
            menu_focus: Vec::new(),
            menu_bounds: Vec::new(),
            status_focus: Vec::new(),
            scroll: ScrollHandle::new(),
            tab_preview: None,
        }
    }

    /// Hover text for tabs other than the selected one (a preview of their text, as in the wx strip).
    pub fn set_tab_preview(&mut self, preview: impl Fn(usize, &gpui::App) -> String + 'static) {
        self.tab_preview = Some(std::rc::Rc::new(preview));
    }

    /// # Errors
    /// Rejects selection outside the supplied tabs.
    pub fn set_tabs(&mut self, tabs: Vec<Tab>, selected: Option<usize>, cx: &mut Context<Self>) -> Result<()> {
        if selected.is_some_and(|index| index >= tabs.len()) {
            return Err(UiError::InvalidInput("Selected tab does not exist"));
        }
        self.tabs = tabs;
        self.tabs_revision = self.tabs_revision.saturating_add(1);
        self.selected = selected;
        if let Some(selected) = selected {
            self.scroll.scroll_to_item(selected);
        }
        cx.notify();
        Ok(())
    }

    pub fn set_tools<Image: Into<Icon>>(&mut self, items: Vec<ToolItem<Image>>, pills: Vec<Pill>, cx: &mut Context<Self>) {
        self.tools = items
            .into_iter()
            .map(|item| match item {
                ToolItem::Separator => ToolItem::Separator,
                ToolItem::Button { cmd, tip, icon, faded } => ToolItem::Button { cmd, tip, icon: icon.map(Into::into), faded: faded.map(Into::into) },
            })
            .collect();
        self.tool_focus = self.tools.iter().map(|item| matches!(item, ToolItem::Button { .. }).then(|| cx.focus_handle())).collect();
        self.page_tools = usize::MAX;
        self.tool_bounds = self.tools.iter().map(|_| std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::default()))).collect();
        self.set_pills(pills, cx);
        cx.notify();
    }

    /// # Errors
    /// Rejects IDs not present in the caller's toolbar.
    pub fn set_tool_enabled(&mut self, cmd: usize, enabled: bool, cx: &mut Context<Self>) -> Result<()> {
        if !self.tools.iter().any(|item| matches!(item, ToolItem::Button { cmd: id, .. } if *id == cmd)) && !self.pills.iter().any(|pill| pill.cmd == cmd) {
            return Err(UiError::InvalidInput("Unknown toolbar command"));
        }
        if enabled {
            self.disabled.remove(&cmd);
        } else {
            self.disabled.insert(cmd);
        }
        cx.notify();
        Ok(())
    }

    pub fn set_menus(&mut self, menus: Vec<MenuHeading>, cx: &mut Context<Self>) {
        if self.menus == menus {
            return;
        }
        self.menu_focus.resize_with(menus.len(), || cx.focus_handle());
        self.menu_bounds.resize_with(menus.len(), || std::rc::Rc::new(std::cell::Cell::new(gpui::Bounds::default())));
        self.menus = menus;
        if self.menu.take().is_some() {
            cx.emit(ChromeEvent::Overlay(false));
        }
        self.menu_subscription = None;
        cx.notify();
    }

    pub fn set_header(&mut self, header: Option<Header>, cx: &mut Context<Self>) {
        self.header = header;
        cx.notify();
    }

    /// Hidden bars retain their models but are not rendered or keyboard targets.
    pub fn set_visibility(&mut self, visibility: Visibility, window: &mut Window, cx: &mut Context<Self>) {
        if self.visibility == visibility {
            return;
        }
        let hidden_focus = (!visibility.tabs && (self.tabs_focus.contains_focused(window, cx) || self.new_focus.is_focused(window)))
            || (!visibility.menus && self.menu_focus.iter().any(|focus| focus.is_focused(window)))
            || (!visibility.tools && self.tool_focus.iter().flatten().chain(&self.pill_focus).any(|focus| focus.is_focused(window)))
            || (!visibility.status && self.status_focus.iter().flatten().any(|focus| focus.is_focused(window)));
        self.visibility = visibility;
        if hidden_focus {
            cx.emit(ChromeEvent::Exit(Exit::Editor));
        }
        cx.notify();
    }

    /// The first segment is rightmost, matching the shared/wx presentation contract.
    pub fn set_status(&mut self, left: String, segments: Vec<Segment>, cx: &mut Context<Self>) {
        self.status_focus.resize_with(segments.len(), || None);
        for (index, segment) in segments.iter().enumerate() {
            if self.segments.get(index).and_then(|old| old.id) != segment.id {
                self.status_focus[index] = segment.id.map(|_| cx.focus_handle());
            }
        }
        self.status_left = left;
        self.segments = segments;
        cx.notify();
    }

    pub fn set_content<T: Render>(&mut self, content: Entity<T>, cx: &mut Context<Self>) {
        self.content = Some(content.into());
        cx.notify();
    }

    /// # Errors
    /// Rejects stale tab indices. Events request changes; only the caller mutates its tab model.
    pub fn tab_event(&self, event: TabEvent, cx: &mut Context<Self>) -> Result<()> {
        let valid = match event {
            TabEvent::New => true,
            TabEvent::Select(index) | TabEvent::Close(index) | TabEvent::Context(index, _, _) => index < self.tabs.len(),
            TabEvent::Move(from, to) => from < self.tabs.len() && to < self.tabs.len() && from != to,
        };
        if !valid {
            return Err(UiError::InvalidInput("Invalid tab event"));
        }
        cx.emit(ChromeEvent::Tab(event));
        Ok(())
    }

    /// # Errors
    /// Plain text segments are not actionable; the segment's identity is never its array index.
    pub fn status_event(&self, index: usize, at: (i32, i32), cx: &mut Context<Self>) -> Result<()> {
        let id = self.segments.get(index).and_then(|segment| segment.id).ok_or(UiError::InvalidInput("Status segment is not actionable"))?;
        cx.emit(ChromeEvent::Status(StatusEvent::Clicked(id, at.0, at.1)));
        Ok(())
    }

    /// # Errors
    /// Rejects stale menu indices.
    pub fn open_menu(&mut self, index: usize, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if !self.visibility.menus {
            return Err(UiError::InvalidInput("Menus are hidden"));
        }
        let heading = self.menus.get(index).ok_or(UiError::InvalidInput("Unknown menu"))?;
        let entries = heading.entries.clone();
        if entries.is_empty() {
            return Err(UiError::InvalidInput("Menu has no entries"));
        }
        let (x, y) = coordinates(at);
        cx.emit(ChromeEvent::Menu(MenuEvent::Open(index, x, y)));
        self.open_popup(entries, at, window, cx)
    }

    /// Present a caller-owned context menu through the same owner-bound Kit popup.
    ///
    /// # Errors
    /// Rejects empty menus without dismissing an existing popup.
    pub fn open_popup(&mut self, entries: Vec<Entry>, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if entries.is_empty() {
            return Err(UiError::InvalidInput("Menu has no entries"));
        }
        let popup = cx.new(|cx| MenuView::new(entries, window, cx));
        self.menu_subscription = Some(cx.subscribe(&popup, |view, _, event, cx| {
            if let PopupEvent::Command(id) = event {
                cx.emit(ChromeEvent::Command(*id));
            }
            view.menu = None;
            cx.emit(ChromeEvent::Overlay(false));
            cx.notify();
        }));
        popup.update(cx, |popup, cx| popup.focus(window, cx));
        self.menu = Some(popup);
        self.menu_at = at;
        self.menu_up = false;
        self.menu_native = gpui::base::popups_beyond_window(cx) && window.supports_popup_layers();
        cx.emit(ChromeEvent::Overlay(!self.menu_native));
        cx.notify();
        Ok(())
    }

    /// # Errors
    /// Rejects missing menu mnemonics without changing focus or the current popup.
    pub fn open_mnemonic(&mut self, letter: char, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        let index = self
            .menus
            .iter()
            .position(|menu| {
                let (label, marked) = crate::contract::mnemonic::split_mnemonic(&menu.label);
                marked.and_then(|index| label.chars().nth(index)).is_some_and(|ch| ch.eq_ignore_ascii_case(&letter))
            })
            .ok_or(UiError::InvalidInput("Unknown menu mnemonic"))?;
        let bounds = self.menu_bounds[index].get();
        self.open_menu(index, gpui::point(bounds.origin.x, bounds.bottom()), window, cx)
    }

    pub(super) fn tool_event(&self, cmd: usize, cx: &mut Context<Self>) {
        let exists =
            self.tools.iter().any(|item| matches!(item, ToolItem::Button { cmd: id, .. } if *id == cmd)) || self.pills.iter().any(|pill| pill.cmd == cmd);
        if exists && !self.disabled.contains(&cmd) {
            cx.emit(ChromeEvent::Tool(ToolEvent::Command(cmd)));
        }
    }
}

#[allow(clippy::cast_possible_truncation)]
pub(super) fn coordinates(at: gpui::Point<gpui::Pixels>) -> (i32, i32) {
    (at.x.as_f32().round() as i32, at.y.as_f32().round() as i32)
}

/// Non-blocking, focus-preserving Kit notification using the shared severity.
pub fn notify(message: impl Into<SharedString>, tone: crate::contract::chrome::Tone, window: &mut Window, cx: &mut gpui::App) {
    use gpui::component::{WindowExt, notification::Notification};
    let message = message.into();
    let notification = match tone {
        crate::contract::chrome::Tone::Info => Notification::info(message),
        crate::contract::chrome::Tone::Error => Notification::error(message),
    };
    window.push_notification(notification, cx);
}
