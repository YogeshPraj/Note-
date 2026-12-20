//! Shared settings data, with a wx-only custom-area extension.
pub use notepp_ui_contract::settings::{Value, page_index, parse_number};
use std::rc::Rc;
pub type Control = notepp_ui_contract::settings::Control<Custom>;
pub type Row = notepp_ui_contract::settings::Row<Custom>;
pub type Page = notepp_ui_contract::settings::Page<Custom>;
pub type Builder = Rc<dyn Fn(&wxdragon::prelude::Panel, &super::page::Report)>;

#[derive(Clone)]
pub struct Custom {
    pub size: (i32, i32),
    pub build: Builder,
}
impl std::fmt::Debug for Custom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Custom").field("size", &self.size).finish_non_exhaustive()
    }
}
impl PartialEq for Custom {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size && Rc::ptr_eq(&self.build, &other.build)
    }
}
