use super::{ChromeView, MenuView};
use crate::contract::{
    chrome::{Pill, ToolItem},
    error::{Result, UiError},
    menu::Entry,
};
use gpui::{Context, Window, point};

impl ChromeView {
    /// Dismiss the owner's menu after input in a native child, without restoring old GPUI focus.
    pub fn dismiss_popup_for_native_input(&mut self, cx: &mut Context<Self>) {
        if let Some(menu) = &self.menu {
            menu.update(cx, MenuView::dismiss_for_native_input);
        }
    }

    /// Tools from index `from` on belong to the open page: they get their own row below the tabs, so opening a page that
    /// has them does not move the tabs.
    pub fn set_page_tools(&mut self, from: usize, cx: &mut Context<Self>) {
        self.page_tools = from;
        cx.notify();
    }

    /// Show toggles that are on as pressed.
    pub fn set_tool_pressed(&mut self, cmd: usize, pressed: bool, cx: &mut Context<Self>) {
        let changed = if pressed { self.pressed.insert(cmd) } else { self.pressed.remove(&cmd) };
        if changed {
            cx.notify();
        }
    }

    /// Like `open_popup`, with the menu's bottom at `at`: for buttons at the bottom of the window.
    ///
    /// # Errors
    /// Rejects empty menus without dismissing an existing popup.
    pub fn open_popup_above(&mut self, entries: Vec<Entry>, at: gpui::Point<gpui::Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        self.open_popup(entries, at, window, cx)?;
        self.menu_up = true;
        Ok(())
    }

    /// Update progress pills without replacing focus handles for unchanged commands.
    pub fn set_pills(&mut self, pills: Vec<Pill>, cx: &mut Context<Self>) {
        if self.pills.len() == pills.len()
            && self.pills.iter().zip(&pills).all(|(old, new)| old.cmd == new.cmd && old.text == new.text && old.colour == new.colour)
        {
            return;
        }
        if self.pills.len() != pills.len() || self.pills.iter().zip(&pills).any(|(old, new)| old.cmd != new.cmd) {
            self.pill_focus = pills.iter().map(|_| cx.focus_handle()).collect();
        }
        self.pills = pills;
        cx.notify();
    }

    /// Present a command dropdown below its measured toolbar button.
    ///
    /// # Errors
    /// Rejects hidden, missing, disabled or unmeasured buttons.
    pub fn open_tool_popup(&mut self, cmd: usize, entries: Vec<Entry>, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        if !self.visibility.tools || self.disabled.contains(&cmd) {
            return Err(UiError::InvalidInput("Toolbar button is unavailable"));
        }
        let index = self
            .tools
            .iter()
            .position(|item| matches!(item, ToolItem::Button { cmd: id, .. } if *id == cmd))
            .ok_or(UiError::InvalidInput("Unknown toolbar command"))?;
        let bounds = self.tool_bounds[index].get();
        if bounds.size.width <= gpui::px(0.) || bounds.size.height <= gpui::px(0.) {
            return Err(UiError::InvalidInput("Toolbar button has not been laid out"));
        }
        self.open_popup(entries, point(bounds.origin.x, bounds.bottom()), window, cx)
    }
}
