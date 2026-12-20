//! Native Library controls, using the application's themed kit.

use notepp_core::{commands as c, registry};
use wxdragon::prelude::*;

use crate::widgets::contract::{
    control::{Control, List, TextValue},
    error::{Result as UiResult, UiError},
};
use crate::widgets::controls::{Button, Label, ListView, Panel, TextBox};

#[derive(Clone, Copy)]
pub(crate) struct Controls {
    pub panel: Panel,
    pub root: Label,
    pub choose: Button,
    pub refresh: Button,
    pub query: TextBox,
    pub tags: TextBox,
    pub search: Button,
    pub folders: ListView,
    pub notes: ListView,
    pub open: Button,
    pub cancel: Button,
    pub status: Label,
}

fn button(parent: &Panel, id: usize) -> Button {
    let label = registry::spec(id).map_or_else(String::new, |spec| spec.menu.to_owned());
    Button::new(parent, &label)
}

impl Controls {
    pub fn new(parent: &impl WxWidget) -> Self {
        let panel = Panel::new(parent);
        let root = Label::new(&panel, "No folder selected");
        let choose = button(&panel, c::ID_LIBRARY_FOLDER);
        let refresh = button(&panel, c::ID_LIBRARY_REFRESH);
        let query = TextBox::new(&panel, "", true);
        let tags = TextBox::new(&panel, "", true);
        query.set_tooltip("Match all words across titles, paths and note contents. Press Enter to search.");
        tags.set_tooltip("Match every inline tag, for example: #work #rust. Press Enter to search.");
        let search = button(&panel, c::ID_LIBRARY_SEARCH);
        let folders = ListView::new_virtual(&panel);
        let notes = ListView::new_virtual(&panel);
        folders.set_min_size(Size::new(crate::widgets::theme::current().px(180), -1));
        let open = button(&panel, c::ID_LIBRARY_OPEN);
        let cancel = button(&panel, c::ID_LIBRARY_CANCEL);
        let status = Label::new(&panel, "Choose a folder to browse your Markdown notes.");
        root.set_min_size(Size::new(0, -1));
        status.set_min_size(Size::new(0, -1));
        let controls = Self { panel, root, choose, refresh, query, tags, search, folders, notes, open, cancel, status };
        controls.layout();
        panel.show(false);
        controls
    }

    fn layout(&self) {
        let gap = crate::widgets::theme::current().px(8);
        let col = BoxSizer::builder(Orientation::Vertical).build();
        let header = BoxSizer::builder(Orientation::Horizontal).build();
        header.add(&self.root, 1, SizerFlag::AlignCenterVertical | SizerFlag::Right, gap);
        header.add(&self.choose, 0, SizerFlag::Right, gap);
        header.add(&self.refresh, 0, SizerFlag::empty(), 0);
        col.add_sizer(&header, 0, SizerFlag::Expand | SizerFlag::All, gap);
        col.add_sizer(&self.filters(gap), 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right, gap);
        let lists = BoxSizer::builder(Orientation::Horizontal).build();
        let folders = BoxSizer::builder(Orientation::Vertical).build();
        folders.add(&Label::new(&self.panel, "Folders"), 0, SizerFlag::Bottom, gap);
        folders.add(&self.folders, 1, SizerFlag::Expand, 0);
        let notes = BoxSizer::builder(Orientation::Vertical).build();
        notes.add(&Label::new(&self.panel, "Notes - double-click or press Enter to open"), 0, SizerFlag::Bottom, gap);
        notes.add(&self.notes, 1, SizerFlag::Expand, 0);
        lists.add_sizer(&folders, 0, SizerFlag::Expand | SizerFlag::Right, gap);
        lists.add_sizer(&notes, 1, SizerFlag::Expand, 0);
        col.add_sizer(&lists, 1, SizerFlag::Expand | SizerFlag::All, gap);
        let footer = BoxSizer::builder(Orientation::Horizontal).build();
        footer.add(&self.status, 1, SizerFlag::AlignCenterVertical | SizerFlag::Right, gap);
        footer.add(&self.cancel, 0, SizerFlag::Right, gap);
        footer.add(&self.open, 0, SizerFlag::empty(), 0);
        col.add_sizer(&footer, 0, SizerFlag::Expand | SizerFlag::Left | SizerFlag::Right | SizerFlag::Bottom, gap);
        self.panel.set_sizer(col, true);
    }

    fn filters(&self, gap: i32) -> BoxSizer {
        let row = BoxSizer::builder(Orientation::Horizontal).build();
        row.add(&Label::new(&self.panel, "Search"), 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, gap);
        row.add(&self.query, 2, SizerFlag::Expand | SizerFlag::Right, gap);
        row.add(&Label::new(&self.panel, "Tags"), 0, SizerFlag::AlignCenterVertical | SizerFlag::Right, gap);
        row.add(&self.tags, 1, SizerFlag::Expand | SizerFlag::Right, gap);
        row.add(&self.search, 0, SizerFlag::empty(), 0);
        row
    }

    pub fn editing(&self) -> bool {
        self.query.has_focus() || self.tags.has_focus()
    }

    pub fn set_status(&self, message: &str) {
        if let Err(error) = self.status.write_text(&mut (), message) {
            self.ui_failure(&error);
        }
        self.status.set_tooltip(message);
    }

    pub fn available(&self, busy: bool, has_root: bool, has_snapshot: bool) {
        if let Err(error) = self.update_available(busy, has_root, has_snapshot) {
            self.ui_failure(&error);
        }
    }

    fn update_available(&self, busy: bool, has_root: bool, has_snapshot: bool) -> UiResult<()> {
        let selected = self.notes.selection(&mut ())?.is_some();
        let states: [(&dyn Control, bool); 9] = [
            (&self.choose, !busy),
            (&self.refresh, !busy && has_root),
            (&self.search, !busy && has_snapshot),
            (&self.query, !busy),
            (&self.tags, !busy),
            (&self.folders, !busy && has_snapshot),
            (&self.notes, !busy && has_snapshot),
            (&self.open, !busy && selected),
            (&self.cancel, busy),
        ];
        for (control, enabled) in states {
            control.set_enabled(&mut (), enabled)?;
        }
        Ok(())
    }

    pub fn ui_failure(&self, error: &UiError) {
        let message = format!("Library UI: {error}");
        crate::app::trace(0, &message);
        if self.status.is_valid() {
            self.status.set_label(&message);
        }
    }
}
