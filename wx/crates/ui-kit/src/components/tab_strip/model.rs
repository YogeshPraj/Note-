//! The wx adapter supplies owner-scoped metrics to the shared tab layout.
pub use notepp_ui_contract::tabs::{ARROW_W, Btn, INSET, Layout, PLUS_W, Rows, SLOT, column};

#[derive(Debug, Default)]
pub struct Scroll(notepp_ui_contract::tabs::Scroll);

impl Scroll {
    pub fn reveal_active(&mut self) {
        self.0.reveal_active();
    }
    pub fn step(&mut self, button: Btn) {
        self.0.step(button);
    }
    pub fn layout(&mut self, widths: &[i32], active: usize, width: i32, rows: Rows) -> Layout {
        self.0.layout_with_theme(widths, active, width, rows, crate::theme::current())
    }
}
