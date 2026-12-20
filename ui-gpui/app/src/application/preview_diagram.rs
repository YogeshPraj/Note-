//! Renders Mermaid source to PNG for service callers in the retained preview page, out of sight and without touching any document.
use super::{Application, Host};
use crate::preview::{Binding, capture};
use gpui_kit::{Context, Window};
use notepp_core::textools::base64_decode;
use notepp_ui_gpui::contract::dialog::{Buttons, Icon, Message, Reply, Request as Dialog, Response};
use serde::Deserialize;
use std::{
    cell::RefCell,
    fmt,
    rc::Rc,
    time::{Duration, Instant},
};

const SOURCE_LIMIT: usize = 256 * 1024;
const PNG_LIMIT: usize = 16 * 1024 * 1024;
const START_TIMEOUT: Duration = Duration::from_secs(20);
const DRAW_TIMEOUT: Duration = Duration::from_secs(45);
const VALIDATE_TIMEOUT: Duration = Duration::from_secs(60);

/// Why a diagram could not be delivered. `Mermaid` carries the renderer's own message for the caller.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DiagramError {
    Busy,
    Empty,
    TooLarge,
    Declined,
    Changed,
    Unavailable(String),
    Mermaid(String),
    Invalid(String),
    TimedOut,
    Cancelled,
}

impl fmt::Display for DiagramError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Busy => f.write_str("Another preview export or diagram is running."),
            Self::Empty => f.write_str("There is no Mermaid source to draw."),
            Self::TooLarge => f.write_str("The Mermaid source is larger than 256 KiB."),
            Self::Declined => f.write_str("Drawing the protected document's diagram was declined."),
            Self::Changed => f.write_str("The document changed before the diagram was drawn."),
            Self::Unavailable(reason) | Self::Mermaid(reason) | Self::Invalid(reason) => f.write_str(reason),
            Self::TimedOut => f.write_str("The diagram did not finish drawing in time."),
            Self::Cancelled => f.write_str("The preview closed before the diagram was drawn."),
        }
    }
}

impl std::error::Error for DiagramError {}

/// One diagram request. `bound` pins the document revision the source came from; `protected` asks the user first.
#[derive(Debug)]
pub(crate) struct DiagramRequest {
    pub source: String,
    pub bound: Option<Binding>,
    pub protected: bool,
}

/// Receives the PNG bytes (validated signature and size) or the typed failure, exactly once.
pub(crate) type DiagramDone = Box<dyn FnOnce(&mut Application, Result<Vec<u8>, DiagramError>, &mut Context<Application>)>;

struct Pending {
    id: u64,
    bound: Option<Binding>,
    started: bool,
    validating: bool,
    deadline: Instant,
    source: String,
    done: DiagramDone,
}

#[derive(Default)]
pub(super) struct State {
    next: u64,
    pending: Option<Pending>,
}

#[derive(Deserialize)]
struct Wire {
    id: u64,
    error: Option<String>,
    result: Option<Image>,
}

#[derive(Deserialize)]
struct Image {
    image_png: String,
}

/// The picture must be a real PNG that the core image decoder reads in full, within its dimension limits and 16 MiB.
fn validate_png(bytes: Vec<u8>) -> Result<Vec<u8>, DiagramError> {
    if bytes.len() > PNG_LIMIT {
        return Err(DiagramError::Invalid("The diagram picture is larger than 16 MiB.".into()));
    }
    notepp_core::image::decode_export_png(&bytes).map_err(|error| DiagramError::Invalid(format!("The diagram picture is not a valid PNG: {error}")))?;
    Ok(bytes)
}

fn decode(reply: &str) -> Result<(u64, Result<Vec<u8>, DiagramError>), DiagramError> {
    let parsed: Wire = serde_json::from_str(reply).map_err(|error| DiagramError::Invalid(format!("The diagram reply is malformed: {error}")))?;
    let outcome = match (parsed.error, parsed.result) {
        (Some(error), _) => Err(DiagramError::Mermaid(error.chars().take(2048).collect())),
        (None, Some(image)) if image.image_png.len() <= PNG_LIMIT / 3 * 4 + 8 => match base64_decode(&image.image_png) {
            Ok(bytes) => validate_png(bytes),
            Err(error) => Err(DiagramError::Invalid(format!("The diagram picture is not valid base64: {error}"))),
        },
        (None, Some(_)) => Err(DiagramError::Invalid("The diagram picture is larger than 16 MiB.".into())),
        (None, None) => Err(DiagramError::Invalid("The diagram reply has neither a picture nor an error.".into())),
    };
    Ok((parsed.id, outcome))
}

