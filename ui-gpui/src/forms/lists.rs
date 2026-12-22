use super::{Form, Kind, Status};
use crate::contract::error::{Result, UiError};
use crate::theme::length;
use gpui::component::{ActiveTheme, Disableable, checkbox::Checkbox, list::ListItem, scroll::ScrollableElement as _};
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement, Styled, div};

impl Form {
    /// Replace list columns and rows, clearing selection because row identities may have changed.
    ///
    /// # Errors
    /// Returns invalid input for nonlists or rows with the wrong column count.
    pub fn list_fill(&mut self, id: usize, columns: &[String], rows: Vec<Vec<String>>, cx: &mut Context<Self>) -> Result<()> {
        let field = self.field_mut(id)?;
        if !matches!(field.ctl.kind, Kind::List | Kind::MultiList) || rows.iter().any(|row| row.len() != columns.len()) {
            return Err(UiError::InvalidInput("List columns and rows must have matching lengths"));
        }
        field.columns = columns.to_vec();
        field.selected.clear();
        field.cursor = None;
        field.rows = rows;
        cx.notify();
        Ok(())
    }

    /// # Errors
    /// Returns invalid input for nonlists or nonexistent cells.
    pub fn list_set_cell(&mut self, id: usize, row: usize, column: usize, text: String, cx: &mut Context<Self>) -> Result<()> {
        let cell = self.field_mut(id)?.rows.get_mut(row).and_then(|row| row.get_mut(column)).ok_or(UiError::InvalidInput("Unknown list cell"))?;
        *cell = text;
        cx.notify();
        Ok(())
    }

    /// # Errors
    /// Returns invalid input for nonlist controls.
    pub fn list_selected_all(&self, id: usize) -> Result<Vec<usize>> {
        let field = self.field(id)?;
        if !matches!(field.ctl.kind, Kind::List | Kind::MultiList) {
            return Err(UiError::InvalidInput("This field is not a list"));
        }
        Ok(field.selected.iter().copied().collect())
    }

    /// Set a single list selection, or toggle a multilist row without losing other selections.
    ///
    /// # Errors
    /// Returns invalid input for a nonlist or nonexistent row.
    pub fn list_select(&mut self, id: usize, row: usize, selected: bool, cx: &mut Context<Self>) -> Result<()> {
        let field = self.field_mut(id)?;
        if !matches!(field.ctl.kind, Kind::List | Kind::MultiList) || row >= field.rows.len() {
            return Err(UiError::InvalidInput("Unknown list row"));
        }
        if field.ctl.kind == Kind::List {
            field.selected.clear();
        }
        if selected {
            field.selected.insert(row);
        } else {
            field.selected.remove(&row);
        }
        field.cursor = Some(row);
        cx.notify();
        Ok(())
    }

    pub(super) fn render_list(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let field = &self.controls[index];
        let id = field.ctl.id;
        let disabled = !field.enabled || self.status != Status::Editing;
        let spacing = crate::contract::theme::Theme::default().spacing;
        let rows = div()
            .child(div().flex().gap(length(spacing.md)).children(field.columns.iter().cloned().map(|name| div().flex_1().child(name))))
            .children(field.rows.iter().enumerate().map(|(row, cells)| {
                let selected = field.selected.contains(&row);
                let label = cells.join(", ");
                let content = div().flex().gap(length(spacing.md)).children(cells.iter().cloned().map(|cell| div().flex_1().child(cell)));
                if field.ctl.kind == Kind::MultiList {
                    div()
                        .flex()
                        .bg(if field.cursor == Some(row) { cx.theme().accent } else { cx.theme().background })
                        .child(Checkbox::new((field.id.clone(), row)).checked(selected).disabled(disabled).accessibility_label(label).on_change(cx.listener(
                            move |form, checked, window, cx| {
                                if let Ok(field) = form.field(id) {
                                    field.focus.focus(window, cx);
                                }
                                form.select_row(id, row, *checked, cx);
                            },
                        )))
                        .child(content)
                        .into_any_element()
                } else {
                    ListItem::new((field.id.clone(), row))
                        .text_sm()
                        .selected(selected)
                        .disabled(disabled)
                        .accessibility_label(label)
                        .child(content)
                        .on_click(cx.listener(move |form, _, window, cx| {
                            if let Ok(field) = form.field(id) {
                                field.focus.focus(window, cx);
                            }
                            form.select_row(id, row, true, cx);
                        }))
                        .into_any_element()
                }
            }))
            .overflow_y_scrollbar()
            .id(format!("{}-scroll", field.id));
        div()
            .id(field.id.clone())
            .role(gpui::Role::List)
            .aria_label(field.name.clone())
            .aria_disabled(disabled)
            .track_focus(&field.focus)
            .tab_index(0)
            .tab_stop(!disabled)
            .capture_key_down(cx.listener(move |form, event: &gpui::KeyDownEvent, _, cx| form.list_key(id, event, cx)))
            .flex()
            .flex_col()
            .max_h(length(field.ctl.rect.3))
            .child(rows)
            .border_1()
            .border_color(cx.theme().border)
            .focus_visible(|style| style.border_color(cx.theme().ring))
            .into_any_element()
    }

    fn select_row(&mut self, id: usize, row: usize, selected: bool, cx: &mut Context<Self>) {
        if self.status == Status::Editing && self.field(id).is_ok_and(|field| field.enabled) && self.list_select(id, row, selected, cx).is_ok() {
            self.changed(id, cx);
        }
    }

    fn list_key(&mut self, id: usize, event: &gpui::KeyDownEvent, cx: &mut Context<Self>) {
        let Ok(field) = self.field(id) else { return };
        if !field.enabled || self.status != Status::Editing || field.rows.is_empty() {
            return;
        }
        let cursor = field.cursor.unwrap_or(0);
        let row = match event.keystroke.key.as_str() {
            "up" => cursor.saturating_sub(1),
            "down" => field.cursor.map_or(0, |row| row.saturating_add(1).min(field.rows.len() - 1)),
            "home" => 0,
            "end" => field.rows.len() - 1,
            "space" | "enter" => cursor,
            _ => return,
        };
        if field.ctl.kind == Kind::MultiList && !matches!(event.keystroke.key.as_str(), "space" | "enter") {
            if let Ok(field) = self.field_mut(id) {
                field.cursor = Some(row);
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        let selected = !(field.ctl.kind == Kind::MultiList && field.selected.contains(&row));
        self.select_row(id, row, selected, cx);
        cx.stop_propagation();
    }
}
