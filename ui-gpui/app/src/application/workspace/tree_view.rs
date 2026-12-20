//! The workspace tree pane: a virtualised list of the exact rows the tree model produces.
use super::{
    bench::{Colors, HEADING_HEIGHT, TREE_WIDTH, Workbench},
    pane::{Event, TreePane},
    tree::{Row, RowKind},
};
use gpui_kit::{
    AnyElement, Context, InteractiveElement as _, IntoElement, KeyDownEvent, ParentElement as _, ScrollStrategy, StatefulInteractiveElement as _, Styled as _,
    component::button::{Button, ButtonVariants as _},
    div,
    prelude::FluentBuilder as _,
    px, relative, uniform_list,
};
use std::ops::Range;

const ROW_HEIGHT: f32 = 28.;
const INDENT: f32 = 16.;

impl Workbench {
    pub(crate) fn set_tree(&mut self, tree: Option<TreePane>, cx: &mut Context<Self>) {
        let count = tree.as_ref().map_or(0, |pane| pane.rows.len());
        self.selected = self.selected.filter(|&row| row < count);
        self.tree = tree;
        cx.notify();
    }

    pub(crate) fn scroll_to_row(&mut self, row: usize, cx: &mut Context<Self>) {
        self.selected = Some(row);
        self.tree_scroll.scroll_to_item(row, ScrollStrategy::Center);
        cx.notify();
    }

    pub(super) fn render_tree(&self, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let Some(pane) = self.tree.clone() else {
            return div().into_any_element();
        };
        let rows = pane.rows.clone();
        let list = uniform_list(
            "tree-rows",
            rows.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range.filter_map(|index| rows.get(index).map(|row| this.tree_row(index, row, colors, cx))).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.tree_scroll)
        .flex_1();
        div()
            .id("tree-pane")
            .track_focus(&self.tree_focus)
            .key_context("WorkspaceTree")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.tree_key(event, cx)))
            .w(px(TREE_WIDTH))
            .max_w(relative(0.3))
            .min_w_0()
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(colors.border)
            .child(Self::tree_header(&pane.title, colors, cx))
            .child(list)
            .into_any_element()
    }

    fn tree_header(title: &str, colors: Colors, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        div()
            .h(px(HEADING_HEIGHT))
            .px_2()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(colors.border)
            .text_color(colors.muted)
            .child(div().truncate().child(title.to_owned()))
            .child(
                div()
                    .flex()
                    .child(Button::new("tree-refresh").ghost().label("Refresh").on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Refresh))))
                    .child(Button::new("tree-close").ghost().label("Close").on_click(cx.listener(|_, _, _, cx| cx.emit(Event::CloseTree)))),
            )
    }

    fn tree_row(&self, index: usize, row: &Row, colors: Colors, cx: &mut Context<Self>) -> AnyElement {
        let selected = self.selected == Some(index);
        let event = row_event(row);
        let marker = match row.kind {
            RowKind::Dir { expanded: true } => "v ",
            RowKind::Dir { expanded: false } => "> ",
            RowKind::File | RowKind::Note => "  ",
        };
        div()
            .id(("tree-row", index))
            .h(px(ROW_HEIGHT))
            .pl(px(INDENT * f32::from(u16::try_from(row.depth).unwrap_or(u16::MAX)) + 8.))
            .flex()
            .items_center()
            .truncate()
            .text_color(if row.kind == RowKind::Note { colors.muted } else { colors.foreground })
            .when(selected, |line| line.bg(colors.active))
            .hover(|style| style.bg(colors.hover))
            .child(format!("{marker}{}", row.label))
            .when_some(event, |line, event| {
                line.on_click(cx.listener(move |this, _, window, cx| {
                    this.selected = Some(index);
                    this.tree_focus.focus(window, cx);
                    cx.emit(event.clone());
                }))
            })
            .into_any_element()
    }

    fn tree_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(pane) = self.tree.clone() else { return };
        let last = pane.rows.len().saturating_sub(1);
        let current = self.selected.unwrap_or(0);
        let target = match event.keystroke.key.as_str() {
            "down" => Some((current + 1).min(last)),
            "up" => Some(current.saturating_sub(1)),
            "home" => Some(0),
            "end" => Some(last),
            "enter" | "space" | "right" | "left" => {
                if let Some(row) = self.selected.and_then(|index| pane.rows.get(index)).and_then(row_event) {
                    cx.emit(row);
                }
                None
            }
            _ => return,
        };
        if let Some(row) = target {
            self.scroll_to_row(row, cx);
        }
        cx.stop_propagation();
    }
}

fn row_event(row: &Row) -> Option<Event> {
    match row.kind {
        RowKind::File => Some(Event::Open(row.path.clone())),
        RowKind::Dir { .. } => Some(Event::Toggle(row.path.clone())),
        RowKind::Note => None,
    }
}
