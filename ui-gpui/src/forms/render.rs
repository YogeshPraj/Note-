use super::{Form, Kind, Status};
use crate::controls::number_box;
use crate::theme::length;
use gpui::component::{
    ActiveTheme, Disableable,
    button::{Button, ButtonVariants},
    checkbox::Checkbox,
    input::{Input, Textarea},
    label::Label,
    radio::{Radio, RadioGroup},
    scroll::ScrollableElement as _,
};
use gpui::prelude::FluentBuilder as _;
use gpui::{AnyElement, Context, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, TestSupportExt, Window, div, rgb};

impl Render for Form {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let spacing = crate::contract::theme::Theme::default().spacing;
        let mut root = div()
            .id(("form", cx.entity_id()))
            .role(gpui::Role::Group)
            .aria_label(self.title.clone())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|form, event: &gpui::KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    form.cancel(cx);
                    cx.stop_propagation();
                } else if event.keystroke.key == "enter" && form.focus.is_focused(window) {
                    form.confirm(cx);
                    cx.stop_propagation();
                }
            }))
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .gap(length(spacing.md))
            .text_sm()
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .id(("form-body", cx.entity_id()))
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .gap(length(spacing.md))
                    .children(self.render_rows(cx))
                    .overflow_y_scrollbar()
                    .id(("form-scroll", cx.entity_id())),
            );
        if let Some(error) = self.error.as_ref().filter(|error| error.field.is_none_or(|id| self.field(id).is_err())) {
            root = root.child(
                div().id(("form-error", cx.entity_id())).test_support().role(gpui::Role::Alert).text_color(cx.theme().danger).child(error.message.clone()),
            );
        }
        if !self.ok.is_empty() {
            root = root.child(self.render_actions(cx));
        }
        root
    }
}

impl Form {
    fn render_actions(&self, cx: &Context<Self>) -> impl IntoElement {
        let spacing = crate::contract::theme::Theme::default().spacing;
        let disabled = self.status != Status::Editing;
        div()
            .flex()
            .justify_end()
            .gap(length(spacing.sm))
            .child(Button::new(self.cancel_id(cx)).label("Cancel").disabled(disabled).on_click(cx.listener(|form, _, _, cx| form.cancel(cx))))
            .child(Button::new(self.apply_id(cx)).primary().label(self.ok.clone()).disabled(disabled).on_click(cx.listener(|form, _, _, cx| form.apply(cx))))
    }

    fn render_rows(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        let spacing = crate::contract::theme::Theme::default().spacing;
        let mut order: Vec<_> = (0..self.controls.len()).collect();
        order.sort_by_key(|index| (self.controls[*index].ctl.rect.1, self.controls[*index].ctl.rect.0));
        let mut current: Vec<usize> = Vec::new();
        let (mut rows, mut position) = (Vec::new(), None);
        for index in order {
            let field = &self.controls[index];
            if matches!(field.ctl.kind, Kind::Radio(_))
                && self.controls[..index].iter().any(|other| matches!(other.ctl.kind, Kind::Radio(_)) && other.group == field.group)
            {
                continue;
            }
            let top = field.ctl.rect.1;
            let center = top.saturating_add(field.ctl.rect.3 / 2);
            let separate = position
                .is_some_and(|(y, middle): (i32, i32)| top.abs_diff(y) > spacing.xs.unsigned_abs() && center.abs_diff(middle) > spacing.sm.unsigned_abs());
            let heading = field.ctl.kind == Kind::Group || current.first().is_some_and(|&index| self.controls[index].ctl.kind == Kind::Group);
            if !current.is_empty() && (separate || heading) {
                rows.push(self.render_row(std::mem::take(&mut current), cx));
                position = None;
            }
            position.get_or_insert((top, center));
            current.push(index);
        }
        if !current.is_empty() {
            rows.push(self.render_row(current, cx));
        }
        rows
    }

    fn render_row(&self, mut indices: Vec<usize>, cx: &Context<Self>) -> AnyElement {
        let spacing = crate::contract::theme::Theme::default().spacing;
        indices.sort_by_key(|&index| self.controls[index].ctl.rect.0);
        div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap(length(spacing.sm))
            .children(indices.into_iter().map(|index| {
                let field = &self.controls[index];
                div()
                    .flex_basis(length(field.ctl.rect.2))
                    .flex_grow_1()
                    .when(field.ctl.kind == Kind::Label, gpui::Styled::flex_grow_0)
                    .min_w_0()
                    .max_w_full()
                    .min_h(length(if field.ctl.kind == Kind::Group { spacing.xxl } else { field.ctl.rect.3 }))
                    .flex()
                    .items_center()
                    .child(self.render_field(index, cx))
            }))
            .into_any_element()
    }

