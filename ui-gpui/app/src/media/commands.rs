//! Media tab operations: history, clipboard, page flush, worker saves and agent requests.
use super::{
    CopyPhase, Media, MediaEvent, Purpose, clipboard,
    io::{self, MediaError, Saved},
    protocol,
    state::{Kind, Snapshot},
};
use gpui_kit::{AppContext as _, Context};
use notepp_core::crypto::Dek;
use std::{
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

const FLUSH_TIMEOUT: Duration = Duration::from_secs(5);

impl Media {
    /// Undo and redo: the picture editor's own buttons, or the board's bounded authoritative scene history restored with `wb-load`.
    pub(crate) fn history(&mut self, redo: bool, cx: &mut Context<Self>) {
        if let Some(script) = protocol::history(self.kind(), redo) {
            self.send(vec![script], cx);
            return;
        }
        match self.state.step(redo) {
            Some(scene) => {
                self.send(protocol::reload_board(&scene), cx);
                cx.emit(MediaEvent::Changed);
                cx.notify();
            }
            None => cx.emit(MediaEvent::Notice(if redo { "Nothing to redo." } else { "Nothing to undo." }.into())),
        }
    }

    /// Send a page-tool request (`{tool, args}` for the whiteboard, an op object for the image editor). The reply arrives as `MediaEvent::Agent`.
    pub(crate) fn agent(&mut self, id: &serde_json::Value, op: &serde_json::Value, cx: &mut Context<Self>) {
        self.send(vec![protocol::agent(self.kind(), id, op)], cx);
    }

    /// Insert the clipboard picture: an editable overlay in a picture tab, an image element in a whiteboard. Decoding happens on a worker.
    pub(crate) fn paste(&mut self, cx: &mut Context<Self>) {
        let Some(bytes) = cx.read_from_clipboard().and_then(|item| clipboard::picture_bytes(&item)) else {
            cx.emit(MediaEvent::Error(clipboard::ClipError::NoPicture.to_string()));
            return;
        };
        if self.kind() == Kind::Whiteboard {
            self.paste_into_board(bytes, cx);
            return;
        }
        let work = cx.background_spawn(async move { clipboard::overlay(&bytes) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            if let Err(error) = this.update(cx, |media, cx| match result {
                Ok(overlay) => media.send(protocol::pixels(overlay.width, overlay.height, &overlay.rgba_b64), cx),
                Err(error) => cx.emit(MediaEvent::Error(error.to_string())),
            }) {
                eprintln!("Cannot deliver pasted picture: {error}");
            }
        })
        .detach();
    }

    /// Copy the whole picture (after the page reports pending edits), or render the board through its `whiteboard_image` tool.
    pub(crate) fn copy(&mut self, cx: &mut Context<Self>) {
        if self.kind() == Kind::Image {
            self.begin_flush(Purpose::Copy, cx);
        } else {
            self.copy_board(cx);
        }
    }

    /// Write the tab to `path` once the page has flushed. `adopt` makes the path the tab's file (Save, Save As); otherwise it is a copy.
    /// `key` is the unlocked encryption key (or none); a protected tab refuses to write without it.
    pub(crate) fn save_to(&mut self, path: PathBuf, adopt: bool, key: Option<Dek>, cx: &mut Context<Self>) {
        self.key = key;
        self.begin_flush(Purpose::Write { path, adopt }, cx);
    }

    pub(super) fn begin_flush(&mut self, purpose: Purpose, cx: &mut Context<Self>) {
        if self.busy() {
            Self::refuse(&purpose, "Another save or copy is still running.", cx);
            return;
        }
        if self.host.binding().is_none() {
            self.run(purpose, cx);
            return;
        }
        self.flush = Some(purpose);
        self.flush_token += 1;
        let token = self.flush_token;
        self.send(vec![protocol::flush(self.kind())], cx);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FLUSH_TIMEOUT).await;
            if let Err(error) = this.update(cx, |media, cx| media.flush_timeout(token, cx)) {
                eprintln!("Cannot deliver flush timeout: {error}");
            }
        })
        .detach();
    }

    /// A move that cannot proceed reports `MoveFailed` and leaves the old host untouched; everything else is an ordinary error.
    fn refuse(purpose: &Purpose, text: &str, cx: &mut Context<Self>) {
        cx.emit(if matches!(purpose, Purpose::Move) { MediaEvent::MoveFailed(text.into()) } else { MediaEvent::Error(text.into()) });
    }

    fn flush_timeout(&mut self, token: u64, cx: &mut Context<Self>) {
        if self.flush_token == token
            && let Some(purpose) = self.flush.take()
        {
            Self::refuse(&purpose, "The page did not report its latest edits; nothing was written or moved.", cx);
        }
    }

    pub(super) fn flushed(&mut self, cx: &mut Context<Self>) {
        if let Some(purpose) = self.flush.take() {
            self.run(purpose, cx);
        }
    }

    fn run(&mut self, purpose: Purpose, cx: &mut Context<Self>) {
        match purpose {
            Purpose::Write { path, adopt } => self.write(path, adopt, cx),
            Purpose::Copy => self.write_clipboard(cx),
            Purpose::Move => {
                self.move_ready = true;
                cx.emit(MediaEvent::MoveReady);
            }
        }
    }

    fn write_clipboard(&mut self, cx: &mut Context<Self>) {
        let bytes = self.state.picture_bytes();
        self.decode_to_clipboard(move || clipboard::rgba(&bytes), cx);
    }

    /// Cooperatively cancel pending file work. A write still staging leaves its destination untouched; one already committed stays and is adopted
    /// by its result. Pending flushes and copies end with a terminal Error so close/progress waiters are released.
    pub(crate) fn cancel_work(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.saving {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        if matches!(self.flush, Some(Purpose::Write { .. } | Purpose::Copy)) {
            self.flush = None;
            cx.emit(MediaEvent::Error("Cancelled; nothing was written.".into()));
        }
        if matches!(self.copy, CopyPhase::AwaitingBoard | CopyPhase::Decoding) {
            self.clip_token += 1;
            self.copy = if self.copy == CopyPhase::AwaitingBoard { CopyPhase::Abandoned } else { CopyPhase::Idle };
            cx.emit(MediaEvent::Error("Copy cancelled.".into()));
        }
        cx.notify();
    }

    /// Decode on a worker and deliver to the clipboard unless cancelled meanwhile.
    pub(super) fn decode_to_clipboard(
        &mut self,
        work: impl FnOnce() -> Result<(u32, u32, Vec<u8>), clipboard::ClipError> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        self.copy = CopyPhase::Decoding;
        let token = self.clip_token;
        let work = cx.background_spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            if let Err(error) = this.update(cx, |media, cx| {
                if media.clip_token != token {
                    return;
                }
                media.copy = CopyPhase::Idle;
                match result {
                    Ok((width, height, rgba)) => cx.emit(MediaEvent::CopyImage { width, height, rgba }),
                    Err(error) => cx.emit(MediaEvent::Error(error.to_string())),
                }
            }) {
                eprintln!("Cannot deliver copied picture: {error}");
            }
        })
        .detach();
    }

    fn write(&mut self, path: PathBuf, adopt: bool, cx: &mut Context<Self>) {
        let protected = self.meta.protected;
        let key = if protected { self.key.clone() } else { None };
        if protected && key.is_none() {
            cx.emit(MediaEvent::Error(MediaError::Locked.to_string()));
            return;
        }
        let snapshot = self.state.snapshot();
        let expected = if adopt && self.path.as_deref() == Some(path.as_path()) { self.stamp } else { None };
        let cancel = Arc::new(AtomicBool::new(false));
        self.saving = Some(cancel.clone());
        let (kind, content) = (snapshot.kind, snapshot.content.clone());
        let work = cx.background_spawn(async move { io::save(&path, kind, content, expected, key, &cancel) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            if let Err(error) = this.update(cx, |media, cx| media.written(result, &snapshot, adopt, cx)) {
                eprintln!("Cannot deliver save result: {error}");
            }
        })
        .detach();
        cx.notify();
    }

    fn written(&mut self, result: Result<Saved, MediaError>, snapshot: &Snapshot, adopt: bool, cx: &mut Context<Self>) {
        self.saving = None;
        match result {
            Ok(saved) if adopt => {
                self.state.committed(snapshot);
                self.title = saved.path.file_name().map_or_else(|| self.title.clone(), |name| name.to_string_lossy().into_owned());
                self.stamp = saved.stamp;
                self.path = Some(saved.path.clone());
                cx.emit(MediaEvent::Saved(saved.path));
            }
            Ok(saved) => cx.emit(MediaEvent::Notice(format!("Saved a copy to {}.", saved.path.display()))),
            Err(MediaError::Cancelled) => cx.emit(MediaEvent::Error("Save cancelled; the file was not changed.".into())),
            Err(error) => cx.emit(MediaEvent::Error(error.to_string())),
        }
        cx.notify();
    }
}
