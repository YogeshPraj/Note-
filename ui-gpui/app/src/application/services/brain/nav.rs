//! Opening a note and landing on the right line, and the keys that guard an encrypted Brain.
use crate::application::{
    Application, Page,
    services::{
        brain::explain,
        error::{ServiceError, ServiceResult},
    },
};
use gpui_kit::{Context, Window};
use notepp_core::{brain::store::Store, crypto::Dek, error::Error as CoreError};
use std::{path::PathBuf, time::Duration};

const STEP: Duration = Duration::from_millis(100);
const ATTEMPTS: u32 = 50;

/// Where the caret lands in an opened note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Spot {
    /// A 1-based line.
    Line(usize),
    /// The last line.
    End,
}

impl Application {
    /// Open `path` (a file job when it is not open yet) and move to `spot` as soon as the tab exists.
    pub(super) fn open_at(&mut self, path: PathBuf, spot: Spot, window: &mut Window, cx: &mut Context<Self>) {
        self.open_paths(vec![path.clone()], window, cx);
        if self.goto_spot(&path, spot, window, cx) {
            return;
        }
        cx.spawn_in(window, async move |entity, cx| {
            for _ in 0..ATTEMPTS {
                cx.background_executor().timer(STEP).await;
                let done = cx.update(|window, cx| entity.update(cx, |app, cx| app.goto_spot(&path, spot, window, cx))).and_then(std::convert::identity);
                if done.unwrap_or(true) {
                    break;
                }
            }
        })
        .detach();
    }

    fn goto_spot(&mut self, path: &PathBuf, spot: Spot, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let editor = self.pages.iter().find_map(|page| match page {
            Page::Document(doc) if doc.path.as_ref() == Some(path) => Some(doc.editor.clone()),
            _ => None,
        });
        let Some(editor) = editor else { return false };
        editor.update(cx, |editor, cx| {
            let line = match spot {
                Spot::Line(line) => line,
                Spot::End => editor.model.line_count(),
            };
            editor.goto_line(line, None, window, cx).ok();
        });
        true
    }

    /// The key to read notes with: whatever is unlocked (a plain note reads without it).
    pub(in crate::application::services) fn brain_read_key(&self) -> Option<Dek> {
        self.documents.keys.dek().cloned()
    }

    /// The key to write notes with: none when the Brain is plain.
    ///
    /// # Errors
    /// `Locked` when the notes must be encrypted and encryption is locked, so nothing is ever written in the clear.
    pub(in crate::application::services) fn brain_write_key(&self) -> Result<Option<Dek>, CoreError> {
        if !self.settings.brain_encrypt {
            return Ok(None);
        }
        self.documents.keys.dek().cloned().map(Some).ok_or(CoreError::Locked)
    }

    /// Encrypt (or decrypt) every note, then remember the choice.
    ///
    /// # Errors
    /// `Unavailable` while encryption is locked: the key is needed to turn it on and to read encrypted notes.
    pub(in crate::application) fn brain_encrypt_set(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) -> ServiceResult<()> {
        let read = self.brain_read_key();
        let target = if on {
            Some(read.clone().ok_or(ServiceError::Unavailable("Unlock encryption first (Settings > Security), then turn Quick Notes encryption on again."))?)
        } else {
            None
        };
        let store = Store::new(notepp_core::brain::root(&self.profile));
        self.report(if on { "Encrypting Quick Notes..." } else { "Decrypting Quick Notes..." }, cx);
        self.spawn_job(
            move || store.convert(read.as_ref(), target.as_ref(), &mut |_, _| true),
            move |app, result, window, cx| match result {
                Ok(count) => {
                    app.settings.brain_encrypt = on;
                    app.save_preferences(cx);
                    let root = notepp_core::brain::root(&app.profile);
                    for note in Store::new(root).list() {
                        app.refresh_documents_for(&note.path, window, cx);
                    }
                    app.report(format!("Quick Notes are {} ({count} note(s) checked)", if on { "encrypted" } else { "plain again" }), cx);
                }
                Err(error) => app.report(explain(&error), cx),
            },
            window,
            cx,
        );
        Ok(())
    }
}
