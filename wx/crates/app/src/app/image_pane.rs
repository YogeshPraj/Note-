//! The picture editor: its messages, pasting a picture from the clipboard, and showing it instead of the editor.

use super::*;
use crate::imageedit::{self as ime, Message};
use notepp_core::workspace::TabKind;

/// A page owns its command request even when another pane currently has the keyboard.
pub(super) fn paste_from_page(app: &Shared, tab: u64) {
    command_from_page(app, tab, ID_PASTE);
}

pub(super) fn shortcut_from_page(app: &Shared, tab: u64, chord: notepp_core::shortcuts::Chord) {
    let id = app.borrow().keymap.command_for(&chord);
    if let Some(id) = id {
        command_from_page(app, tab, id);
    }
}

fn command_from_page(app: &Shared, tab: u64, id: usize) {
    let frame = app.borrow().frame;
    let app = app.clone();
    crate::widgets::defer::later(&frame, move || {
        if let Ok(mut a) = app.try_borrow_mut() {
            if !a.ws.tabs.iter().any(|t| t.id == tab && t.kind == TabKind::Image) {
                return;
            }
            if a.ws.main_is_image() && a.ws.tabs[a.ws.main_index()].id == tab {
                a.ws.focus_pane(false);
            } else if a.page_of(tab).is_some() {
                a.go_to_page(tab);
            } else {
                return;
            }
        } else {
            return;
        }
        run_command(&app, id);
    });
}

/// Run the page script with nothing borrowed, so errors and state replies can reach the app.
pub(super) fn send_pending_paste(app: &Shared) {
    let request = {
        let mut a = app.borrow_mut();
        let Some((tab, width, height, pixels)) = a.img.paste.take() else { return };
        let page = a.page_of(tab).map(|p| p.0).or_else(|| (a.ws.main_is_image() && a.ws.tabs[a.ws.main_index()].id == tab).then(|| a.imgv.clone()));
        page.map(|page| (page, width, height, pixels))
    };
    if let Some((page, width, height, pixels)) = request {
        ime::paste_pixels(&page, width, height, &pixels);
    } else {
        app.borrow().ui.error("The target picture is no longer open. Paste the image again.");
    }
}

impl App {
    /// What the page said (its keys and copies are handled before this, with nothing borrowed).
    pub(crate) fn image_message(&mut self, msg: Message) {
        match msg {
            Message::Ready => {
                self.imgv.mark_ready();
                self.img.shown = None;
            }
            Message::State { edited, content } => self.image_changed(edited, content),
            Message::Save => {
                self.command(ID_SAVE);
                return;
            }
            // Beside a dock or a floating window, the click brings the user back to the main window.
            Message::Focus => self.ws.focus_pane(false),
            Message::AgentDone(done) => self.mcp_board_done(done),
            Message::Error(message) => self.ui.error(&message),
            Message::Flushed | Message::CopyImage(_) | Message::Tab(_) | Message::Menu(_) | Message::Paste | Message::Shortcut(_) => {}
        }
        self.refresh();
    }

    /// The main window's page sent the picture as it is now. Only the picture on screen counts: an echo for another one is
    /// ignored.
    fn image_changed(&mut self, edited: bool, content: String) {
        let main = self.ws.main_is_image().then(|| self.ws.tabs[self.ws.main_index()].id);
        if let (Some(id), true) = (main, main == self.img.shown) {
            self.picture_changed(id, edited, content);
        }
    }

    /// The page showing `tab` has this picture now. By tab, not the active one: the page need not be where the keyboard is.
    pub(super) fn picture_changed(&mut self, tab: u64, edited: bool, content: String) {
        let Some(t) = self.ws.tabs.iter_mut().find(|t| t.id == tab && t.kind == TabKind::Image) else { return };
        if t.content == content {
            return;
        }
        t.content = content;
        EDITS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if edited {
            t.dirty = true;
        }
    }

    /// Paste a clipboard picture into the current image, or open a new picture when the active tab is text.
    /// False when there is no picture, so a text paste carries on as usual.
    pub(crate) fn paste_image(&mut self) -> bool {
        let Some((width, height, rgba)) = crate::services::clipboard::paste_image() else { return false };
        if self.ws.is_image() {
            let page = self.current_page();
            if !page.is_ready() {
                self.ui.error("The picture is still loading. Try pasting again when it is ready.");
                return true;
            }
            let tab = self.ws.tabs[self.ws.active].id;
            self.img.paste = Some((tab, width, height, notepp_core::textools::base64_encode(&rgba)));
        } else {
            self.open_picture(width, height, &rgba);
            self.img.captured = false;
        }
        true
    }

    /// Open RGBA pixels as a new picture tab.
    pub(crate) fn open_picture(&mut self, width: u32, height: u32, rgba: &[u8]) {
        self.ws.new_image(String::new());
        self.img.captured = true;
        self.img.pending = Some((width, height, notepp_core::textools::base64_encode(rgba)));
        self.refresh();
    }

    /// Show the picture page instead of the editor while a picture tab is active, and hand it the tab's picture when
    /// it has not got it yet.
    pub(crate) fn image_sync(&mut self) {
        let img = self.ws.main_is_image();
        if self.imgv.is_shown() != img {
            self.imgv.show(img);
            self.editor_pane.layout();
            if img {
                self.img.shown = None;
                if !self.imgv.is_loaded() {
                    self.imgv.load_html(&ime::page_html());
                }
            }
        }
        if !img || !self.imgv.is_ready() {
            return;
        }
        let dark = self.ws.theme.dark;
        if self.imgv.sync_dark(dark) {
            ime::set_theme(&self.imgv, dark);
        }
        let main = self.ws.main_index();
        let id = self.ws.tabs[main].id;
        if self.img.shown != Some(id) {
            self.img.shown = Some(id);
            let content = self.ws.tabs[main].content.clone();
            match self.img.pending.take() {
                Some((w, h, pixels)) => ime::load_pixels(&self.imgv, w, h, &pixels, std::mem::take(&mut self.img.captured)),
                None if !content.is_empty() => ime::load(&self.imgv, &content),
                None => {}
            }
            if self.ws.current_float().is_none() {
                self.imgv.set_focus();
            }
        }
    }

    /// Give the keyboard to what the active tab shows: its picture or board page, or the editor.
    pub(crate) fn focus_shown(&self) {
        if self.ws.is_library() {
            self.library.controls.query.set_focus();
        } else if self.ws.is_page() {
            self.current_page().set_focus();
        } else {
            self.stc().set_focus();
        }
    }
}
