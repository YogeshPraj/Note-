use crate::contract::quick_pick::{Item, rank};
use gpui::component::{
    IndexPath,
    list::{ListDelegate, ListEvent, ListItem, ListState},
};
use gpui::{App, Context, ParentElement, SharedString, Styled, Window, div};

#[derive(Debug)]
pub(super) struct Rows {
    pub(super) items: Vec<Item>,
    pub(super) ranked: Vec<usize>,
    pub(super) selected: Option<IndexPath>,
    pub(super) limit: usize,
}

impl Rows {
    pub(super) fn filter(&mut self, query: &str) {
        self.ranked = rank(&self.items, query, self.limit);
        self.selected = (!self.ranked.is_empty()).then_some(IndexPath::new(0));
    }

    pub(super) fn item(&self, row: usize) -> Option<&Item> {
        self.ranked.get(row).and_then(|index| self.items.get(*index))
    }
}

impl ListDelegate for Rows {
    type Item = ListItem;

    fn items_count(&self, section: usize, _: &App) -> usize {
        if section == 0 { self.ranked.len() } else { 0 }
    }

    fn render_item(&mut self, index: IndexPath, _: &mut Window, cx: &mut Context<ListState<Self>>) -> Option<ListItem> {
        let text = self.item(index.row)?.row_text();
        Some(
            ListItem::new(("quick-pick-row", index.row))
                .selected(self.selected == Some(index))
                .accessibility_label(text.clone())
                .child(div().flex_1().min_w_0().truncate().child(text))
                .on_click(cx.listener(move |state, _, window, cx| {
                    state.set_selected_index(Some(index), window, cx);
                    cx.emit(ListEvent::Confirm(index));
                    cx.stop_propagation();
                })),
        )
    }

    fn item_accessibility_label(&self, index: IndexPath, _: &App) -> Option<SharedString> {
        self.item(index.row).map(|item| item.row_text().into())
    }

    fn set_selected_index(&mut self, index: Option<IndexPath>, _: &mut Window, _: &mut Context<ListState<Self>>) {
        self.selected = index;
    }
}
