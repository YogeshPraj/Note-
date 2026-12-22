use gpui::component::{
    IndexPath,
    list::{ListDelegate, ListEvent, ListItem, ListState},
};
use gpui::{App, ClickEvent, Context, Focusable, ParentElement, SharedString, Styled, Window, div};
use std::rc::Rc;

#[derive(Debug, Default)]
pub(super) struct Rows {
    pub(super) rows: Rc<Vec<String>>,
    selected: Option<IndexPath>,
}

impl ListDelegate for Rows {
    type Item = ListItem;

    fn items_count(&self, section: usize, _: &App) -> usize {
        if section == 0 { self.rows.len() } else { 0 }
    }

    fn render_item(&mut self, index: IndexPath, _: &mut Window, cx: &mut Context<ListState<Self>>) -> Option<ListItem> {
        let text = self.rows.get(index.row)?.clone();
        Some(
            ListItem::new(("row", index.row))
                .text_sm()
                .selected(self.selected == Some(index))
                .accessibility_label(text.clone())
                .child(div().flex_1().min_w_0().truncate().child(text))
                .on_click(cx.listener(move |state, event: &ClickEvent, window, cx| {
                    state.focus_handle(cx).focus(window, cx);
                    state.set_selected_index(Some(index), window, cx);
                    cx.emit(ListEvent::Select(index));
                    if event.click_count() > 1 {
                        cx.emit(ListEvent::Confirm(index));
                    }
                    cx.stop_propagation();
                    cx.notify();
                })),
        )
    }

    fn item_accessibility_label(&self, index: IndexPath, _: &App) -> Option<SharedString> {
        self.rows.get(index.row).cloned().map(Into::into)
    }

    fn set_selected_index(&mut self, index: Option<IndexPath>, _: &mut Window, _: &mut Context<ListState<Self>>) {
        self.selected = index;
    }
}
