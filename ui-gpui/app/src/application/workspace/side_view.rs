//! The right-hand side panel: a virtualised list of the rows the application pushes in.
use super::{
    bench::{Colors, HEADING_HEIGHT, Workbench},
    pane::Event,
    side::{Kind, SidePane, SideRow},
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, ClickEvent, Context, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, ScrollStrategy, Styled as _,
    component::{
        IconName, Sizable as _,
        button::{Button, ButtonVariants as _},
        empty::{Empty, EmptyDescription, EmptyHeader},
        list::ListItem,
        scroll::ScrollableElement as _,
    },
    div, px, relative, uniform_list,
};
use std::ops::Range;

const SIDE_WIDTH: f32 = 256.;
const ROW_HEIGHT: f32 = 28.;

impl Workbench {
    pub(crate) fn set_side(&mut self, side: Option<SidePane>, cx: &mut Context<Self>) {
        self.side = side;
        cx.notify();
    }

    pub(crate) fn tree_hidden(&self) -> bool {
        self.state.tree_hidden
    }

    pub(crate) fn side_kind(&self) -> Option<super::side::Kind> {
        self.side.as_ref().map(|side| side.kind)
    }

    pub(super) fn render_side(&self, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(pane) = self.side.clone() else {
            return div().into_any_element();
        };
        let (rows, current, clip) = (pane.rows.clone(), pane.current, pane.kind == Kind::Clipboard);
        let list = uniform_list(
            "side-rows",
            rows.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range
                    .filter_map(|index| {
                        rows.get(index).map(|row| this.side_row(index, row, (current == Some(index), clip && this.side_cursor == Some(index)), colors, cx))
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.side_scroll)
        .size_full();
        div()
            .id("side-pane")
            .test_support()
            .track_focus(&self.side_focus)
            .key_context("SidePanel")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.side_key(event, cx)))
            .w(px(SIDE_WIDTH))
            .max_w(relative(0.3))
            .min_w_0()
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(colors.border)
            .child(
                div()
                    .h(px(HEADING_HEIGHT))
                    .px_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .border_b_1()
                    .border_color(colors.border)
                    .text_color(colors.muted)
                    .child(div().flex_1().min_w_0().truncate().child(pane.kind.title()))
                    .child(
                        Button::new("side-close")
                            .ghost()
                            .small()
                            .icon(IconName::Close)
                            .accessibility_label("Close")
                            .tooltip("Close the side panel")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::CloseSide))),
                    ),
            )
            .child(if pane.rows.is_empty() {
                Empty::new().header(EmptyHeader::new().description(EmptyDescription::new().child(pane.kind.empty()))).into_any_element()
            } else {
                div().relative().flex_1().min_h_0().child(list).vertical_scrollbar(&self.side_scroll).into_any_element()
            })
            .into_any_element()
    }

    /// Clipboard History keys: arrows move, Enter inserts the row, Delete removes it.
    fn side_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(pane) = self.side.as_ref().filter(|pane| pane.kind == Kind::Clipboard) else { return };
        let last = pane.rows.len().saturating_sub(1);
        let target = self.side_cursor.and_then(|index| pane.rows.get(index)).map(|row| row.target);
        let current = self.side_cursor.unwrap_or(0);
        match event.keystroke.key.as_str() {
            "down" => self.side_cursor = Some((current + 1).min(last)),
            "up" => self.side_cursor = Some(current.saturating_sub(1)),
            "enter" => target.into_iter().for_each(|target| cx.emit(Event::Side(target))),
            "delete" => target.into_iter().for_each(|target| cx.emit(Event::SideDelete(target))),
            _ => return,
        }
        if let Some(index) = self.side_cursor {
            self.side_scroll.scroll_to_item(index, ScrollStrategy::Nearest);
        }
        cx.notify();
        cx.stop_propagation();
    }

    fn side_row(&self, index: usize, row: &SideRow, (current, cursor): (bool, bool), colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let (target, clip) = (row.target, self.side.as_ref().is_some_and(|pane| pane.kind == Kind::Clipboard));
        let hint = row.hint.clone();
        ListItem::new(("side-row", index))
            .selected(current || cursor)
            .accessibility_label(format!("{} {}", row.label, row.hint))
            .h(px(ROW_HEIGHT))
            .px_2()
            .text_sm()
            .child(div().truncate().child(row.label.clone()))
            .suffix(move |_, _| div().flex_none().text_color(colors.muted).child(hint.clone()))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if clip {
                    this.side_cursor = Some(index);
                    this.side_focus.focus(window, cx);
                    cx.notify();
                }
                if !clip || event.click_count() >= 2 {
                    cx.emit(Event::Side(target));
                }
            }))
            .into_any_element()
    }
}
