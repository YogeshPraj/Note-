//! Dispatch for original file/tab lifecycle commands: tab metadata, ordering, recent/favourites and close subsets.
use super::{Application, Page, documents, documents::Action, layout::model::Place};
use gpui_kit::{Context, Window};
use notepp_core::workspace::{CloseOp, TAB_COLORS};
use notepp_ui_gpui::contract::dialog::{Request, Response};
use std::path::{Path, PathBuf};

impl Application {
    /// Run a lifecycle command. True iff the ID belongs to this module (failures are reported, never silent).
    pub(super) fn documents_command(&mut self, command: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if super::documents_tools::handles(command) {
            return self.tools_command(command, window, cx);
        }
        let Some(action) = documents::action(command) else {
            return false;
        };
        match action {
            Action::SaveCopy => self.save_copy(window, cx),
            Action::Reload => self.reload_document(None, window, cx),
            Action::Reopen(encoding) => self.reload_document(Some(encoding), window, cx),
            Action::Convert(encoding) => self.convert_document(encoding, window, cx),
            Action::Eol(eol) => self.set_eol(eol, window, cx),
            Action::Close(op) => self.close_subset(op, window, cx),
            Action::RestoreClosed => self.restore_closed(window, cx),
            Action::OpenAllRecent => {
                let paths = self.documents.lists.recent.iter().rev().cloned().collect();
                self.open_listed(paths, "The recent files list is empty.", window, cx);
            }
            Action::Recent(index) => {
                let paths = self.documents.lists.recent.get(index).cloned().into_iter().collect();
                self.open_listed(paths, "That recent file is no longer listed.", window, cx);
            }
            Action::Favourite(index) => {
                let paths = self.documents.lists.favourites.get(index).cloned().into_iter().collect();
                self.open_listed(paths, "That favourite is no longer listed.", window, cx);
            }
            Action::ClearRecent => {
                self.documents.lists.recent.clear();
                self.recovery.changed = true;
                self.report("Recent files list emptied.", cx);
            }
            Action::ToggleFavourite => self.toggle_favourite(cx),
            Action::Recycle => self.recycle_active(window, cx),
            Action::ClearReadOnly => self.clear_read_only(window, cx),
            Action::Pin => self.toggle_pin(cx),
            Action::Colour(index) => self.set_colour(TAB_COLORS.get(index).map(|(_, rgb)| *rgb), cx),
            Action::ColourNone => self.set_colour(None, cx),
            Action::ColourCustom => self.choose_colour(window, cx),
            Action::MoveTab(delta) => self.move_active(delta, cx),
            Action::Encrypt | Action::Decrypt | Action::ToggleEncryption | Action::LockEncryption | Action::EncryptionSettings => {
                self.protection_command(action, window, cx);
            }
        }
        true
    }

    /// [`Self::documents_enabled`] refined with the active media tab's own state (colour set, has a file).
    pub(super) fn documents_enabled_with(&self, command: usize, cx: &Context<Self>) -> bool {
        if super::documents_tools::handles(command) {
            return self.tools_enabled(command, cx);
        }
        if !self.documents_enabled(command) {
            return false;
        }
        let Some(media) = self.active_media() else {
            return true;
        };
        let media = media.read(cx);
        match documents::action(command) {
            Some(Action::ColourNone) => media.meta().color.is_some(),
            Some(Action::ToggleFavourite) => media.path().is_some(),
            _ => true,
        }
    }

    /// Whether the command can run now (for menus/palette); false does not mean unsupported.
    pub(super) fn documents_enabled(&self, command: usize) -> bool {
        let Some(action) = documents::action(command) else {
            return false;
        };
        let doc = self.document();
        let media = self.active_media().is_some();
        let has_path = doc.is_some_and(|doc| doc.path.is_some());
        let lists = &self.documents.lists;
        match action {
            Action::Reload | Action::Reopen(_) | Action::Recycle | Action::ClearReadOnly => has_path && !self.busy(),
            Action::SaveCopy | Action::Convert(_) | Action::Eol(_) => doc.is_some(),
            Action::Pin | Action::Colour(_) | Action::ColourCustom | Action::MoveTab(_) | Action::ToggleEncryption => doc.is_some() || media,
            Action::ColourNone => doc.is_some_and(|doc| doc.meta.color.is_some()) || media,
            Action::ToggleFavourite => has_path || media,
            Action::Close(_) => doc.is_some() && !self.busy(),
            Action::RestoreClosed => !lists.closed.is_empty(),
            Action::OpenAllRecent | Action::ClearRecent => !lists.recent.is_empty(),
            Action::Recent(index) => index < lists.recent.len(),
            Action::Favourite(index) => index < lists.favourites.len(),
            Action::Encrypt => doc.is_some_and(|doc| !doc.meta.protected) || media,
            Action::Decrypt => doc.is_some_and(|doc| doc.meta.protected) || media,
            Action::LockEncryption => self.documents.keys.unlocked(),
            Action::EncryptionSettings => true,
        }
    }

    fn open_listed(&mut self, paths: Vec<PathBuf>, empty: &str, window: &mut Window, cx: &mut Context<Self>) {
        if paths.is_empty() {
            self.report(empty, cx);
        } else {
            self.open_paths(paths, window, cx);
        }
    }

