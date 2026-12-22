use super::{Control, Page, Row, Settings, Value};
use crate::controls::number_box;
use crate::theme::length;
use gpui::component::{
    ActiveTheme,
    button::Button,
    group_box::GroupBoxVariant,
    input::Input,
    label::Label,
    radio::{Radio, RadioGroup},
    select::Select,
    setting::{SettingField, SettingGroup, SettingItem, SettingPage, Settings as KitSettings},
    switch::Switch,
};
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Axis, Context, InteractiveElement, IntoElement, ParentElement, Render, StatefulInteractiveElement, Styled, TestSupportExt, Window, div,
};

impl Render for Settings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().id(("settings", cx.entity_id())).size_full().min_h_0().min_w_0().text_sm().text_color(cx.theme().foreground).child(
            KitSettings::new(("kit-settings", cx.entity_id())).state(&self.kit).with_group_variant(GroupBoxVariant::Outline).pages(self.render_pages(cx)),
        )
    }
}

impl Settings {
    fn render_pages(&self, cx: &Context<Self>) -> Vec<SettingPage> {
        let mut parents = Vec::new();
        self.pages
            .iter()
            .map(|page| {
                parents.truncate(usize::from(page.level));
                parents.push(page.title.clone());
                SettingPage::new(parents.join(" / ")).resettable(false).groups(Self::render_groups(page, cx))
            })
            .collect()
    }

    fn render_groups(page: &Page, cx: &Context<Self>) -> Vec<SettingGroup> {
        let mut groups = Vec::new();
        let (mut group, mut items, mut heading) = (SettingGroup::new(), false, false);
        for row in &page.rows {
            if matches!(row.control, Control::Heading) {
                if items || heading {
                    groups.push(finish_group(group, items, &page.title));
                }
                group = SettingGroup::new().title(row.title.clone());
                if !row.desc.is_empty() {
                    group = group.description(row.desc.clone());
                }
                (items, heading) = (false, true);
            } else {
                group = group.item(Self::render_item(row, cx));
                items = true;
            }
        }
        groups.push(finish_group(group, items, &page.title));
        groups
    }

    fn render_item(row: &Row, cx: &Context<Self>) -> SettingItem {
        let owner = cx.entity();
        let field = row.clone();
        let item =
            SettingItem::new(row.title.clone(), SettingField::render(move |_, _, app| owner.update(app, |settings, cx| settings.render_field(&field, cx))))
                .id(row.key)
                .keywords([row.key.to_owned(), row.title.clone(), row.desc.clone()])
                .layout(if matches!(row.control, Control::Text(_) | Control::Choice { .. } | Control::Custom(_)) { Axis::Vertical } else { Axis::Horizontal });
        if row.desc.is_empty() { item } else { item.description(row.desc.clone()) }
    }

    fn render_field(&self, row: &Row, cx: &Context<Self>) -> AnyElement {
        let mut body = div().min_w_0().max_w_full().child(self.render_control(row, cx));
        if let Some(error) = self.errors.get(row.key) {
            body = body.child(
                div()
                    .id(format!("settings-{}-error-{}", cx.entity_id(), row.key))
                    .test_support()
                    .role(gpui::Role::Alert)
                    .text_color(cx.theme().danger)
                    .child(error.to_string()),
            );
        }
        body.into_any_element()
    }

    fn render_control(&self, row: &Row, cx: &Context<Self>) -> AnyElement {
        let Some(live) = self.rows.get(row.key) else { return div().into_any_element() };
        let key = row.key;
        let element = match &row.control {
            Control::Toggle(_) => Some(
                Switch::new(live.id.clone())
                    .accessibility_label(row.title.clone())
                    .checked(matches!(live.value, Some(Value::Bool(true))))
                    .on_change(cx.listener(move |settings, value, _, cx| settings.report_change(key, Value::Bool(*value), cx)))
                    .into_any_element(),
            ),
            Control::Number { .. } => live.input.as_ref().map(|input| number_box(&live.id, input, &row.title, false)),
            Control::Text(_) => live.input.as_ref().map(|input| Input::new(input).id(live.id.clone()).aria_label(row.title.clone()).into_any_element()),
            Control::Choice { options, .. } => {
                let selected = match live.value {
                    Some(Value::Choice(index)) => Some(index),
                    _ => None,
                };
                Some(
                    RadioGroup::horizontal(live.id.clone())
                        .flex_wrap()
                        .max_w_full()
                        .selected_index(selected)
                        .children(options.iter().enumerate().map(|(index, option)| Radio::new((live.id.clone(), index)).label(option.clone())))
                        .on_change(cx.listener(move |settings, index, _, cx| settings.report_change(key, Value::Choice(*index), cx)))
                        .into_any_element(),
                )
            }
            Control::Dropdown { .. } => {
                live.select.as_ref().map(|select| Select::new(select).id(live.id.clone()).accessibility_label(row.title.clone()).into_any_element())
            }
            Control::Button(label) => Some(
                Button::new(live.id.clone())
                    .label(label.clone())
                    .on_click(cx.listener(move |settings, _, _, cx| settings.report_change(key, Value::Pressed, cx)))
                    .into_any_element(),
            ),
            Control::Custom(custom) => live
                .custom
                .clone()
                .map(|view| div().id(live.id.clone()).w(length(custom.size.0)).min_h(length(custom.size.1)).max_w_full().child(view).into_any_element()),
            Control::Heading => None,
        };
        let width = match row.control {
            Control::Number { .. } => Some(136),
            Control::Dropdown { .. } => Some(240),
            Control::Text(_) => Some(360),
            _ => None,
        };
        div().min_w_0().max_w_full().when_some(width, |field, width| field.w(length(width))).children(element).into_any_element()
    }
}

fn finish_group(group: SettingGroup, items: bool, title: &str) -> SettingGroup {
    if items { group } else { group.item(SettingItem::render(|_, _, _| Label::new("No settings in this section")).keywords([title.to_owned()])) }
}
