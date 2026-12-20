//! The data the workbench draws. The application pushes these in; the workbench never owns a document or a tree.
use super::tree::Row;
use gpui_kit::AnyView;
use notepp_core::{dock_layout::PaneHeading, session::DockSide};
use std::{path::PathBuf, rc::Rc};

/// The docked document's pane beside (or above or below) the main editor.
#[derive(Clone, Debug)]
pub(crate) struct DockPane {
    pub(crate) view: AnyView,
    pub(crate) side: DockSide,
    /// Thousandths of the space the pane takes.
    pub(crate) share: u32,
    pub(crate) heading: PaneHeading,
}

#[derive(Clone, Debug)]
pub(crate) struct TreePane {
    pub(crate) title: String,
    pub(crate) rows: Rc<Vec<Row>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pane {
    Main,
    Dock,
}

/// What the user asked of the workbench; the application decides what happens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Open(PathBuf),
    Toggle(PathBuf),
    Refresh,
    CloseTree,
    /// The divider moved; the new share in thousandths.
    Share(u32),
    DockBack,
    /// The user pressed in a pane: commands now apply to its document.
    Pane(Pane),
    /// A side-panel row was activated; its target as the panel's kind defines it.
    Side(usize),
    CloseSide,
    /// Delete was pressed on a side-panel row; its target as the panel's kind defines it.
    SideDelete(usize),
}
