use crate::contract::quick_pick::{Item, rank};
use gpui::component::{
    ActiveTheme as _, IndexPath, h_flex,
    list::{ListDelegate, ListEvent, ListItem, ListState},
};
use gpui::{App, Context, ParentElement, SharedString, Styled, Window, div, prelude::FluentBuilder as _, relative};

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
        let item = self.item(index.row)?;
        let (text, label, hint) = (item.row_text(), item.label.clone(), item.hint.clone());
        let muted = cx.theme().muted_foreground;
        Some(
            ListItem::new(("quick-pick-row", index.row))
                .text_sm()
                .selected(self.selected == Some(index))
                .accessibility_label(text.clone())
                .child(
                    // The label on the left; the shortcut or folder on the right, quieter, so the columns line up.
                    h_flex()
                        .w_full()
                        .gap_4()
                        .child(div().flex_1().min_w_0().truncate().child(label))
                        .when(!hint.is_empty(), |row| row.child(div().flex_none().max_w(relative(0.5)).truncate().text_xs().text_color(muted).child(hint))),
                )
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
