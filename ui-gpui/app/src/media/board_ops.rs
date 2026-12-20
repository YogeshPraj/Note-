//! Whiteboard-specific clipboard operations, built on the board's public messages (`wb-load`, `wb-agent` with `whiteboard_image`).
use super::{
    CopyPhase, Media, MediaEvent, board, clipboard,
    protocol::{self, AgentReply},
};
use gpui_kit::{AppContext as _, Context};
use notepp_core::textools;
use serde_json::{Value, json};

type WorkError = Box<dyn std::error::Error + Send + Sync>;

/// Reserved request id; replies with it are consumed here and never reach the application.
const COPY_ID: &str = "notepp-copy-picture";

impl Media {
    /// Place the clipboard picture on the board as an image element, as one undoable step.
    pub(super) fn paste_into_board(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let scene = self.state.content().to_owned();
        let revision = self.state.revision();
        let work = cx.background_spawn(async move { board::insert_picture(&scene, &clipboard::png(&bytes)?).map_err(WorkError::from) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            if let Err(error) = this.update(cx, |media, cx| media.board_pasted(result, revision, cx)) {
                eprintln!("Cannot deliver pasted board picture: {error}");
            }
        })
        .detach();
    }

    fn board_pasted(&mut self, result: Result<String, WorkError>, revision: u64, cx: &mut Context<Self>) {
        match result {
            Ok(_) if self.state.revision() != revision => {
                cx.emit(MediaEvent::Error("The whiteboard changed while the picture was prepared; paste again.".into()));
            }
            Ok(scene) => {
                self.state.report(scene.clone(), true);
                self.send(protocol::reload_board(&scene), cx);
                cx.emit(MediaEvent::Changed);
            }
            Err(error) => cx.emit(MediaEvent::Error(error.to_string())),
        }
        cx.notify();
    }

    pub(super) fn copy_board(&mut self, cx: &mut Context<Self>) {
        self.copy = CopyPhase::AwaitingBoard;
        let op = json!({"tool": "whiteboard_image", "args": {}});
        self.agent(&Value::from(COPY_ID), &op, cx);
    }

    /// True when the reply answered a board copy.
    pub(super) fn board_reply(&mut self, reply: &AgentReply, cx: &mut Context<Self>) -> bool {
        if reply.id != COPY_ID || !matches!(self.copy, CopyPhase::AwaitingBoard | CopyPhase::Abandoned) {
            return false;
        }
        if std::mem::replace(&mut self.copy, CopyPhase::Idle) == CopyPhase::Abandoned {
            return true;
        }
        let encoded = reply.result.as_ref().and_then(|result| result["image_png"].as_str()).map(str::to_owned);
        match (&reply.error, encoded) {
            (Some(error), _) => cx.emit(MediaEvent::Error(format!("Cannot copy the whiteboard: {error}"))),
            (None, None) => cx.emit(MediaEvent::Error("The whiteboard returned no picture.".into())),
            (None, Some(encoded)) => self.deliver_copy(encoded, cx),
        }
        true
    }

    fn deliver_copy(&mut self, encoded: String, cx: &mut Context<Self>) {
        self.decode_to_clipboard(
            move || {
                let png = textools::base64_decode(&encoded).map_err(|error| clipboard::ClipError::Unreadable(error.to_string()))?;
                clipboard::rgba(&png)
            },
            cx,
        );
    }
}
