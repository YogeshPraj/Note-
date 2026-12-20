//! Saving, protection, recovery and restore of media tabs.
use super::{Application, Fresh};
use crate::media::{Kind, Media, MediaError, Recovery};
use gpui_kit::{Context, Entity, Window};
use notepp_core::image;
use notepp_ui_gpui::contract::dialog::{FileFilter, FileRequest, Request, Response};
use std::path::Path;

impl Application {
    pub(in crate::application) fn save_media(&mut self, media: &Entity<Media>, window: &mut Window, cx: &mut Context<Self>) {
        let key = self.documents.keys.dek().cloned();
        match media.read(cx).path().map(Path::to_path_buf) {
            Some(path) => media.update(cx, |media, cx| media.save_to(path, true, key, cx)),
            None => self.save_media_as(media, true, window, cx),
        }
    }

    pub(in crate::application) fn save_media_as(&mut self, media: &Entity<Media>, adopt: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (kind, title) = (media.read(cx).kind(), media.read(cx).title().to_owned());
        let (label, patterns, extension): (&str, Vec<String>, &str) = match kind {
            Kind::Image => ("Pictures", image::SAVE_EXTENSIONS.iter().map(|e| format!("*.{e}")).collect(), "png"),
            Kind::Whiteboard => ("Whiteboards", vec!["*.excalidraw".into(), "*.whiteboard".into(), "*.json".into()], "excalidraw"),
        };
        let patterns: Vec<&str> = patterns.iter().map(String::as_str).collect();
        let mut request = FileRequest::new(if adopt { "Save As" } else { "Save a Copy" }, vec![FileFilter::new(label, &patterns)]);
        request.directory = media.read(cx).path().and_then(Path::parent).map(Path::to_path_buf);
        request.name = if Path::new(&title).extension().is_some() { title } else { format!("{title}.{extension}") };
        let media = media.clone();
        self.present(
            Request::Save(request),
            move |app, result, window, cx| match result {
                Ok(Response::Saved(Some(selection))) => {
                    let path = if selection.path.extension().is_some() { selection.path } else { selection.path.with_extension(extension) };
                    let key = app.documents.keys.dek().cloned();
                    media.update(cx, |media, cx| media.save_to(path, adopt, key, cx));
                }
                Ok(Response::Saved(None)) => {
                    // A cancelled dialog must not leave a pending close waiting on this tab.
                    let id = media.read(cx).id();
                    app.media_close_progress(id, false, window, cx);
                }
                other => app.report(format!("Cannot choose a destination: {other:?}"), cx),
            },
            window,
            cx,
        );
    }

    /// Choose whether the active picture or whiteboard is saved encrypted. Encrypting needs an unlocked profile, like documents.
    pub(in crate::application) fn set_media_protected(&mut self, protected: bool, cx: &mut Context<Self>) {
        let Some(media) = self.active_media() else { return };
        if protected && !self.documents.keys.unlocked() {
            self.report("Set up or unlock encryption first.", cx);
            return;
        }
        media.update(cx, |media, cx| media.set_protected(protected, cx));
        self.report(if protected { "The next save encrypts this tab." } else { "The next save writes this tab unencrypted." }, cx);
    }

    /// Recovery payloads for every open media tab, closing-dirty ones included. Protected payloads are sealed here, so a locked key is an error, never plain text.
    ///
    /// # Errors
    /// A protected tab that cannot be sealed.
    pub(in crate::application) fn media_recoveries(&self, cx: &Context<Self>) -> Result<Vec<(u64, Recovery)>, MediaError> {
        let key = self.documents.keys.dek();
        self.media_pages()
            .iter()
            .map(|media| {
                let media = media.read(cx);
                let mut recovery = media.recovery();
                recovery.seal(key)?;
                Ok((media.id(), recovery))
            })
            .collect()
    }

    /// The `new_picture` page tool: validates the size now, reserves the new tab's id and returns it. The tab appears once the picture is
    /// encoded on a worker; a later failure is reported against the id through `mcp_picture_failed`.
    ///
    /// # Errors
    /// A zero or oversized (over 16 megapixel) picture, or no tab identities left.
    pub(in crate::application) fn new_picture(
        &mut self,
        width: u32,
        height: u32,
        rgb: [u8; 3],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<u64, crate::media::ClipError> {
        let bytes = crate::media::blank_bmp(width, height, rgb)?;
        let id = self.next_id.checked_add(1).ok_or_else(|| crate::media::ClipError::Unreadable("no more tab identities".into()))?;
        self.next_id = id;
        Self::open_picture_with(bytes, Some(id), window, cx);
        Ok(id)
    }

    /// Reopen a recovered tab. `recovery` is only borrowed, so a failed restore leaves the sealed/unsaved payload with the caller.
    ///
    /// # Errors
    /// An invalid payload, a sealed payload while locked or with the wrong key, or a native host that cannot be created.
    pub(in crate::application) fn restore_media(&mut self, recovery: &Recovery, window: &mut Window, cx: &mut Context<Self>) -> Result<(), MediaError> {
        let mut staged = recovery.clone();
        if staged.sealed.is_some() {
            staged.unseal(self.documents.keys.dek().ok_or(MediaError::Locked)?)?;
        }
        staged.validate()?;
        let (title, path, protected, meta) = (staged.title.clone(), staged.path.clone(), staged.protected, staged.meta.clone());
        let fresh = Fresh { title, path, stamp: None, state: staged.into_state(), protected, reserved: None, meta };
        self.try_add_media(fresh, window, cx).map_err(MediaError::Io)
    }
}
