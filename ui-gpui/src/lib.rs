//! GPUI Kit renderer and capability ports for the shared presentation boundary.
extern crate gpui_kit as gpui;

pub mod chrome;
mod controls;
mod dialogs;
pub mod forms;
#[allow(unsafe_code)]
mod platform;
pub mod progress;
pub mod quick_pick;
pub mod settings;
pub mod theme;
pub mod tree_panel;
mod window;

pub use controls::{ControlView, GpuiButton, GpuiInput, GpuiList, GpuiToggle};
pub use dialogs::GpuiDialogs;
pub use notepp_ui_contract as contract;
pub use window::GpuiWindow;

/// One owner window and its UI-thread application context.
pub struct GpuiContext<'a> {
    pub window: &'a mut gpui::Window,
    pub app: &'a mut gpui::App,
}

impl std::fmt::Debug for GpuiContext<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuiContext").field("window", &self.window.window_handle()).finish_non_exhaustive()
    }
}
