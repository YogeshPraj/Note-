use super::{Bar, ChromeView, color, coordinates};
use crate::{
    contract::chrome::{Tab, TabEvent},
    theme::length,
};
use gpui::component::{
    ActiveTheme, IconName,
    button::{Button, ButtonVariants},
    tab::{Tab as KitTab, TabBar},
};
use gpui::{
    AppContext, Context, InteractiveElement, IntoElement, MouseButton, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window, div,
    prelude::FluentBuilder,
};

#[derive(Clone)]
struct DraggedTab {
    index: usize,
    title: SharedString,
    owner: gpui::EntityId,
    revision: u64,
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Button::new("tab-drag-preview").label(self.title.clone())
    }
}

impl ChromeView {
    pub(super) fn render_tabs(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let tabs: Vec<_> = self.tabs.iter().enumerate().map(|(index, tab)| self.render_tab(index, tab, cx)).collect();
        div()
            .id("chrome-tabs")
            .track_focus(&self.tabs_focus)
            .aria_label(self.labels.tabs.clone())
            .capture_key_down(cx.listener(|view, event, window, cx| view.bar_key(Bar::Tabs, event, window, cx)))
            .child(
                TabBar::new("document-tabs")
                    .folder()
                    .menu(true)
                    .track_scroll(&self.scroll)
                    .children(tabs)
                    .when_some(self.selected, TabBar::selected_index)
                    .on_click(cx.listener(|view, index, _, cx| {
                        if *index < view.tabs.len() {
                            cx.emit(super::ChromeEvent::Tab(TabEvent::Select(*index)));
                        }
                    }))
                    .suffix(
                        Button::new("new-tab")
                            .ghost()
                            .icon(IconName::Plus)
                            .accessibility_label(self.labels.new_tab.clone())
                            .tooltip(self.labels.new_tab.clone())
                            .track_focus(&self.new_focus)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(super::ChromeEvent::Tab(TabEvent::New)))),
                    ),
            )
    }

    fn render_tab(&self, index: usize, tab: &Tab, cx: &mut Context<Self>) -> KitTab {
        let spacing = crate::contract::theme::Theme::default().spacing;
        let drag = DraggedTab { index, title: tab.title.clone().into(), owner: cx.entity_id(), revision: self.tabs_revision };
        let mut result = KitTab::new()
            .label(tab.title.clone())
            .aria_label(accessible_name(tab))
            .pl(length(spacing.md.saturating_mul(i32::from(tab.level))))
            .prefix(
                div()
                    .flex()
                    .gap(length(spacing.sm))
                    .items_center()
                    // Kit tabs own their borders, so the tab colour is a swatch beside the name.
                    .when_some(tab.color, |prefix, color_value| {
                        prefix.child(div().size(length(spacing.sm.saturating_mul(2))).rounded_full().bg(color(color_value)))
                    })
                    .when(tab.pinned, |prefix| prefix.child(gpui::component::Icon::new(gpui::assets::IconName::Pin)))
                    .when(tab.dirty, |prefix| prefix.child("●"))
                    .children(tab.badge.map(str::to_owned)),
            )
            .when(tab.beside, |tab| tab.border_b_2().border_color(cx.theme().primary))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &gpui::MouseDownEvent, _, cx| {
                    if index < view.tabs.len() {
                        let (x, y) = coordinates(event.position);
                        cx.emit(super::ChromeEvent::Tab(TabEvent::Context(index, x, y)));
                        cx.stop_propagation();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |view, _, _, cx| {
                    if index < view.tabs.len() && !view.tabs[index].pinned {
                        cx.emit(super::ChromeEvent::Tab(TabEvent::Close(index)));
                        cx.stop_propagation();
                    }
                }),
            )
            .on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
            .on_drop(cx.listener(move |view, drag: &DraggedTab, _, cx| {
                if drag.owner == cx.entity_id()
                    && drag.revision == view.tabs_revision
                    && drag.index != index
                    && drag.index < view.tabs.len()
                    && index < view.tabs.len()
                {
                    cx.emit(super::ChromeEvent::Tab(TabEvent::Move(drag.index, index)));
                }
            }));
        result = result.on_key_down(cx.listener(move |view, event: &gpui::KeyDownEvent, _, cx| {
            if matches!(event.keystroke.key.as_str(), "enter" | "space") && index < view.tabs.len() {
                cx.emit(super::ChromeEvent::Tab(TabEvent::Select(index)));
                cx.stop_propagation();
            }
        }));
        let preview = self.tab_preview.clone().filter(|_| self.selected != Some(index));
        result = result.when_some(preview, |result, preview| {
            result.tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(preview(index, cx)).build(window, cx))
        });
        result.when(!tab.pinned, |result| result.suffix(self.close_tab_button(index, tab, cx)))
    }

    fn close_tab_button(&self, index: usize, tab: &Tab, cx: &mut Context<Self>) -> Button {
        Button::new(("close-tab", index))
            .ghost()
            .icon(IconName::Close)
            .accessibility_label(format!("{} {}", self.labels.close_tab, tab.title))
            .tooltip(self.labels.close_tab.clone())
            .on_click(cx.listener(move |view, _, _, cx| {
                if index < view.tabs.len() {
                    cx.emit(super::ChromeEvent::Tab(TabEvent::Close(index)));
                    cx.stop_propagation();
                }
            }))
    }
}

fn accessible_name(tab: &Tab) -> String {
    let mut name = tab.title.clone();
    if tab.dirty {
        name.push_str(", modified");
    }
    if tab.pinned {
        name.push_str(", pinned");
    }
    if tab.beside {
        name.push_str(", beside");
    }
    if let Some(badge) = tab.badge {
        name.push_str(", ");
        name.push_str(badge);
    }
    if tab.level != 0 {
        name.push_str(", level ");
        name.push_str(&tab.level.to_string());
    }
    name
}