    fn render_field(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let field = &self.controls[index];
        let id = field.ctl.id;
        let disabled = !field.enabled || self.status != Status::Editing;
        let label = field.ctl.text.clone();
        let element = match field.ctl.kind {
            Kind::Edit | Kind::Password => field.input.as_ref().map(|state| {
                let input = Input::new(state).id(field.id.clone()).aria_label(field.name.clone()).disabled(disabled);
                if field.ctl.kind == Kind::Password { input.mask_toggle() } else { input }.into_any_element()
            }),
            Kind::Number(..) => field.input.as_ref().map(|state| number_box(&field.id, state, &field.name, disabled)),
            Kind::MultiEdit(readonly) => field.multiline.as_ref().map(|state| {
                div()
                    .id(field.id.clone())
                    .test_support()
                    .role(gpui::Role::Group)
                    .aria_label(field.name.clone())
                    .child(Textarea::new(state).accessibility_id(field.id.clone()).aria_label(field.name.clone()).readonly(readonly).disabled(disabled))
                    .into_any_element()
            }),
            Kind::Check => Some(
                Checkbox::new(field.id.clone())
                    .label(label)
                    .accessibility_label(field.name.clone())
                    .checked(field.checked)
                    .disabled(disabled)
                    .on_change(cx.listener(move |form, checked, _, cx| form.toggle(id, *checked, cx)))
                    .into_any_element(),
            ),
            Kind::Radio(_) => Some(self.render_radios(index, cx)),
            Kind::Button | Kind::DefButton => {
                let mut button = Button::new(field.id.clone()).label(label).accessibility_label(field.name.clone()).disabled(disabled);
                if field.ctl.kind == Kind::DefButton {
                    button = button.primary();
                }
                Some(button.on_click(cx.listener(move |form, _, _, cx| form.changed(id, cx))).into_any_element())
            }
            Kind::Label => Some(Label::new(label).id(field.id.clone()).into_any_element()),
            Kind::Group => Some(self.render_group(index, cx)),
            Kind::Swatch => Some(self.render_swatch(index, cx)),
            Kind::List | Kind::MultiList => Some(self.render_list(index, cx)),
        };
        let mut body = div().id(format!("{}-layout", field.id)).test_support().flex().flex_col().w_full().min_w_0().children(element);
        if let Some(error) = self.error.as_ref().filter(|error| {
            error.field == Some(id)
                || (matches!(field.ctl.kind, Kind::Radio(_)) && error.field.and_then(|id| self.field(id).ok()).is_some_and(|other| other.group == field.group))
        }) {
            body = body.child(
                div().id(format!("{}-error", field.id)).test_support().role(gpui::Role::Alert).text_color(cx.theme().danger).child(error.message.clone()),
            );
        }
        body.into_any_element()
    }

    fn render_group(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let field = &self.controls[index];
        div()
            .id(field.id.clone())
            .role(gpui::Role::Group)
            .aria_label(field.ctl.text.clone())
            .border_b_1()
            .border_color(cx.theme().border)
            .child(Label::new(field.ctl.text.clone()))
            .into_any_element()
    }

    fn render_radios(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let group = self.controls[index].group;
        let fields: Vec<_> = self.controls.iter().filter(|field| matches!(field.ctl.kind, Kind::Radio(_)) && field.group == group).collect();
        let ids: Vec<_> = fields.iter().map(|field| field.ctl.id).collect();
        let selected = fields.iter().position(|field| field.checked);
        let axis = if fields.iter().all(|field| field.ctl.rect.1 == self.controls[index].ctl.rect.1) { gpui::Axis::Horizontal } else { gpui::Axis::Vertical };
        RadioGroup::new(format!("form-{}-radios-{group}", cx.entity_id()))
            .layout(axis)
            .flex_wrap()
            .selected_index(selected)
            .disabled(self.status != Status::Editing)
            .children(
                fields
                    .into_iter()
                    .map(|field| Radio::new(field.id.clone()).label(field.ctl.text.clone()).accessibility_label(field.name.clone()).disabled(!field.enabled)),
            )
            .on_change(cx.listener(move |form, selected, _, cx| {
                if let Some(id) = ids.get(*selected) {
                    form.toggle(*id, true, cx);
                }
            }))
            .into_any_element()
    }

    fn render_swatch(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let field = &self.controls[index];
        let value = field.ctl.text.parse::<usize>().ok().and_then(|id| self.text(id, cx).ok()).unwrap_or_default();
        let hex = value.trim().trim_start_matches('#');
        let color = (hex.len() == 6 && hex.is_ascii()).then(|| u32::from_str_radix(hex, 16).ok()).flatten();
        div()
            .id(field.id.clone())
            .role(gpui::Role::Image)
            .aria_label(format!("{}: Colour {value}", field.name))
            .min_h(length(field.ctl.rect.3))
            .w_full()
            .border_1()
            .border_color(cx.theme().border)
            .bg(color.map_or(cx.theme().muted, |color| rgb(color).into()))
            .into_any_element()
    }
}
