use super::{Application, Document, Page, chrome};
use crate::{
    library::{LibraryEvent, LibraryView},
    rust_editor::Editor,
};
use gpui_kit::{AppContext as _, Context, KeyBinding, KeyBindingContextPredicate, Window};
use notepp_core::{commands as c, doc::Enc, keymap::KeyMap, registry, shortcuts::Chord};
use notepp_ui_gpui::contract::{error::UiError, quick_pick::Item};
use std::rc::Rc;

pub(super) fn tab_index(id: usize) -> Option<usize> {
    [c::ID_TAB_BASE, c::ID_WINDOW_DOC_BASE].into_iter().find_map(|base| id.checked_sub(base).filter(|index| *index < 9))
}

impl Application {
    pub(super) fn subscribe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.subscriptions.push(cx.subscribe_in(&self.chrome, window, |app, _, event, window, cx| app.chrome_event(event, window, cx)));
        let me = cx.entity().downgrade();
        self.chrome.update(cx, |chrome, _| {
            chrome.set_tab_preview(move |position, cx| me.upgrade().map(|app| app.read(cx).tab_preview(position, cx)).unwrap_or_default());
        });
        self.subscriptions.push(cx.observe_window_activation(window, |app, window, cx| {
            if window.is_window_active() {
                app.layout_main_activated(cx);
                app.check_external_changes(window, cx);
            }
        }));
    }

    /// Every command's chords that work here; `true` marks a second chord ("Ctrl+Z or Alt+Backspace").
    fn command_chords(&self) -> Vec<(usize, Chord, bool)> {
        let keys = KeyMap::build(&self.settings.shortcuts);
        chrome::commands(self)
            .chain(self.settings.shortcuts.keys().filter_map(|id| id.parse::<usize>().ok()))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .filter(|id| chrome::supported(*id))
            .flat_map(|id| keys.chord(id).map(|key| (id, key, false)).into_iter().chain(keys.alternates(id).into_iter().map(move |key| (id, key, true))))
            .filter(|(_, key, _)| !crate::commands::shadowed(&keys, *key))
            .collect()
    }

    pub(super) fn bind_commands(&mut self, cx: &mut Context<Self>) {
        let binding = || {
            let context = Rc::new(KeyBindingContextPredicate::parse("NoteppApp").map_err(std::io::Error::other)?);
            // A second chord the editing surface binds itself (Shift+Del deletes there) must win inside the editor too.
            let editor = Rc::new(KeyBindingContextPredicate::parse(crate::rust_editor::KEY_CONTEXT).map_err(std::io::Error::other)?);
            self.command_chords()
                .into_iter()
                .flat_map(|(id, key, second)| [Some(context.clone()), second.then(|| editor.clone())].into_iter().flatten().map(move |at| (id, key, at)))
                .map(|(id, key, at)| {
                    KeyBinding::load(&crate::commands::kit_chord(key), Box::new(crate::commands::CoreCommand(id)), Some(at), false, None, cx)
                        .map_err(std::io::Error::other)
                })
                .collect::<std::io::Result<Vec<_>>>()
        };
        match binding() {
            Ok(bindings) => {
                crate::commands::replace_bindings(cx, bindings);
                self.native_sync_keys();
            }
            Err(error) => self.report(format!("Cannot bind application shortcuts: {error}"), cx),
        }
    }

    pub(super) fn new_document(&mut self, text: &str, path: Option<std::path::PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        // Every tab keeps the plain drive form, also one restored from a session saved with a `\\?\` path.
        let path = path.map(notepp_core::library::plain);
        let default_eol = text.is_empty() && path.is_none();
        if let Err(error) = crate::rust_editor::check_document(text) {
            self.report(error, cx);
            return;
        }
        let Some(id) = self.next_id.checked_add(1) else {
            self.report("Document identity exhausted.", cx);
            return;
        };
        self.next_id = id;
        let zoom = self.settings.zoom;
        let search_focus = self.search_focus(cx);
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(text, &self.settings, window, cx);
            editor.set_zoom(zoom, cx);
            editor.set_search_focus(search_focus, cx);
            editor
        });
        self.bind_editor_events(&editor, window, cx);
        editor.update(cx, |editor, _| {
            editor.set_path_language(path.as_deref());
        });
        self.pages.push(Page::Document(Document {
            id,
            editor,
            path,
            encoding: Enc::from_key(&self.settings.new_doc_encoding),
            baseline: None,
            meta: crate::storage::TabMeta::default(),
        }));
        if default_eol {
            self.apply_new_document_eol(id, cx);
        }
        self.select(self.pages.len() - 1, window, cx);
        self.recovery.changed = true;
    }

    pub(super) fn select(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.pages.len() {
            self.report("The selected tab no longer exists.", cx);
            return;
        }
        if self.layout_select(index, cx) {
            return;
        }
        self.active = index;
        self.preview.changed = true;
        self.update_preview_visibility(cx);
        if let Some((id, editor)) = self.document().map(|document| (document.id, document.editor.clone())) {
            self.last_document = Some(id);
            editor.update(cx, |editor, cx| editor.focus(window, cx));
            self.search_follow(window, cx);
        }
        self.sync(cx);
    }

    pub(super) fn move_tab(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        if from >= self.pages.len() || to >= self.pages.len() {
            self.report("Invalid tab move.", cx);
            return;
        }
        let selected = self.active;
        let page = self.pages.remove(from);
        self.pages.insert(to, page);
        self.active = if selected == from {
            to
        } else if from < selected && selected <= to {
            selected - 1
        } else if to <= selected && selected < from {
            selected + 1
        } else {
            selected
        };
        self.recovery.changed = true;
        self.sync(cx);
    }

    /// Every document's model up to its editing surface (see `Editor::sync_surface`), before anything reads them.
    pub(super) fn sync_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for page in &self.pages {
            if let Page::Document(doc) = page {
                doc.editor.update(cx, |editor, cx| editor.sync_surface(window, cx));
            }
        }
    }

    pub(super) fn command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_editors(window, cx);
        if !self.enabled(id, cx) {
            // Esc with nothing to cancel is not a mistake.
            if id == c::ID_CANCEL_FILE_WORK {
                return;
            }
            self.report("This command is not available in the current state.", cx);
            return;
        }
        if self.feature_command(id, window, cx) {
            self.sync(cx);
            return;
        }
        match id {
            id if super::native::COMMANDS.contains(&id) => {
                self.native_command(id, window, cx);
            }
            c::ID_NEW => self.new_document("", None, window, cx),
            c::ID_OPEN => self.choose_open(window, cx),
            c::ID_SAVE | c::ID_SAVEAS => {
                if let Some(doc) = self.document() {
                    self.save_document(doc.id, id == c::ID_SAVEAS, window, cx);
                }
            }
            c::ID_SAVEALL => self.save_all(window, cx),
            c::ID_CLOSE => self.request_close(self.active, window, cx),
            c::ID_CLOSE_ALL => self.close_all(window, cx),
            c::ID_EXIT => self.request_exit(window, cx),
            c::ID_LIBRARY => self.toggle_library(window, cx),
            // As in the wx shell: paper and margins are chosen in the system print dialog itself.
            c::ID_PAGE_SETUP => self.report("Page margins are set in the print dialog.", cx),
            // The Library panel's own buttons, reached from the palette and shortcuts while it is open.
            id if (c::ID_LIBRARY_FOLDER..=c::ID_LIBRARY_CANCEL).contains(&id) => {
                if let Some(view) = self.library.as_ref().map(|(view, _)| view.clone()) {
                    view.update(cx, |library, cx| library.command(id, window, cx));
                }
            }
            id if super::preferences::handles(id) => {
                self.preferences_command(id, window, cx);
            }
            c::ID_PREVIEW => self.toggle_preview(window, cx),
            c::ID_THEME => self.toggle_theme(window, cx),
            c::ID_PALETTE => self.open_palette(window, cx),
            c::ID_NEXT_AREA | c::ID_PREV_AREA => self.cycle_area(id == c::ID_PREV_AREA, window, cx),
            c::ID_CANCEL_FILE_WORK => self.cancel_operations(cx),
            c::ID_NEXT_TAB | c::ID_PREV_TAB => self.cycle_tab(id == c::ID_PREV_TAB, window, cx),
            c::ID_COLUMN_EDITOR => self.column_editor(window, cx),
            _ => {
                if let Some(doc) = self.document() {
                    doc.editor.update(cx, |editor, cx| editor.command(id, window, cx));
                }
            }
        }
        self.sync(cx);
    }

    fn cancel_operations(&mut self, cx: &mut Context<Self>) {
        self.cancel_preview_export(cx);
        self.services.cancel_all();
        for media in self.media_pages() {
            if media.read(cx).work_active() {
                media.update(cx, crate::media::Media::cancel_work);
            }
        }
        if let Some(cancel) = &self.cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn feature_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if super::workspace::handles(id) {
            self.workspace_command(id, window, cx);
            return true;
        }
        if super::layout::COMMANDS.contains(&id) {
            self.layout_command(id, window, cx);
            return true;
        }
        if tab_index(id).is_some() {
            if let Some(index) = self.tab_target(id) {
                self.select(index, window, cx);
            } else {
                self.report("The requested tab is no longer available.", cx);
            }
            return true;
        }
        match id {
            c::ID_UPDATE_PILL => self.update_pill_action(window, cx),
            id if super::preview::PRINT_COMMANDS.contains(&id) => {
                self.print_command(id, window, cx);
            }
            id if super::search::COMMANDS.contains(&id) => {
                self.search_command(id, window, cx);
            }
            id if super::preview::EXPORT_COMMANDS.contains(&id) => {
                self.preview_export_command(id, window, cx);
            }
            id if self.media_command(id, window, cx) => return true,
            id if super::documents::handles(id) => {
                self.documents_command(id, window, cx);
            }
            id if super::services::COMMANDS.contains(&id) => {
                self.services_command(id, window, cx);
            }
            _ => return false,
        }
        true
    }

    fn toggle_library(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.library.is_some() {
            self.close_library(cx);
            return;
        }
        let Some(owner) = self.owner.clone() else {
            self.report(UiError::Detached, cx);
            return;
        };
        match LibraryView::mount(self.settings.library_folder.clone(), owner, window, cx) {
            Ok(view) => {
                view.update(cx, |view, cx| view.set_keymap(&KeyMap::build(&self.settings.shortcuts), cx));
                let events = cx.subscribe_in(&view, window, |app, _, event, window, cx| match event {
                    LibraryEvent::Open(path) => app.open_paths(vec![path.clone()], window, cx),
                    LibraryEvent::RootSelected(root) => {
                        app.settings.library_folder = Some(root.clone());
                        app.save_preferences(cx);
                    }
                    LibraryEvent::Error(error) => app.report(error, cx),
                    LibraryEvent::Close => app.close_library(cx),
                });
                if let Some(bench) = self.bench(cx) {
                    bench.update(cx, |bench, cx| bench.set_library(Some(view.clone().into()), cx));
                }
                self.library = Some((view, events));
                self.sync(cx);
            }
            Err(error) => self.report(error, cx),
        }
    }

    fn close_library(&mut self, cx: &mut Context<Self>) {
        self.library = None;
        if let Some(bench) = self.bench(cx) {
            bench.update(cx, |bench, cx| bench.set_library(None, cx));
        }
        self.sync(cx);
    }

    /// A popup over the editor, like Quick Open: every command that can run now, with its shortcut on the right.
    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys = KeyMap::build(&self.settings.shortcuts);
        let items = chrome::commands(self)
            .filter(|id| self.enabled(*id, cx))
            .filter_map(|id| {
                let shortcut = keys.chord(id).map(|key| notepp_core::shortcuts::format(&key)).unwrap_or_default();
                registry::spec(id).map(|spec| Item::new(spec.palette, shortcut, id))
            })
            .collect();
        self.show_commands(items, window, cx);
    }

    pub(super) fn remove_auxiliary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pages.remove(self.active);
        if self.pages.is_empty() {
            self.new_document("", None, window, cx);
        } else {
            let next = self.last_document.and_then(|id| self.document_index(id)).unwrap_or_else(|| self.active.min(self.pages.len() - 1));
            self.select(next, window, cx);
        }
    }
}
