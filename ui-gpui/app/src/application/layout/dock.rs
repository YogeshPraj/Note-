//! Docking: one document shown beside (or above or below) the main editor, sharing the same editor entity as its tab.
//! The pages stay in `Application.pages`; the layout model only says where each is shown, so save, close and recovery see
//! every document unchanged.
use super::model::{DEFAULT_SHARE, Place};
use crate::application::{
    Application, Page,
    workspace::{DockPane, Pane},
};
use gpui_kit::{AnyView, App, Context, Window};
use notepp_core::{commands as c, dock_layout::PaneHeading, session::DockSide};

pub(super) fn dock_side(id: usize) -> Option<DockSide> {
    id.checked_sub(c::ID_DOCK_BASE).and_then(|n| DockSide::ALL.get(n)).copied()
}

impl Application {
    fn strip_pages(&self, cx: &App) -> usize {
        self.pages.iter().filter(|page| Self::page_id(page, cx).is_some_and(|id| self.layout.place(id) == Place::Strip)).count()
    }

    fn active_page_id(&self, cx: &App) -> Option<u64> {
        self.active_placeable(cx).map(|(id, _)| id)
    }

    /// Dock Back is enabled while a dock exists.
    pub(in crate::application) fn layout_docked(&self) -> bool {
        self.layout.dock.is_some()
    }

    /// The active document may leave the strip (the strip never becomes empty).
    pub(in crate::application) fn layout_can_float(&self, cx: &App) -> bool {
        self.active_placeable(cx).is_some_and(|(id, caps)| caps.float && self.layout.can_leave_strip(id, self.strip_pages(cx)))
    }

    pub(in crate::application) fn layout_can_dock(&self, cx: &App) -> bool {
        self.active_placeable(cx)
            .is_some_and(|(id, caps)| caps.dock && (self.layout.place(id) == Place::Dock || self.layout.can_leave_strip(id, self.strip_pages(cx))))
    }

    /// Run a dock command. True when the id belongs to the dock feature.
    pub(in crate::application) fn dock_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if let Some(side) = dock_side(id) {
            self.dock_active(side, window, cx);
        } else if id == c::ID_FLOAT_TAB {
            self.float_active(window, cx);
        } else if id == c::ID_UNDOCK {
            self.dock_back(window, cx);
        } else if id == c::ID_FOCUS_OTHER {
            self.focus_other_pane(window, cx);
        } else {
            return false;
        }
        true
    }

    fn dock_active(&mut self, side: DockSide, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, caps)) = self.active_placeable(cx) else {
            self.report("Only a document or a picture can be docked.", cx);
            return;
        };
        if !caps.dock {
            self.report("A whiteboard can be shown in its own window but not docked.", cx);
            return;
        }
        if !self.layout_can_dock(cx) {
            self.report("The last tab in the strip cannot be docked.", cx);
            return;
        }
        if self.layout.place(id) == Place::Float {
            self.report("Dock the floating window back first.", cx);
            return;
        }
        let share = self.layout.dock.map_or(DEFAULT_SHARE, |dock| dock.share);
        self.layout.dock(id, side);
        self.layout.set_share(share);
        self.layout_changed(window, cx);
    }

    /// Dock Back: a floating active document returns to the strip, else the docked document does.
    pub(in crate::application) fn dock_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.active_page_id(cx).filter(|&id| self.layout.place(id) == Place::Float) {
            self.unfloat(id, window, cx);
            return;
        }
        let Some(dock) = self.layout.dock else {
            self.report("No document is docked.", cx);
            return;
        };
        self.layout.restore(dock.doc);
        self.layout_changed(window, cx);
    }
    /// F8: move between the main pane and the docked pane.
    fn focus_other_pane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dock) = self.layout.dock else {
            self.report("No document is docked.", cx);
            return;
        };
        let target = if self.active_page_id(cx) == Some(dock.doc) { self.main_index(cx) } else { self.page_index_of(dock.doc, cx) };
        match target {
            Some(index) => self.select(index, window, cx),
            None => self.report("The other pane has no document.", cx),
        }
    }

    pub(in crate::application) fn layout_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync(cx);
        if let Some(doc) = self.document() {
            let editor = doc.editor.clone();
            editor.update(cx, |editor, cx| editor.focus(window, cx));
        }
    }

    /// The page the main pane shows: the active page when it is not docked, else the one shown before, else the first.
    pub(in crate::application) fn main_index(&self, cx: &Context<Self>) -> Option<usize> {
        let shown = |index: usize| match self.pages.get(index) {
            Some(page) => Self::page_id(page, cx).is_none_or(|id| self.layout.place(id) == Place::Strip),
            None => false,
        };
        if shown(self.active) {
            return Some(self.active);
        }
        let remembered = self.bench(cx).and_then(|bench| bench.read(cx).main_doc()).and_then(|id| self.document_index(id)).filter(|&index| shown(index));
        remembered.or_else(|| (0..self.pages.len()).find(|&index| shown(index)))
    }

    fn heading(&self, index: usize, cx: &Context<Self>) -> Option<PaneHeading> {
        let current = index == self.active;
        match self.pages.get(index)? {
            Page::Document(doc) => {
                let title = doc
                    .path
                    .as_ref()
                    .and_then(|path| path.file_name())
                    .map_or_else(|| format!("Untitled {}", doc.id), |name| name.to_string_lossy().into_owned());
                Some(PaneHeading { title, modified: doc.editor.read(cx).model.is_dirty(), current })
            }
            Page::Media(media) => {
                let media = media.read(cx);
                Some(PaneHeading { title: media.title().to_owned(), modified: media.dirty(), current })
            }
            _ => None,
        }
    }

    /// The docked pane and the main pane's heading for the workbench.
    pub(in crate::application) fn dock_view(&self, cx: &Context<Self>) -> Option<DockPane> {
        let dock = self.layout.dock?;
        let index = self.page_index_of(dock.doc, cx)?;
        let view: AnyView = match &self.pages[index] {
            Page::Document(doc) => doc.editor.clone().into(),
            Page::Media(media) => media.clone().into(),
            _ => return None,
        };
        Some(DockPane { view, side: dock.side, share: dock.share, heading: self.heading(index, cx)? })
    }

    pub(in crate::application) fn main_heading(&self, index: usize, cx: &Context<Self>) -> Option<PaneHeading> {
        self.heading(index, cx)
    }

    /// Pressing in a pane makes its document the one commands act on.
    pub(in crate::application) fn pane_pressed(&mut self, pane: Pane, window: &mut Window, cx: &mut Context<Self>) {
        let target = match pane {
            Pane::Main => self.main_index(cx),
            Pane::Dock => self.layout.dock.and_then(|dock| self.page_index_of(dock.doc, cx)),
        };
        if let Some(index) = target.filter(|&index| index != self.active) {
            self.select(index, window, cx);
        }
    }
}
