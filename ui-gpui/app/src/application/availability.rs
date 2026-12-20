use super::{Application, Page, chrome, navigation::tab_index};
use gpui_kit::Context;
use notepp_core::{
    commands as c,
    registry::{self, CommandState},
};

impl Application {
    pub(super) fn enabled(&self, id: usize, cx: &Context<Self>) -> bool {
        if !chrome::supported(id) {
            return false;
        }
        if id == c::ID_CANCEL_FILE_WORK {
            return self.busy()
                || self.preview_export_active()
                || self.services.has_pending_work()
                || self.media_pages().iter().any(|media| media.read(cx).work_active());
        }
        if self.busy() || self.closing.is_some() || self.preview_export_active() {
            return false;
        }
        if let Some(enabled) = self.feature_available(id, cx) {
            return enabled;
        }
        if super::documents::handles(id) && !self.documents_enabled_with(id, cx) {
            return false;
        }
        if super::services::COMMANDS.contains(&id) && !self.services_enabled(id) {
            return false;
        }
        if super::search::COMMANDS.contains(&id) && !self.search_enabled(id, cx) {
            return false;
        }
        if self.editor_enabled(id, cx) == Some(false) {
            return false;
        }
        let document = self.document();
        if (registry::needs_text(id) || matches!(id, c::ID_SAVE | c::ID_SAVEAS | c::ID_READONLY | c::ID_PREVIEW)) && document.is_none() {
            return false;
        }
        if id == c::ID_SELALL && document.is_some_and(|doc| doc.editor.read(cx).model.is_empty()) {
            return false;
        }
        registry::is_enabled(id, self.command_state(cx))
    }

    fn feature_available(&self, id: usize, cx: &Context<Self>) -> Option<bool> {
        if tab_index(id).is_some() {
            return Some(self.tab_target(id).is_some());
        }
        if super::native::COMMANDS.contains(&id) {
            return Some(self.native_enabled(id, cx));
        }
        if super::layout::COMMANDS.contains(&id) {
            return Some(match id {
                c::ID_UNDOCK | c::ID_FOCUS_OTHER => self.layout_docked(),
                c::ID_FLOAT_TAB => self.layout_can_float(cx),
                c::ID_ON_TOP | c::ID_FULLSCREEN | c::ID_POSTIT | c::ID_DISTRACTION => true,
                _ => self.layout_can_dock(cx),
            });
        }
        if super::preview::EXPORT_COMMANDS.contains(&id) {
            return Some(self.preview_export_enabled());
        }
        if super::preview::PRINT_COMMANDS.contains(&id) {
            return Some(self.print_enabled());
        }
        if self.active_media().is_some() && super::media::COMMANDS.contains(&id) {
            return Some(!matches!(id, c::ID_UNDO | c::ID_REDO) && self.active_media().is_some_and(|view| !view.read(cx).busy()));
        }
        None
    }

    fn command_state(&self, cx: &Context<Self>) -> CommandState {
        let mut state = CommandState {
            has_selection: false,
            can_undo: false,
            can_redo: false,
            has_path: false,
            whiteboard: self.document().is_none(),
            image: false,
            docked: self.layout_docked(),
            can_float: self.layout_can_float(cx),
            markdown: self.preview_markdown_document(),
            library: matches!(self.pages.get(self.active), Some(Page::Library(_))),
            file_work: self.busy(),
        };
        if let Some(doc) = self.document() {
            let editor = doc.editor.read(cx);
            state.has_selection = !editor.model.selection().is_empty();
            state.can_undo = editor.model.can_undo() && !editor.model.is_read_only();
            state.can_redo = editor.model.can_redo() && !editor.model.is_read_only();
            state.has_path = doc.path.is_some();
        }
        state
    }
}
