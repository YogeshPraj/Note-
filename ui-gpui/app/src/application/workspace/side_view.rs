//! The right-hand side panel: a virtualised list of the rows the application pushes in.
use super::{
    bench::{Colors, HEADING_HEIGHT, Workbench},
    pane::Event,
    side::{Kind, SidePane, SideRow},
};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, ParentElement as _, ScrollStrategy,
    StatefulInteractiveElement as _, Styled as _,
    component::button::{Button, ButtonVariants as _},
    div,
    prelude::FluentBuilder as _,
    px, relative, uniform_list,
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
        .flex_1();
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
                    .child(Button::new("side-close").ghost().label("Close").on_click(cx.listener(|_, _, _, cx| cx.emit(Event::CloseSide)))),
            )
            .child(list)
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
        div()
            .id(("side-row", index))
            .h(px(ROW_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .justify_between()
            .truncate()
            .text_color(colors.foreground)
            .when(current || cursor, |line| line.bg(colors.active))
            .hover(|style| style.bg(colors.hover))
            .child(div().truncate().child(row.label.clone()))
            .child(div().text_color(colors.muted).child(row.hint.clone()))
            .when(!clip, |line| line.on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::Side(target)))))
            .when(clip, |line| {
                line.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                        this.side_cursor = Some(index);
                        this.side_focus.focus(window, cx);
                        if event.click_count >= 2 {
                            cx.emit(Event::Side(target));
                        }
                        cx.notify();
                    }),
                )
            })
            .into_any_element()
    }
}