impl State {
    pub(super) fn active(&self) -> bool {
        self.pending.is_some()
    }
}

impl Application {
    /// Draws `request.source` in the preview page and calls `done` once, with PNG bytes or a typed error.
    /// Nothing in any document, undo history or the preview pane changes. Needs no further call from the owner.
    pub(crate) fn preview_diagram(&mut self, request: DiagramRequest, window: &mut Window, cx: &mut Context<Self>, done: DiagramDone) {
        if let Err(error) = self.diagram_ready(&request) {
            return done(self, Err(error), cx);
        }
        if !request.protected {
            return self.begin_diagram(request, window, cx, done);
        }
        let slot = Rc::new(RefCell::new(Some((request, done))));
        let text = "This draws decrypted content from a protected document and hands the picture to another program. Continue?".to_owned();
        let message = Message { title: "Protected document".into(), text, icon: Icon::Warning, buttons: Buttons::YesNo { safe_no: true } };
        self.present(
            Dialog::Message(message),
            move |app, result, window, cx| {
                let Some((request, done)) = slot.borrow_mut().take() else { return };
                match result {
                    Ok(Response::Message(Reply::Yes)) => app.begin_diagram(request, window, cx, done),
                    Ok(_) => done(app, Err(DiagramError::Declined), cx),
                    Err(error) => done(app, Err(DiagramError::Unavailable(error.to_string())), cx),
                }
            },
            window,
            cx,
        );
    }

    fn diagram_ready(&self, request: &DiagramRequest) -> Result<(), DiagramError> {
        if request.source.trim().is_empty() {
            Err(DiagramError::Empty)
        } else if request.source.len() > SOURCE_LIMIT {
            Err(DiagramError::TooLarge)
        } else if self.preview.diagram.active() || self.preview.export.active() || self.closing.is_some() {
            Err(DiagramError::Busy)
        } else {
            Ok(())
        }
    }

    fn begin_diagram(&mut self, request: DiagramRequest, window: &mut Window, cx: &mut Context<Self>, done: DiagramDone) {
        let checked = self.diagram_ready(&request).and_then(|()| self.diagram_current(request.bound, cx));
        if let Err(error) = checked {
            return done(self, Err(error), cx);
        }
        if !self.preview.enabled {
            self.enable_print_preview(window, cx);
            if !self.preview.enabled {
                return done(self, Err(DiagramError::Unavailable("The preview could not be opened to draw the diagram.".into())), cx);
            }
        }
        self.preview.diagram.next = self.preview.diagram.next.wrapping_add(1);
        let id = self.preview.diagram.next;
        let (bound, source) = (request.bound, request.source);
        self.preview.diagram.pending = Some(Pending { id, bound, started: false, validating: false, deadline: Instant::now() + START_TIMEOUT, source, done });
        self.message = "Drawing the diagram...".into();
        self.sync(cx);
    }

    fn diagram_current(&self, bound: Option<Binding>, cx: &Context<Self>) -> Result<(), DiagramError> {
        match bound {
            Some(binding) if self.agent_revision(binding.document, cx) != Some(binding.revision) => Err(DiagramError::Changed),
            _ => Ok(()),
        }
    }

    /// Driven by the preview timer: starts the drawing once the page is ready and enforces the timeouts.
    pub(in crate::application) fn diagram_tick(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = &self.preview.diagram.pending else { return };
        if Instant::now() > pending.deadline {
            return self.finish_diagram(Err(DiagramError::TimedOut), cx);
        }
        if pending.started {
            return;
        }
        let Some(view) = self.preview.view.clone() else { return };
        let view = view.read(cx);
        if !view.ready() {
            return;
        }
        let started = capture::diagram(pending.id, &pending.source).map_err(std::io::Error::other).and_then(|script| view.eval(&script));
        match started {
            Ok(()) => {
                if let Some(pending) = &mut self.preview.diagram.pending {
                    pending.started = true;
                    pending.deadline = Instant::now() + DRAW_TIMEOUT;
                }
            }
            Err(error) => self.finish_diagram(Err(DiagramError::Unavailable(error.to_string())), cx),
        }
    }

