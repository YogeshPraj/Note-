use super::{Bar, ChromeEvent, ChromeView, Exit};
use crate::contract::{
    accessibility::{Item, Role, Step, moved, start, targets},
    geom::Rect,
};
use gpui::{App, Context, FocusHandle, KeyDownEvent, Window};

impl ChromeView {
    pub fn focused_bar(&self, window: &Window, cx: &App) -> Option<Bar> {
        if self.visibility.tabs && (self.tabs_focus.contains_focused(window, cx) || self.new_focus.is_focused(window)) {
            return Some(Bar::Tabs);
        }
        [Bar::Tools, Bar::Menus, Bar::Status].into_iter().find(|bar| self.bar_targets(*bar).iter().any(|(_, focus)| focus.is_focused(window)))
    }

    pub fn can_focus_bar(&self, bar: Bar) -> bool {
        self.bar_visible(bar) && (bar == Bar::Tabs || self.bar_targets(bar).iter().any(|(item, _)| !item.disabled))
    }

    /// Focus the shared accessibility model's selected/first enabled target.
    pub fn focus_bar(&self, bar: Bar, window: &mut Window, cx: &mut Context<Self>) {
        if !self.bar_visible(bar) {
            return;
        }
        if bar == Bar::Tabs {
            self.tabs_focus.focus(window, cx);
            window.focus_next(cx);
            return;
        }
        let entries = self.bar_targets(bar);
        let items: Vec<_> = entries.iter().map(|(item, _)| item.clone()).collect();
        if let Some((_, focus)) = start(&items).and_then(|index| entries.get(index)) {
            focus.focus(window, cx);
        }
    }

    pub(super) fn bar_key(&mut self, bar: Bar, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let step = match event.keystroke.key.as_str() {
            "left" => Some(Step::Back),
            "right" => Some(Step::Forward),
            "home" => Some(Step::First),
            "end" => Some(Step::Last),
            "tab" => {
                cx.emit(ChromeEvent::Exit(if event.keystroke.modifiers.shift { Exit::Previous } else { Exit::Next }));
                cx.stop_propagation();
                return;
            }
            "escape" => {
                cx.emit(ChromeEvent::Exit(Exit::Editor));
                cx.stop_propagation();
                return;
            }
            _ => None,
        };
        let Some(step) = step else { return };
        let entries = self.bar_targets(bar);
        let items: Vec<_> = entries.iter().map(|(item, _)| item.clone()).collect();
        let current = entries.iter().position(|(_, focus)| focus.is_focused(window));
        if let Some(index) = current.and_then(|index| moved(&targets(&items), index, step))
            && let Some((_, focus)) = entries.get(index)
        {
            focus.focus(window, cx);
            cx.stop_propagation();
        }
    }

    fn bar_targets(&self, bar: Bar) -> Vec<(Item, FocusHandle)> {
        let mut result = Vec::new();
        if !self.bar_visible(bar) {
            return result;
        }
        match bar {
            Bar::Tabs => {}
            Bar::Tools => self.tool_targets(&mut result),
            Bar::Menus => {
                for (index, (menu, focus)) in self.menus.iter().zip(&self.menu_focus).enumerate() {
                    result.push((semantic(&menu.label, Role::Menu, index), focus.clone()));
                }
            }
            Bar::Status => {
                for (segment, focus) in self.segments.iter().zip(&self.status_focus).rev() {
                    if let Some(focus) = focus {
                        result.push((semantic(&segment.text, Role::Button, result.len()), focus.clone()));
                    }
                }
            }
        }
        result
    }

    fn bar_visible(&self, bar: Bar) -> bool {
        match bar {
            Bar::Tabs => self.visibility.tabs,
            Bar::Tools => self.visibility.tools,
            Bar::Status => self.visibility.status,
            Bar::Menus => self.visibility.menus,
        }
    }

    fn tool_targets(&self, result: &mut Vec<(Item, FocusHandle)>) {
        for (tool, focus) in self.tools.iter().zip(&self.tool_focus) {
            if let (crate::contract::chrome::ToolItem::Button { cmd, tip, .. }, Some(focus)) = (tool, focus) {
                let mut item = semantic(tip, Role::Button, result.len());
                item.disabled = self.disabled.contains(cmd);
                result.push((item, focus.clone()));
            }
        }
        for (pill, focus) in self.pills.iter().zip(&self.pill_focus) {
            let mut item = semantic(&pill.text, Role::Button, result.len());
            item.disabled = self.disabled.contains(&pill.cmd);
            result.push((item, focus.clone()));
        }
    }
}

fn semantic(name: &str, role: Role, index: usize) -> Item {
    let left = i32::try_from(index).unwrap_or(i32::MAX - 1);
    Item::new(name, role, Rect::new(left, 0, left.saturating_add(1), 1))
}
