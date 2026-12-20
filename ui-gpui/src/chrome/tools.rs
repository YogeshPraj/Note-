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
