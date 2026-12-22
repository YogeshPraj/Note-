//! The content area under the tool bar: workspace tree, the main editor, the docked pane with its draggable divider, the
//! side list and the Quick Open / Windows overlay. All colours come from the theme.
use super::{
    host::State,
    pane::{DockPane, Event, Pane, TreePane},
    side::SidePane,
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, AnyView, AnyWindowHandle, AppContext as _, Context, DragMoveEvent, EventEmitter, FocusHandle, Hsla, InteractiveElement as _, IntoElement,
    MouseButton, ParentElement as _, Pixels, Render, StatefulInteractiveElement as _, Styled as _, UniformListScrollHandle, Window,
    component::ActiveTheme as _, div, prelude::FluentBuilder as _, px, relative,
};
use notepp_core::{dock_layout, dock_layout::PaneHeading, session::DockSide};

pub(super) const TREE_WIDTH: f32 = 260.;
pub(super) const HEADING_HEIGHT: f32 = 32.;
const DIVIDER: f32 = 6.;
/// The share limits are the layout model's; the workbench only clamps what a drag produces.
const SHARE_RANGE: (u32, u32) = (100, 900);

#[derive(Clone, Copy)]
pub(super) struct Colors {
    pub(super) background: Hsla,
    pub(super) foreground: Hsla,
    pub(super) muted: Hsla,
    pub(super) border: Hsla,
    pub(super) active: Hsla,
}

impl Colors {
    pub(super) fn of(cx: &Context<Workbench>) -> Self {
        let theme = cx.theme();
        Self { background: theme.background, foreground: theme.foreground, muted: theme.muted_foreground, border: theme.border, active: theme.list_active }
    }
}

#[derive(Clone)]
struct SplitDrag;

impl Render for SplitDrag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

pub(crate) struct Workbench {
    pub(super) main: Option<AnyView>,
    pub(super) main_heading: Option<PaneHeading>,
    pub(super) dock: Option<DockPane>,
    pub(super) tree: Option<TreePane>,
    pub(super) side: Option<SidePane>,
    pub(super) side_scroll: UniformListScrollHandle,
    pub(super) side_focus: FocusHandle,
    /// The highlighted row of the Clipboard History panel.
    pub(super) side_cursor: Option<usize>,
    pub(super) overlay: Option<AnyView>,
    pub(super) tree_panel: gpui_kit::Entity<notepp_ui_gpui::tree_panel::TreePanel>,
    /// The exact path behind each tree panel id.
    pub(super) tree_paths: std::collections::HashMap<gpui_kit::SharedString, std::path::PathBuf>,
    /// The Personal Library panel, shown under the folder tree.
    pub(super) library: Option<AnyView>,
    /// The Find panel, docked along the bottom under every tab rather than inside one.
    search: Option<AnyView>,
    _tree_events: gpui_kit::Subscription,
    pub(super) state: State,
}

impl EventEmitter<Event> for Workbench {}

impl std::fmt::Debug for Workbench {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Workbench").field("docked", &self.dock.is_some()).field("tree", &self.tree.is_some()).finish_non_exhaustive()
    }
}

