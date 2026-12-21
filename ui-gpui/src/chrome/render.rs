use super::{Bar, ChromeEvent, ChromeView, color, coordinates};
use crate::{
    contract::chrome::{HeaderEvent, ToolItem},
    theme::length,
};
use gpui::component::{
    ActiveTheme, Disableable, Selectable, Sizable, Size,
    button::{Button, ButtonVariants},
    separator::Separator,
    status_bar::StatusBar,
    toolbar::Toolbar,
};
use gpui::{
    Anchor, AnyElement, Bounds, Context, InteractiveElement, IntoElement, ParentElement, Pixels, Render, Role, StatefulInteractiveElement, Styled, Window,
    anchored, canvas, deferred, div, point, prelude::FluentBuilder, px, rems,
};
use std::{cell::Cell, rc::Rc};

impl Render for ChromeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let dark = cx.theme().is_dark();
        if self.dark_title.replace(dark) != Some(dark)
            && let Err(error) = crate::platform::match_title_bar(window, dark)
        {
            cx.emit(ChromeEvent::Error(error));
        }
        div()
            .id("application-chrome")
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .capture_key_down(cx.listener(Self::menu_key))
            .when(self.visibility.menus, |view| view.child(self.render_menus(cx)))
            .when(self.visibility.tools, |view| view.child(self.render_tools(false, cx)))
            .when(self.visibility.tabs, |view| view.child(self.render_tabs(cx)))
            .when(self.visibility.tools && self.page_tools < self.tools.len(), |view| view.child(self.render_tools(true, cx)))
            .children(self.header.as_ref().map(|header| Self::render_header(header, cx)))
            .child(div().flex_1().min_h_0().children(self.content.iter().cloned()))
            .when(self.visibility.status, |view| view.child(self.render_status(cx)))
            .children(self.menu.iter().map(|menu| {
                let layer = deferred(
                    anchored()
                        .position(self.menu_at)
                        .when(self.menu_up, |layer| layer.anchor(Anchor::BottomLeft))
                        .snap_to_window_with_margin(length(crate::contract::theme::Theme::default().spacing.md))
                        .child(menu.clone()),
                );
                if self.menu_native { layer.beyond_window() } else { layer }
            }))
    }
}

impl ChromeView {
    fn render_menus(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let headings: Vec<_> = self
            .menus
            .iter()
            .enumerate()
            .map(|(index, heading)| {
                let bounds = self.menu_bounds[index].clone();
                let measured = bounds.clone();
                let label = crate::contract::mnemonic::split_mnemonic(&heading.label).0;
                div().relative().child(measure(measured)).child(
                    Button::new(("menu-heading", index))
                        .ghost()
                        .h(rems(1.875))
                        .text_sm()
                        .label(label.clone())
                        .accessibility_label(label)
                        .track_focus(&self.menu_focus[index])
                        .on_click(cx.listener(move |view, _, window, cx| {
                            let rect = bounds.get();
                            if let Err(error) = view.open_menu(index, point(rect.origin.x, rect.bottom()), window, cx) {
                                cx.emit(ChromeEvent::Error(error));
                            }
                        })),
                )
            })
            .collect();
        div()
            .id("chrome-menus")
            .role(Role::MenuBar)
            .aria_label(self.labels.menus.clone())
            .flex()
            .flex_wrap()
            .capture_key_down(cx.listener(|view, event, window, cx| view.bar_key(Bar::Menus, event, window, cx)))
            .children(headings)
    }

    /// The toolbar, or (`page`) the open page's own tools below the tabs.
    fn render_tools(&self, page: bool, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let spacing = crate::contract::theme::Theme::default().spacing;
        let tools: Vec<_> = self
            .tools
            .iter()
            .enumerate()
            .filter(|(index, _)| (*index >= self.page_tools) == page)
            .map(|(index, item)| self.render_tool(index, item, cx))
            .collect();
        let pills: Vec<_> = self
            .pills
            .iter()
            .zip(&self.pill_focus)
            .filter(|_| !page)
            .enumerate()
            .map(|(index, (pill, focus))| {
                let cmd = pill.cmd;
                Button::new(("tool-pill", index))
                    .label(pill.text.clone())
                    .text_color(color(pill.colour))
                    .disabled(self.disabled.contains(&cmd))
                    .accessibility_label(pill.text.clone())
                    .track_focus(focus)
                    .on_click(cx.listener(move |view, _, _, cx| view.tool_event(cmd, cx)))
            })
            .collect();
        div()
            .id(if page { "chrome-page-tools" } else { "chrome-tools" })
            .role(Role::Toolbar)
            .aria_label(self.labels.tools.clone())
            .flex_shrink_0()
            .when(page, |bar| bar.bg(cx.theme().tab_active).border_b_1().border_color(cx.theme().border))
            .capture_key_down(cx.listener(|view, event, window, cx| view.bar_key(Bar::Tools, event, window, cx)))
            .child(
                Toolbar::new(if page { "kit-page-toolbar" } else { "kit-toolbar" })
                    .w_full()
                    .min_w_0()
                    .min_h(rems(2.25))
                    .p(length(spacing.sm))
                    .gap(length(spacing.sm))
                    .flex_wrap()
                    .contents(tools)
                    .contents(pills.into_iter().map(IntoElement::into_any_element)),
            )
    }