    fn restore_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.documents.lists.take_closed(std::path::Path::is_file) {
            Some(path) => {
                self.recovery.changed = true;
                self.open_paths(vec![path], window, cx);
            }
            None => self.report("No recently closed files.", cx),
        }
    }

    fn close_subset(&mut self, op: CloseOp, window: &mut Window, cx: &mut Context<Self>) {
        let (mut dirty, mut pinned, mut ids) = (Vec::new(), Vec::new(), Vec::new());
        for page in &self.pages {
            // Floating windows are separate surfaces: bulk close never touches them.
            let floating = |id: u64| self.layout.place(id) == Place::Float;
            match page {
                Page::Document(doc) if !floating(doc.id) => {
                    dirty.push(doc.editor.read(cx).model.is_dirty());
                    pinned.push(doc.meta.pinned);
                    ids.push(Some(doc.id));
                }
                Page::Media(media) if !floating(media.read(cx).id()) => {
                    let media = media.read(cx);
                    dirty.push(media.dirty());
                    pinned.push(media.meta().pinned);
                    ids.push(Some(media.id()));
                }
                // A comparison holds no work, so it closes with the rest.
                Page::Compare(view) if !floating(view.read(cx).id()) => {
                    dirty.push(false);
                    pinned.push(false);
                    ids.push(Some(view.read(cx).id()));
                }
                // Library, preferences and palette pages may hold work this module cannot save, so they are never closed in bulk.
                _ => {
                    dirty.push(false);
                    pinned.push(false);
                    ids.push(None);
                }
            }
        }
        let ids: Vec<u64> = documents::close_set(op, self.active, &dirty, &pinned).into_iter().filter_map(|index| ids.get(index).copied().flatten()).collect();
        if ids.is_empty() {
            self.report("No documents match; pinned tabs are never closed in bulk.", cx);
        } else {
            self.close_documents(ids, window, cx);
        }
    }

    fn pins(&self, cx: &Context<Self>) -> Vec<bool> {
        self.pages
            .iter()
            .map(|page| match page {
                Page::Document(doc) => doc.meta.pinned,
                Page::Media(media) => media.read(cx).meta().pinned,
                _ => false,
            })
            .collect()
    }

    pub(super) fn active_document_mut(&mut self) -> Option<&mut super::Document> {
        match self.pages.get_mut(self.active) {
            Some(Page::Document(doc)) => Some(doc),
            _ => None,
        }
    }

    fn toggle_pin(&mut self, cx: &mut Context<Self>) {
        let index = self.active;
        if let Some(media) = self.active_media() {
            let meta = media.read(cx).meta().clone();
            media.update(cx, |media, cx| media.set_meta(!meta.pinned, meta.color, cx));
        } else if let Some(doc) = self.active_document_mut() {
            doc.meta.pinned = !doc.meta.pinned;
        } else {
            self.report("Only document and media tabs can be pinned.", cx);
            return;
        }
        let target = documents::pin_target(&self.pins(cx), index);
        self.recovery.changed = true;
        if target == index {
            self.sync(cx);
        } else {
            self.move_tab(index, target, cx);
        }
    }

    fn move_active(&mut self, delta: isize, cx: &mut Context<Self>) {
        let target = documents::move_target(&self.pins(cx), self.active, delta);
        if target == self.active {
            self.report("The tab cannot move further without crossing the pinned group.", cx);
        } else {
            self.move_tab(self.active, target, cx);
        }
    }

    fn set_colour(&mut self, colour: Option<(u8, u8, u8)>, cx: &mut Context<Self>) {
        let colour = colour.map(|(red, green, blue)| [red, green, blue]);
        if let Some(media) = self.active_media() {
            let pinned = media.read(cx).meta().pinned;
            media.update(cx, |media, cx| media.set_meta(pinned, colour, cx));
        } else if let Some(doc) = self.active_document_mut() {
            doc.meta.color = colour;
        } else {
            self.report("Only document and media tabs can be coloured.", cx);
            return;
        }
        self.recovery.changed = true;
        self.sync(cx);
    }

    fn choose_colour(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let start = self.document().and_then(|doc| doc.meta.color).map_or((128, 128, 128), |[red, green, blue]| (red, green, blue));
        self.present(
            Request::Colour(start),
            |app, result, _, cx| match result {
                Ok(Response::Colour(Some(colour))) => app.set_colour(Some(colour), cx),
                Ok(Response::Colour(None)) => {}
                other => app.report(format!("Cannot choose a tab colour: {other:?}"), cx),
            },
            window,
            cx,
        );
    }

    /// File path of the active document or media tab (None for unsaved tabs and auxiliary pages).
    pub(in crate::application) fn active_path(&self, cx: &Context<Self>) -> Option<std::path::PathBuf> {
        match self.active_media() {
            Some(media) => media.read(cx).path().map(Path::to_path_buf),
            None => self.document().and_then(|doc| doc.path.clone()),
        }
    }

    fn toggle_favourite(&mut self, cx: &mut Context<Self>) {
        let media = self.active_media();
        let path = self.active_path(cx);
        let Some(path) = path else {
            self.report("Save the tab to a file before adding it to Favourites.", cx);
            return;
        };
        let now = self.documents.lists.toggle_favourite(&path);
        if let (None, Some(doc)) = (&media, self.active_document_mut()) {
            doc.meta.favourite = now;
        }
        self.recovery.changed = true;
        self.report(if now { "Added to Favourites." } else { "Removed from Favourites." }, cx);
    }
}