impl Workbench {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (tree_panel, tree_events) = Self::tree_panel(window, cx);
        Self {
            main: None,
            main_heading: None,
            dock: None,
            tree: None,
            side: None,
            side_scroll: UniformListScrollHandle::new(),
            side_focus: cx.focus_handle(),
            side_cursor: None,
            overlay: None,
            tree_panel,
            tree_paths: std::collections::HashMap::new(),
            library: None,
            search: None,
            _tree_events: tree_events,
            state: State::default(),
        }
    }

    pub(crate) fn set_main(&mut self, view: Option<AnyView>, heading: Option<PaneHeading>, cx: &mut Context<Self>) {
        self.main = view;
        self.main_heading = heading;
        cx.notify();
    }

    pub(crate) fn set_dock(&mut self, dock: Option<DockPane>, cx: &mut Context<Self>) {
        self.dock = dock;
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn overlay_query(&self, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(overlay) = &self.state.overlay {
            overlay.view.update(cx, |view, cx| view.set_query(query, window, cx));
        }
    }

    #[cfg(test)]
    pub(crate) fn overlay_ids(&self, cx: &gpui_kit::App) -> Option<Vec<usize>> {
        self.state.overlay.as_ref().map(|overlay| overlay.view.read(cx).ranked_ids(cx))
    }

    pub(crate) fn set_search(&mut self, search: Option<AnyView>, cx: &mut Context<Self>) {
        self.search = search;
        cx.notify();
    }

    pub(crate) fn set_library(&mut self, library: Option<AnyView>, cx: &mut Context<Self>) {
        self.library = library;
        cx.notify();
    }

    /// The folder tree over the library, in one column on the leading side.
    fn render_left(&self, colors: Colors) -> impl IntoElement + use<> {
        let both = self.tree.is_some() && self.library.is_some();
        div()
            .w(px(TREE_WIDTH))
            .max_w(relative(0.3))
            .min_w_0()
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(colors.border)
            .when(self.tree.is_some(), |column| column.child(div().flex_1().min_h_0().child(self.tree_panel.clone())))
            .when_some(self.library.clone(), |column, library| {
                column.child(div().flex_1().min_h_0().when(both, |pane| pane.border_t_1().border_color(colors.border)).child(library))
            })
    }

    pub(crate) fn set_overlay(&mut self, overlay: Option<AnyView>, cx: &mut Context<Self>) {
        self.overlay = overlay;
        cx.notify();
    }

    pub(crate) fn main_doc(&self) -> Option<u64> {
        self.state.main_doc
    }

    /// Remember the document the main pane shows; a page that is not a document leaves the memory as it was.
    pub(crate) fn remember_main(&mut self, doc: Option<u64>) {
        self.state.main_doc = doc.or(self.state.main_doc);
    }

    pub(crate) fn add_float(&mut self, doc: u64, handle: AnyWindowHandle, host: crate::application::layout::FloatChrome) {
        self.state.floats.insert(doc, handle);
        self.state.hosts.insert(doc, host);
    }

    /// The chrome and owner of the floating window `handle`, when it is one.
    pub(crate) fn float_host(&self, handle: AnyWindowHandle) -> Option<crate::application::layout::FloatChrome> {
        let doc = self.state.floats.iter().find_map(|(doc, float)| (*float == handle).then_some(*doc))?;
        self.state.hosts.get(&doc).cloned()
    }

    /// The media page hosted by the floating window of `doc`, if that window shows one.
    pub(crate) fn float_media(&self, doc: u64) -> Option<gpui_kit::Entity<crate::media::Media>> {
        self.state.hosts.get(&doc)?.media.clone()
    }

    /// Record a refused release; true only the first time, so the same failure is reported once.
    pub(crate) fn release_refused(&mut self, id: u64) -> bool {
        self.state.release_refused.insert(id)
    }

    pub(crate) fn release_done(&mut self, id: u64) {
        self.state.release_refused.remove(&id);
    }

    pub(crate) fn set_main_window(&mut self, handle: AnyWindowHandle) {
        self.state.main = Some(handle);
    }

    pub(crate) fn set_strip_active(&mut self, id: u64) {
        self.state.strip_active = Some(id);
    }

    pub(crate) fn strip_active(&self) -> Option<u64> {
        self.state.strip_active
    }

    pub(crate) fn main_window(&self) -> Option<AnyWindowHandle> {
        self.state.main
    }

    /// Record a floating window's title; true when it differs from the last one.
    pub(crate) fn title_changed(&mut self, doc: u64, title: &str) -> bool {
        if self.state.titles.get(&doc).is_some_and(|last| last == title) {
            return false;
        }
        self.state.titles.insert(doc, title.to_owned());
        true
    }

    pub(crate) fn take_float(&mut self, doc: u64) -> Option<AnyWindowHandle> {
        self.state.titles.remove(&doc);
        self.state.hosts.remove(&doc);
        self.state.floats.remove(&doc)
    }

    /// Record a media move in flight; false (and nothing changes) when that page is already moving.
    pub(crate) fn add_move(&mut self, id: u64, pending: crate::application::layout::PendingMove) -> bool {
        if self.state.moves.contains_key(&id) {
            return false;
        }
        self.state.moves.insert(id, pending);
        true
    }

    pub(crate) fn take_move(&mut self, id: u64) -> Option<crate::application::layout::PendingMove> {
        self.state.moves.remove(&id)
    }

    pub(crate) fn floats(&self) -> Vec<(u64, AnyWindowHandle)> {
        self.state.floats.iter().map(|(&doc, &handle)| (doc, handle)).collect()
    }

    fn drag(&mut self, event: &DragMoveEvent<SplitDrag>, cx: &mut Context<Self>) {
        let Some(dock) = &mut self.dock else { return };
        let (at, origin, room) = if dock.side.side_by_side() {
            (event.event.position.x, event.bounds.origin.x, event.bounds.size.width)
        } else {
            (event.event.position.y, event.bounds.origin.y, event.bounds.size.height)
        };
        let whole = |pixels: Pixels| crate::platform::pixel_integer(pixels.into());
        let Some(share) = dock_layout::share_from(dock.side, whole(at - origin), whole(room)) else { return };
        let share = share.clamp(SHARE_RANGE.0, SHARE_RANGE.1);
        if share != dock.share {
            dock.share = share;
            cx.emit(Event::Share(share));
            cx.notify();
        }
    }

    fn pane(pane: Pane, heading: Option<&PaneHeading>, body: Option<AnyView>, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        div()
            .id(if pane == Pane::Main { "main-pane" } else { "dock-pane" })
            .test_support()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, _, _, cx| cx.emit(Event::Pane(pane))))
            .when_some(heading, |pane_view, heading| pane_view.child(Self::heading(pane, heading, colors, cx)))
            .child(div().flex_1().min_h_0().min_w_0().children(body))
            .into_any_element()
    }

    fn heading(pane: Pane, heading: &PaneHeading, colors: Colors, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let text = format!("{}{}", if heading.modified { "* " } else { "" }, heading.title);
        div()
            .h(px(HEADING_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(colors.border)
            .when(heading.current, |bar| bar.bg(colors.active))
            .text_color(if heading.current { colors.foreground } else { colors.muted })
            .child(text)
            .when(pane == Pane::Dock, |bar| bar.child(back_button(cx)))
    }

    fn editors(&self, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let main_heading = self.dock.as_ref().and(self.main_heading.as_ref());
        let main = Self::pane(Pane::Main, main_heading, self.main.clone(), colors, cx);
        let Some(dock) = self.dock.clone() else {
            return div().flex_1().min_w_0().min_h_0().child(main).into_any_element();
        };
        let share = relative(f32::from(u16::try_from(dock.share).unwrap_or(400)) / 1000.);
        let sized = |pane: AnyElement| {
            let frame = div().flex_none().overflow_hidden();
            if dock.side.side_by_side() { frame.w(share).h_full().child(pane) } else { frame.h(share).w_full().child(pane) }
        };
        let docked = sized(Self::pane(Pane::Dock, Some(&dock.heading), Some(dock.view.clone()), colors, cx));
        let divider = Self::divider(dock.side, colors);
        let rest = div().flex_1().min_w_0().min_h_0().child(main);
        let first = dock.side.dock_first();
        let split = div()
            .id("split")
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .when(!dock.side.side_by_side(), gpui_kit::Styled::flex_col)
            .on_drag_move::<SplitDrag>(cx.listener(|this, event: &DragMoveEvent<SplitDrag>, _, cx| this.drag(event, cx)));
        let split = if first { split.child(docked).child(divider).child(rest) } else { split.child(rest).child(divider).child(docked) };
        split.into_any_element()
    }

    fn divider(side: DockSide, colors: Colors) -> AnyElement {
        let line = div().id("divider").flex_none().bg(colors.border).hover(|style| style.bg(colors.active));
        let line = if side.side_by_side() { line.w(px(DIVIDER)).h_full().cursor_col_resize() } else { line.h(px(DIVIDER)).w_full().cursor_row_resize() };
        line.on_drag(SplitDrag, |drag, _, _, cx| cx.new(|_| drag.clone())).into_any_element()
    }
}

fn back_button(cx: &mut Context<Workbench>) -> impl IntoElement + use<> {
    use gpui_kit::component::{
        IconName,
        button::{Button, ButtonVariants as _},
    };
    Button::new("dock-back").ghost().icon(IconName::Close).tooltip("Dock Back").on_click(cx.listener(|_, _, _, cx| cx.emit(Event::DockBack)))
}

impl Render for Workbench {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = Colors::of(cx);
        let panes = div()
            .relative()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .flex()
            .when(self.tree.is_some() || self.library.is_some(), |bench| bench.child(self.render_left(colors)))
            .child(self.editors(colors, cx))
            .when(self.side.is_some(), |bench| bench.child(self.render_side(colors, cx)))
            .when_some(self.overlay.clone(), |bench, view| bench.child(overlay(view, colors)));
        div().size_full().min_w_0().min_h_0().flex().flex_col().text_sm().bg(colors.background).child(panes).children(self.search.clone())
    }
}

fn overlay(view: AnyView, colors: Colors) -> impl IntoElement {
    let inset = notepp_ui_gpui::theme::length(notepp_ui_gpui::contract::theme::Theme::default().spacing.md);
    div().absolute().top(inset).bottom(inset).left_0().right_0().px(inset).flex().justify_center().child(
        div()
            .w(px(560.))
            .max_w_full()
            .h(px(420.))
            .max_h_full()
            .overflow_hidden()
            .rounded_md()
            .border_1()
            .border_color(colors.border)
            .bg(colors.background)
            .shadow_lg()
            .occlude()
            .child(view),
    )
}
