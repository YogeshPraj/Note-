//! Window layout: where each document is shown (strip, dock, floating window), its persistence and the window modes.

mod apply;
mod dock;
mod float;
mod float_host;
mod geometry;
#[cfg(test)]
mod gui_tests;
mod media_float;
pub(crate) mod model;
pub(crate) mod modes;
mod order;
mod pages;
mod release;
pub(crate) mod store;

pub(in crate::application) use float::clamp_float;
pub(in crate::application) use float_host::FloatChrome;
pub(in crate::application) use media_float::PendingMove;

use crate::application::Application;
use gpui_kit::{Context, Window};
use notepp_core::commands as c;

/// Every command id of the layout feature: Dock Left/Right/Top/Bottom, Float Tab, Dock Back, Focus Other Pane, On Top,
/// Full Screen, Post-it and Distraction Free.
pub(crate) const COMMANDS: &[usize] = &[
    c::ID_DOCK_BASE,
    c::ID_DOCK_BASE + 1,
    c::ID_DOCK_BASE + 2,
    c::ID_DOCK_BASE + 3,
    c::ID_FLOAT_TAB,
    c::ID_UNDOCK,
    c::ID_FOCUS_OTHER,
    c::ID_ON_TOP,
    c::ID_FULLSCREEN,
    c::ID_POSTIT,
    c::ID_DISTRACTION,
];

impl Application {
    /// Run a layout command. True when the id belongs to this feature, including when it failed and said so.
    pub(in crate::application) fn layout_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.dock_command(id, window, cx) || self.modes_command(id, window, cx)
    }

    /// Switch on the saved modes after a restart; each runs through its own command, so the effects are the user's.
    pub(in crate::application) fn layout_apply_modes(&mut self, saved: store::SavedModes, window: &mut Window, cx: &mut Context<Self>) {
        for (on, id) in [(saved.on_top, c::ID_ON_TOP), (saved.postit, c::ID_POSTIT), (saved.distraction, c::ID_DISTRACTION)] {
            if on {
                self.modes_command(id, window, cx);
            }
        }
    }

    /// True when page `id` is shown in the dock or a floating window rather than the main strip.
    pub(in crate::application) fn media_floated(&self, id: u64) -> bool {
        self.layout.place(id) != model::Place::Strip
    }

    /// Menu check state of a layout toggle; None for ids that are not toggles.
    pub(in crate::application) fn layout_checked(&self, id: usize) -> Option<bool> {
        match id {
            c::ID_ON_TOP => Some(self.modes.on_top),
            c::ID_FULLSCREEN => Some(self.modes.fullscreen),
            c::ID_POSTIT => Some(self.modes.postit),
            c::ID_DISTRACTION => Some(self.modes.distraction),
            id => dock::dock_side(id).map(|side| self.layout.dock.is_some_and(|dock| dock.side == side)),
        }
    }
}
