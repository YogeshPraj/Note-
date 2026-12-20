//! The workspace: the folder tree, Quick Open and the Window menu, drawn by the workbench around the active page.

mod bench;
mod commands;
mod host;
pub(crate) mod loader;
mod overlay;
mod pane;
mod panel;
mod persist;
pub(crate) mod quickopen;
mod side;
mod side_panel;
mod side_view;
pub(crate) mod tree;
mod tree_view;
pub(crate) mod windows;

pub(crate) use bench::Workbench;
pub(crate) use commands::{COMMANDS, handles};
pub(crate) use pane::{DockPane, Pane};