    /// A reply from the page: matched by request id; replies for other ids are ignored.
    /// Decoding and the full PNG validation run on the background executor; the request stays pending until they finish.
    pub(in crate::application) fn preview_diagram_reply(&mut self, reply: &str, cx: &mut Context<Self>) {
        let Some(pending) = &mut self.preview.diagram.pending else { return };
        if !pending.started || pending.validating {
            return;
        }
        pending.validating = true;
        pending.deadline = Instant::now() + VALIDATE_TIMEOUT;
        let (id, reply) = (pending.id, reply.to_owned());
        cx.spawn(async move |this, cx| {
            let decoded = cx.background_executor().spawn(async move { decode(&reply) }).await;
            if let Err(error) = this.update(cx, |app, cx| app.diagram_validated(id, decoded, cx)) {
                eprintln!("Cannot deliver the diagram: {error}");
            }
        })
        .detach();
    }

    /// A late or foreign result (cancelled, timed out, other request) is dropped: `done` already ran or belongs to another request.
    fn diagram_validated(&mut self, id: u64, decoded: Result<(u64, Result<Vec<u8>, DiagramError>), DiagramError>, cx: &mut Context<Self>) {
        let Some(pending) = &self.preview.diagram.pending else { return };
        if pending.id != id {
            return;
        }
        let bound = pending.bound;
        let outcome = match decoded {
            Ok((reply_id, _)) if reply_id != id => Err(DiagramError::Invalid("The diagram reply belongs to another request.".into())),
            Ok((_, outcome)) => outcome,
            Err(error) => Err(error),
        };
        let outcome = outcome.and_then(|png| self.diagram_current(bound, cx).map(|()| png));
        self.finish_diagram(outcome, cx);
    }

    /// Fails a running diagram when the preview closes.
    pub(in crate::application) fn cancel_diagram(&mut self, cx: &mut Context<Self>) {
        if self.preview.diagram.pending.is_some() {
            self.finish_diagram(Err(DiagramError::Cancelled), cx);
        }
    }

    fn finish_diagram(&mut self, outcome: Result<Vec<u8>, DiagramError>, cx: &mut Context<Self>) {
        let Some(pending) = self.preview.diagram.pending.take() else { return };
        if self.preview.host == Host::Print && !self.preview.export.active() {
            self.disable_preview(cx);
        }
        self.message = "Diagram finished.".into();
        self.sync(cx);
        (pending.done)(self, outcome, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TINY_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

    #[test]
    fn png_validation_uses_the_decoder_and_the_size_bound() {
        let tiny = base64_decode(TINY_PNG).unwrap();
        assert_eq!(validate_png(tiny.clone()).unwrap(), tiny);
        assert!(matches!(validate_png(tiny[..8].to_vec()), Err(DiagramError::Invalid(_))));
        assert!(matches!(validate_png(tiny[..tiny.len() - 12].to_vec()), Err(DiagramError::Invalid(_))));
        let at_limit = validate_png(vec![0; PNG_LIMIT]).unwrap_err().to_string();
        let over_limit = validate_png(vec![0; PNG_LIMIT + 1]).unwrap_err().to_string();
        assert!(at_limit.contains("not a valid PNG") && over_limit.contains("larger than 16 MiB"));
    }

    #[test]
    fn replies_are_validated_png_or_the_renderers_own_error() {
        let (id, outcome) = decode(&format!(r#"{{"id":3,"result":{{"image_png":"{TINY_PNG}"}}}}"#)).unwrap();
        assert_eq!((id, outcome.is_ok()), (3, true));
        let (_, error) = decode(r#"{"id":3,"error":"Mermaid says: Parse error"}"#).unwrap();
        assert_eq!(error, Err(DiagramError::Mermaid("Mermaid says: Parse error".into())));
        let fake = notepp_core::textools::base64_encode(b"\x89PNG\r\n\x1a\n");
        assert!(matches!(decode(&format!(r#"{{"id":3,"result":{{"image_png":"{fake}"}}}}"#)).unwrap().1, Err(DiagramError::Invalid(_))));
        assert!(decode(r#"{"id":3}"#).unwrap().1.is_err() && decode("nope").is_err());
    }
}
