//! Application integration for picture and whiteboard tabs (`Page::Media`).
use super::{Application, Page};
use crate::media::{self, Init, Kind, Media, MediaEvent, State};
use crate::platform::clipboard;
use crate::storage::TabMeta;
use gpui_kit::{AppContext as _, Context, Entity, Window};
use notepp_core::{
    commands::{ID_CLOSE, ID_COPY, ID_NEW_WB, ID_PASTE, ID_REDO, ID_SAVE, ID_SAVE_COPY, ID_SAVEAS, ID_UNDO},
    image, whiteboard,
};
use notepp_ui_gpui::{chrome::ChromeView, contract::accessibility::Bar};
use std::{io, path::PathBuf};

mod files;

/// Command IDs handled by `media_command`.
pub(super) const COMMANDS: &[usize] = &[ID_NEW_WB, ID_UNDO, ID_REDO, ID_PASTE, ID_COPY, ID_SAVE, ID_SAVEAS, ID_SAVE_COPY];

impl Application {
    /// True when the command belongs to media tabs and was handled, including reported failures. Everything else is left to other owners.
    pub(super) fn media_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if id == ID_NEW_WB {
            self.new_whiteboard(window, cx);
            return true;
        }
        let Some(media) = self.active_media() else {
            return id == ID_PASTE && Self::paste_picture_tab(window, cx);
        };
        match id {
            ID_UNDO | ID_REDO => media.update(cx, |media, cx| media.history(id == ID_REDO, cx)),
            ID_PASTE => media.update(cx, Media::paste),
            ID_COPY => media.update(cx, Media::copy),
            ID_SAVE => self.save_media(&media, window, cx),
            ID_SAVEAS => self.save_media_as(&media, true, window, cx),
            ID_SAVE_COPY => self.save_media_as(&media, false, window, cx),
            _ => return false,
        }
        true
    }

    pub(super) fn active_media(&self) -> Option<Entity<Media>> {
        match self.pages.get(self.active) {
            Some(Page::Media(media)) => Some(media.clone()),
            _ => None,
        }
    }

    pub(super) fn media_pages(&self) -> Vec<Entity<Media>> {
        self.pages.iter().filter_map(|page| if let Page::Media(media) = page { Some(media.clone()) } else { None }).collect()
    }

    /// Native children sit above GPUI; hide them whenever an overlay, dialog or long job is showing. Call from render and `present`.
    pub(super) fn update_media_visibility(&mut self, cx: &mut Context<Self>) {
        let allowed = !self.preview.overlay && self.preview.dialogs == 0 && !self.busy();
        let active = self.active;
        let floated: Vec<bool> = self.pages.iter().map(|page| matches!(page, Page::Media(media) if self.media_floated(media.read(cx).id()))).collect();
        for (index, page) in self.pages.iter().enumerate() {
            if let Page::Media(media) = page {
                let visible = allowed && (index == active || floated[index]);
                media.update(cx, |media, cx| media.set_active(visible, cx));
            }
        }
    }

    pub(super) fn set_media_theme(&mut self, cx: &mut Context<Self>) {
        let dark = self.dark;
        for media in self.media_pages() {
            media.update(cx, |media, cx| media.set_dark(dark, cx));
        }
    }

    pub(super) fn new_whiteboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let title = whiteboard::next_title(self.tab_titles(cx).iter().map(String::as_str));
        self.add_media(
            Fresh { title, path: None, stamp: None, state: State::blank_board(), protected: false, reserved: None, meta: TabMeta::default() },
            window,
            cx,
        );
    }

    /// Open a media file on a worker under a `reserved` tab id (stable layout identity) with restored `meta`. On any failure
    /// (read, decode, native mount) `failed` receives the typed error instead of a generic report; no tab is created.
    pub(in crate::application) fn open_media_path_with_id(
        &mut self,
        path: PathBuf,
        reserved: Option<u64>,
        meta: crate::storage::TabMeta,
        failed: impl FnOnce(&mut Self, io::Error, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let worker = path.clone();
        let key = self.documents.keys.dek().cloned();
        self.run_job_result(
            "Opening...",
            window,
            cx,
            move |cancel| media::open(&worker, key.as_ref(), cancel).map_err(io::Error::from),
            move |app, result, cancelled, window, cx| match result {
                Ok(_) if cancelled => failed(app, io::Error::new(io::ErrorKind::Interrupted, "Opening was cancelled."), cx),
                Ok(opened) => {
                    let title = path.file_name().map_or_else(|| "picture".into(), |name| name.to_string_lossy().into_owned());
                    let state = State::new(opened.kind, opened.content, false);
                    let fresh = Fresh { title, path: Some(path), stamp: opened.stamp, state, protected: opened.protected, reserved, meta };
                    if let Err(error) = app.try_add_media(fresh, window, cx) {
                        failed(app, error, cx);
                    }
                }
                Err(error) => failed(app, error, cx),
            },
        );
    }

    /// A new unsaved picture tab from encoded picture bytes (a clipboard paste or a captured screen). Decoding runs on a worker.
    pub(super) fn open_picture_bytes(bytes: Vec<u8>, window: &mut Window, cx: &mut Context<Self>) {
        Self::open_picture_with(bytes, None, window, cx);
    }

    /// With a `reserved` tab id (from `new_picture`), the tab is created under that id and a decode or native failure is reported against it.
    pub(super) fn open_picture_with(bytes: Vec<u8>, reserved: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        let work = cx.background_spawn(async move { media::tab_content(&bytes) });
        cx.spawn_in(window, async move |entity, cx| {
            let result = work.await;
            let delivered = cx.update(|window, cx| {
                entity.update(cx, |app, cx| {
                    let opened = result.map_err(io::Error::other).and_then(|content| {
                        let title = image::next_title(app.tab_titles(cx).iter().map(String::as_str));
                        let state = State::new(Kind::Image, content, true);
                        app.try_add_media(Fresh { title, path: None, stamp: None, state, protected: false, reserved, meta: TabMeta::default() }, window, cx)
                    });
                    match (opened, reserved) {
                        (Err(error), Some(id)) => app.mcp_picture_failed(id, &error.to_string(), cx),
                        (Err(error), None) => app.report(error, cx),
                        (Ok(()), _) => {}
                    }
                })
            });
            if let Err(error) = delivered {
                eprintln!("Cannot deliver the new picture tab: {error}");
            }
        })
        .detach();
    }

    /// Ctrl+V outside a media tab: a clipboard that holds only a picture opens a new picture tab. Returns whether it did.
    fn paste_picture_tab(window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard().filter(|item| item.text().is_none()) else { return false };
        let Some(bytes) = media::picture_bytes(&item) else { return false };
        Self::open_picture_bytes(bytes, window, cx);
        true
    }

    fn tab_titles(&self, cx: &Context<Self>) -> Vec<String> {
        self.pages
            .iter()
            .filter_map(|page| match page {
                Page::Media(media) => Some(media.read(cx).title().to_owned()),
                Page::Document(doc) => doc.path.as_ref().and_then(|path| path.file_name()).map(|name| name.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect()
    }

    fn add_media(&mut self, fresh: Fresh, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(error) = self.try_add_media(fresh, window, cx) {
            self.report(error, cx);
        }
    }

    /// Mount a tab; a `reserved` id (see `new_picture`) is used instead of allocating one.
    fn try_add_media(&mut self, fresh: Fresh, window: &mut Window, cx: &mut Context<Self>) -> io::Result<()> {
        let Fresh { title, path, stamp, state, protected, reserved, meta } = fresh;
        let Some(owner) = self.owner.clone() else {
            return Err(io::Error::other("The media tab has no native window owner."));
        };
        let id = match reserved {
            Some(id) => id,
            None => self.next_id.checked_add(1).ok_or_else(|| io::Error::other("No more tab identities."))?,
        };
        self.next_id = self.next_id.max(id);
        let init = Init { id, title, path, stamp, state, dark: self.dark, profile: self.session_dir.clone(), protected, meta };
        let media = Media::mount(&owner, init, window, cx)?;
        Self::bind_media_events(&media, window, cx);
        self.pages.push(Page::Media(media));
        self.select(self.pages.len() - 1, window, cx);
        self.recovery.changed = true;
        Ok(())
    }

    /// Route the page's events to the application with window as the current window (commands, dialogs, errors and the clipboard use it).
    /// Call again with the target window whenever the page's native host moves; the previous route ends with the replacement.
    pub(in crate::application) fn bind_media_events(media: &Entity<Media>, window: &mut Window, cx: &mut Context<Self>) {
        let id = media.read(cx).id();
        let route = cx.subscribe_in(media, window, move |app, _, event, window, cx| app.media_event(id, event, window, cx));
        media.update(cx, |media, _| media.set_route(route));
    }

    fn media_event(&mut self, id: u64, event: &MediaEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            MediaEvent::Changed | MediaEvent::MetaChanged => {
                self.recovery.changed = true;
                self.sync(cx);
            }
            MediaEvent::Saved(path) => {
                self.recovery.changed = true;
                self.report(format!("Saved {}", path.display()), cx);
                // Edits made while the write ran keep the tab dirty: the close must not treat that save as final.
                let clean = self.media_entity(id, cx).is_some_and(|media| !media.read(cx).dirty());
                self.media_close_progress(id, clean, window, cx);
            }
            MediaEvent::Command(id) => self.command(*id, window, cx),
            MediaEvent::Shortcut(chord) if chord == "Ctrl+W" => self.command(ID_CLOSE, window, cx),
            MediaEvent::Shortcut(chord) => self.report(format!("The shortcut {chord} is not available in this page."), cx),
            MediaEvent::Menu(key) => self.media_menu(key, window, cx),
            MediaEvent::Agent(reply) => {
                if let Some(error) = &reply.error {
                    self.report(format!("Page tool failed: {error}"), cx);
                }
                self.mcp_media_reply(id, reply, window, cx);
            }
            MediaEvent::CopyImage { width, height, rgba } => {
                let written = clipboard::owner(window).and_then(|owner| clipboard::rich::copy_image(owner, *width, *height, rgba));
                match written {
                    Ok(()) => self.report("Picture copied to the clipboard.", cx),
                    Err(error) => self.report(format!("The clipboard rejected the picture: {error}"), cx),
                }
            }
            MediaEvent::Notice(text) => self.report(text, cx),
            MediaEvent::Error(text) => {
                self.report(text, cx);
                self.media_close_progress(id, false, window, cx);
            }
            MediaEvent::Focused => {
                let chrome = self.floating_chrome(window, cx).unwrap_or_else(|| self.chrome.clone());
                chrome.update(cx, ChromeView::dismiss_popup_for_native_input);
            }
            MediaEvent::MoveReady => self.media_close_ready(id, true, window, cx),
            MediaEvent::MoveFailed(text) => {
                self.report(format!("The page was not moved: {text}"), cx);
                self.media_close_ready(id, false, window, cx);
            }
        }
    }

    /// F10 (empty key) focuses the menu bar; Alt+letter opens the heading with that mnemonic.
    pub(super) fn media_menu(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        let opened = match key.chars().next() {
            None => {
                self.chrome.update(cx, |chrome, cx| chrome.focus_bar(Bar::Menus, window, cx));
                Ok(())
            }
            Some(letter) => self.chrome.update(cx, |chrome, cx| chrome.open_mnemonic(letter, window, cx)),
        };
        if let Err(error) = opened {
            self.report(format!("Cannot open the menu: {error}"), cx);
        }
    }
}

/// The parts of a new media tab besides its window.
#[derive(Debug)]
pub(super) struct Fresh {
    pub title: String,
    pub path: Option<PathBuf>,
    pub stamp: Option<media::Stamp>,
    pub state: State,
    pub protected: bool,
    pub reserved: Option<u64>,
    pub meta: crate::storage::TabMeta,
}