    fn render_tool(&self, index: usize, item: &ToolItem<gpui::component::Icon>, cx: &mut Context<Self>) -> AnyElement {
        match item {
            ToolItem::Separator => Separator::vertical().h(rems(1.)).w(px(1.)).mx(rems(0.25)).into_any_element(),
            ToolItem::Button { cmd, tip, icon, faded } => {
                let cmd = *cmd;
                let disabled = self.disabled.contains(&cmd);
                let icon = if disabled { faded.as_ref().or(icon.as_ref()) } else { icon.as_ref() };
                let label = tip.split_once('\t').map_or(tip.as_str(), |(name, _)| name).to_owned();
                let button = Button::new(("tool", index))
                    .ghost()
                    .with_size(Size::Small)
                    .h(rems(1.875))
                    .text_sm()
                    .disabled(disabled)
                    .selected(self.pressed.contains(&cmd))
                    .when_some(icon.cloned(), |button, icon| button.w(rems(1.875)).p_0().child(icon.with_size(Size::Size(cx.theme().font_size * 1.1))))
                    .when(icon.is_none(), |button| button.label(label))
                    .accessibility_label(tip.clone())
                    .tooltip(tip.clone())
                    .when_some(self.tool_focus[index].as_ref(), Button::track_focus)
                    .on_click(cx.listener(move |view, _, _, cx| view.tool_event(cmd, cx)));
                div().relative().flex_shrink_0().child(measure(self.tool_bounds[index].clone())).child(button).into_any_element()
            }
        }
    }

    fn render_header(header: &super::Header, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let spacing = crate::contract::theme::Theme::default().spacing;
        div()
            .id("pane-header")
            .flex()
            .items_center()
            .gap(length(spacing.md))
            .on_click(cx.listener(|_, _, _, cx| cx.emit(ChromeEvent::Header(HeaderEvent::Focus))))
            .when(header.current, |header| header.border_b_2().border_color(cx.theme().primary))
            .child(Button::new("focus-pane").ghost().label(header.title.clone()).accessibility_label(header.title.clone()).flex_1().on_click(cx.listener(
                |_, _, _, cx| {
                    cx.emit(ChromeEvent::Header(HeaderEvent::Focus));
                    cx.stop_propagation();
                },
            )))
            .when(header.dirty, |header| header.child("●"))
            .children(header.badge.iter().cloned())
            .children(header.close_label.as_ref().map(|label| {
                Button::new("close-pane").ghost().label(label.clone()).accessibility_label(label.clone()).on_click(cx.listener(|_, _, _, cx| {
                    cx.emit(ChromeEvent::Header(HeaderEvent::Close));
                    cx.stop_propagation();
                }))
            }))
    }

    fn render_status(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let spacing = crate::contract::theme::Theme::default().spacing;
        let segments: Vec<_> = self
            .segments
            .iter()
            .enumerate()
            .rev()
            .map(|(index, segment)| {
                let bounds = Rc::new(Cell::new(Bounds::default()));
                let measured = bounds.clone();
                let content = if segment.id.is_some() {
                    Button::new(("status-segment", index))
                        .ghost()
                        .h(rems(1.625))
                        .text_sm()
                        .label(segment.text.clone())
                        .accessibility_label(segment.text.clone())
                        .when_some(self.status_focus[index].as_ref(), Button::track_focus)
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(id) = view.segments.get(index).and_then(|segment| segment.id) {
                                let (x, y) = coordinates(bounds.get().origin);
                                cx.emit(ChromeEvent::Status(crate::contract::chrome::StatusEvent::Clicked(id, x, y)));
                            }
                        }))
                        .into_any_element()
                } else {
                    div().px(length(spacing.md)).child(segment.text.clone()).into_any_element()
                };
                div().relative().flex().items_center().child(measure(measured)).child(Separator::vertical().h(length(spacing.xl))).child(content)
            })
            .collect();
        div()
            .id("chrome-status")
            .role(Role::Status)
            .aria_label(self.labels.status.clone())
            .capture_key_down(cx.listener(|view, event, window, cx| view.bar_key(Bar::Status, event, window, cx)))
            .child(
                StatusBar::new()
                    .w_full()
                    .h(rems(1.875))
                    .py_0()
                    .text_sm()
                    .left(div().min_w_0().truncate().child(self.status_left.clone()))
                    .right(div().flex().items_center().children(segments)),
            )
    }

    fn menu_key(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.is_some() || !self.visibility.menus {
            return;
        }
        if event.keystroke.key == "f10" {
            self.focus_bar(Bar::Menus, window, cx);
            cx.stop_propagation();
            return;
        }
        if !event.keystroke.modifiers.alt {
            return;
        }
        let Some(ch) = event.keystroke.key.chars().next() else { return };
        let index = self.menus.iter().position(|heading| {
            let (label, mnemonic) = crate::contract::mnemonic::split_mnemonic(&heading.label);
            mnemonic.and_then(|index| label.chars().nth(index)).is_some_and(|key| key.eq_ignore_ascii_case(&ch))
        });
        if let Some(index) = index {
            let bounds = self.menu_bounds[index].get();
            let at = point(bounds.origin.x, bounds.bottom());
            if let Err(error) = self.open_menu(index, at, window, cx) {
                cx.emit(ChromeEvent::Error(error));
            }
            cx.stop_propagation();
        }
    }
}

fn measure(at: Rc<Cell<Bounds<Pixels>>>) -> impl IntoElement {
    canvas(move |bounds, _, _| at.set(bounds), |_, (), _, _| {}).absolute().size_full()
}
