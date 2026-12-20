use super::io::Entry;
use gpui::component::{
    IndexPath,
    checkbox::Checkbox,
    list::{ListDelegate, ListEvent, ListItem, ListState},
};
use gpui::{App, ClickEvent, Context, Focusable, ParentElement, SharedString, Window};
use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

#[derive(Debug, Default)]
pub(super) struct Rows {
    pub(super) entries: Vec<Entry>,
    pub(super) checked: Rc<RefCell<BTreeSet<usize>>>,
    pub(super) multiple: bool,
    pub(super) selected: Option<IndexPath>,
}

impl ListDelegate for Rows {
    type Item = ListItem;
    fn items_count(&self, section: usize, _: &App) -> usize {
        if section == 0 { self.entries.len() } else { 0 }
    }
    fn render_item(&mut self, index: IndexPath, _: &mut Window, cx: &mut Context<ListState<Self>>) -> Option<ListItem> {
        let entry = self.entries.get(index.row)?;
        let label = if let Some(error) = &entry.error {
            format!("{} (unavailable: {error})", entry.label)
        } else if entry.directory {
            format!("{} /", entry.label)
        } else {
            entry.label.clone()
        };
        let file = !entry.directory && entry.error.is_none();
        let multiple = self.multiple;
        let mut item = ListItem::new(("file-row", index.row)).selected(self.selected == Some(index)).accessibility_label(label.clone()).child(label);
        if multiple && file {
            item = item.child(
                Checkbox::new(("file-check", index.row))
                    .checked(self.checked.borrow().contains(&index.row))
                    .accessibility_label(format!("Include {}", entry.label))
                    .on_change(cx.listener(move |state, checked, window, cx| {
                        if *checked {
                            state.delegate().checked.borrow_mut().insert(index.row);
                        } else {
                            state.delegate().checked.borrow_mut().remove(&index.row);
                        }
                        state.set_selected_index(Some(index), window, cx);
                        cx.emit(ListEvent::Select(index));
                        cx.stop_propagation();
                        cx.notify();
                    })),
            );
        }
        Some(item.on_click(cx.listener(move |state, event: &ClickEvent, window, cx| {
            state.focus_handle(cx).focus(window, cx);
            state.set_selected_index(Some(index), window, cx);
            if multiple && file && event.click_count() == 1 {
                let mut selected = state.delegate().checked.borrow_mut();
                if !selected.insert(index.row) {
                    selected.remove(&index.row);
                }
            }
            cx.emit(ListEvent::Select(index));
            if event.click_count() > 1 {
                cx.emit(ListEvent::Confirm(index));
            }
            cx.stop_propagation();
            cx.notify();
        })))
    }
    fn item_accessibility_label(&self, index: IndexPath, _: &App) -> Option<SharedString> {
        self.entries.get(index.row).map(|entry| entry.label.clone().into())
    }
    fn set_selected_index(&mut self, index: Option<IndexPath>, _: &mut Window, _: &mut Context<ListState<Self>>) {
        self.selected = index;
    }
}
