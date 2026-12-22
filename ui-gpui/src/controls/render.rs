use super::view::{ControlView, Kind};
use gpui::component::{
    Disableable,
    button::Button,
    checkbox::Checkbox,
    input::Input,
    list::{List, ListItem},
};
use gpui::{
    AnyElement, Context, Entity, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, Window, div, uniform_list,
};

impl Render for ControlView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.visible {
            return div().into_any_element();
        }
        match &self.kind {
            Kind::Button => Button::new(self.id.clone())
                .label(self.label.clone())
                .disabled(!self.enabled)
                .accessibility_label(self.name.clone())
                .track_focus(&self.focus)
                .on_click(cx.listener(|view, _, _, cx| view.activate(cx)))
                .into_any_element(),
            Kind::Input(state) => {
                Input::new(state).cleanable(true).id(self.id.clone()).aria_label(self.name.clone()).disabled(!self.enabled).into_any_element()
            }
            Kind::Toggle(checked) => self.toggle(*checked, window, cx),
            Kind::List(state) => self.list(state, cx),
        }
    }
}

impl ControlView {
    fn toggle(&self, checked: bool, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        if self.focus.is_focused(window) {
            let focus = self.focus.clone();
            window.defer(cx, move |window, cx| {
                if focus.is_focused(window) {
                    window.focus_next(cx);
                }
            });
        }
        // Kit's checkbox owns its focus handle. A non-tab-stop scope delegates
        // programmatic focus to that child without replacing Kit keyboard behavior.
        div()
            .track_focus(&self.focus.clone().tab_stop(false))
            .child(
                Checkbox::new(self.id.clone())
                    .label(self.label.clone())
                    .checked(checked)
                    .disabled(!self.enabled)
                    .accessibility_label(self.name.clone())
                    .on_change(cx.listener(|view, checked, _, cx| {
                        if view.enabled && view.visible {
                            view.kind = Kind::Toggle(*checked);
                            cx.notify();
                            view.activate(cx);
                        }
                    })),
            )
            .into_any_element()
    }

    fn list(&self, state: &Entity<gpui::component::list::ListState<super::rows::Rows>>, cx: &Context<Self>) -> AnyElement {
        let content = if self.enabled {
            List::new(state).into_any_element()
        } else {
            let rows = state.read(cx).delegate().rows.clone();
            let selected = state.read(cx).selected_index();
            // The live ListState installs keyboard actions even when unselectable.
            // Retain it, but render non-focusable Kit rows while disabled.
            uniform_list("disabled-rows", rows.len(), move |range, _, _| {
                range
                    .map(|index| {
                        ListItem::new(("row", index))
                            .text_sm()
                            .disabled(true)
                            .selected(selected.is_some_and(|selected| selected.row == index))
                            .accessibility_label(rows[index].clone())
                            .child(rows[index].clone())
                    })
                    .collect()
            })
            .size_full()
            .into_any_element()
        };
        div()
            .id(self.id.clone())
            .role(gpui::Role::List)
            .aria_label(self.name.clone())
            .aria_disabled(!self.enabled)
            .size_full()
            .child(content)
            .into_any_element()
    }
}
