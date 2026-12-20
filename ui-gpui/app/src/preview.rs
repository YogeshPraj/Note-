//! A native browser surface driven by immutable, document-bound preview snapshots.
use crate::platform::webview::{Event, Native};
use gpui_kit::{
    AppContext as _, Context, Entity, EventEmitter, InteractiveElement as _, IntoElement, ParentElement as _, Render, StatefulInteractiveElement as _,
    Styled as _, Window, canvas, component::ActiveTheme as _, div,
};
use notepp_ui_gpui::{GpuiContext, GpuiWindow};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    rc::Rc,
};

#[path = "preview/capture.rs"]
pub(crate) mod capture;
#[path = "platform/preview_export_pdf.rs"]
mod pdf;
#[path = "preview/reply.rs"]
pub(crate) mod reply;
#[path = "preview/work.rs"]
pub(crate) mod work;

const EXPORT_LIMIT: usize = 96 * 1024 * 1024 + 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Binding {
    pub document: u64,
    pub revision: u64,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Content {
    pub binding: Binding,
    pub kind: &'static str,
    pub payload: String,
    pub dark: bool,
}

#[derive(Debug)]
pub(crate) enum PreviewEvent {
    Message(Binding, String),
    Error(String),
    Ready(Binding),
    /// A reply from the retained exporter page; the owner validates its request id and binding.
    Export(Option<Binding>, String),
    /// Native PDF printing finished: request id and failure text, if any.
    Printed(u64, Option<String>),
    /// A diagram drawn by the page for a service caller; the owner matches its request id.
    Diagram(String),
}

#[derive(Debug, Deserialize)]
struct Envelope {
    binding: Option<Binding>,
    body: String,
}

impl Envelope {
    fn validate(&self, current: Option<Binding>, active: bool) -> io::Result<()> {
        if !active || current.is_none() || self.binding != current {
            return Err(io::Error::other("Stale or inactive preview message was rejected."));
        }
        Ok(())
    }
}

/// A finished native PDF print: the request id and the failure, if any.
type PrintedCallback = Rc<dyn Fn((u64, Option<String>))>;

pub(crate) struct Preview {
    native: Option<Native>,
    profile: PathBuf,
    remote_images: bool,
    receive: Option<Rc<dyn Fn(Event)>>,
    printed: Option<PrintedCallback>,
    content: Option<Content>,
    phase: Phase,
    active: bool,
    libraries: HashSet<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Pending,
    Loaded,
    Failed,
}

impl std::fmt::Debug for Preview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Preview").field("content", &self.content).field("phase", &self.phase).finish_non_exhaustive()
    }
}

impl EventEmitter<PreviewEvent> for Preview {}

impl Preview {
    pub(crate) fn mount(owner: &GpuiWindow, profile: PathBuf, remote_images: bool, window: &mut Window, cx: &mut gpui_kit::App) -> io::Result<Entity<Self>> {
        let view = cx.new(|_| Self {
            native: None,
            profile,
            remote_images,
            receive: None,
            printed: None,
            content: None,
            phase: Phase::Pending,
            active: false,
            libraries: HashSet::new(),
        });
        let target = view.downgrade();
        let callback = owner
            .callback(
                &GpuiContext { window, app: cx },
                move |event, context| {
                    target.update(context.app, |view: &mut Self, cx| view.event(event, cx)).map_err(|_| notepp_ui_gpui::contract::error::UiError::Detached)
                },
                Rc::new(|error| eprintln!("Cannot deliver native preview event: {error}")),
            )
            .map_err(io::Error::other)?;
        let target = view.downgrade();
        let printed = owner
            .callback(
                &GpuiContext { window, app: cx },
                move |(id, error): (u64, Option<String>), context| {
                    target
                        .update(context.app, |_: &mut Self, cx| cx.emit(PreviewEvent::Printed(id, error)))
                        .map_err(|_| notepp_ui_gpui::contract::error::UiError::Detached)
                },
                Rc::new(|error| eprintln!("Cannot deliver native PDF completion: {error}")),
            )
            .map_err(io::Error::other)?;
        view.update(cx, |view, _| {
            view.receive = Some(callback);
            view.printed = Some(printed);
        });
        Ok(view)
    }

    pub(crate) fn set_content(&mut self, content: Content, cx: &mut Context<Self>) {
        self.content = Some(content);
        if self.phase == Phase::Loaded
            && let Err(error) = self.send_content()
        {
            cx.emit(PreviewEvent::Error(error.to_string()));
        }
        cx.notify();
    }

    pub(crate) fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        if self.active != active {
            self.active = active;
            if let Some(native) = &self.native
                && let Err(error) = native.visible(active && self.phase == Phase::Loaded)
            {
                cx.emit(PreviewEvent::Error(error.to_string()));
            }
            cx.notify();
        }
    }

    pub(crate) fn shows(&self, binding: Binding) -> bool {
        self.content.as_ref().is_some_and(|content| content.binding == binding)
    }

    pub(crate) fn eval(&self, script: &str) -> io::Result<()> {
        self.native.as_ref().ok_or_else(|| io::Error::other("Preview browser is not initialized."))?.eval(script)
    }

    /// Take the keyboard back from the preview's browser (see [`crate::platform::webview::Native::release_focus`]).
    pub(crate) fn release_focus(&self) -> io::Result<()> {
        self.native.as_ref().map_or(Ok(()), crate::platform::webview::Native::release_focus)
    }

    /// True once the page has loaded, so exporter scripts can run.
    pub(crate) fn ready(&self) -> bool {
        self.native.is_some() && self.phase == Phase::Loaded
    }

    pub(crate) fn binding(&self) -> Option<Binding> {
        self.content.as_ref().map(|content| content.binding)
    }

    /// # Errors
    /// The browser is not ready or the script cannot be delivered.
    pub(crate) fn capture(&self, request: &capture::Request<'_>) -> io::Result<()> {
        self.eval(&capture::capture(request).map_err(io::Error::other)?)
    }

    /// # Errors
    /// The browser is not ready or the script cannot be delivered.
    pub(crate) fn finish_pdf(&self, id: u64) -> io::Result<()> {
        self.eval(&capture::finish_pdf(id))
    }

    /// # Errors
    /// The browser is not ready or the script cannot be delivered.
    pub(crate) fn cancel_export(&self, id: u64) -> io::Result<()> {
        self.eval(&capture::cancel(id))
    }

    /// Opens the system print dialog for the page's current print surface (wry's approved print).
    ///
    /// # Errors
    /// The browser is not ready or the runtime refuses to print.
    pub(crate) fn print_dialog(&self) -> io::Result<()> {
        let native = self.native.as_ref().ok_or_else(|| io::Error::other("Preview browser is not initialized."))?;
        native.view().print().map_err(|error| io::Error::other(format!("Cannot open the print dialog: {error}")))
    }

    /// Prints the prepared export surface to `output`; completion arrives as `PreviewEvent::Printed`.
    ///
    /// # Errors
    /// The browser is not ready or the runtime cannot start native printing.
    pub(crate) fn print_pdf(&self, id: u64, output: &Path) -> io::Result<()> {
        let native = self.native.as_ref().ok_or_else(|| io::Error::other("Preview browser is not initialized."))?;
        let printed = self.printed.clone().ok_or_else(|| io::Error::other("Preview PDF callback was not installed."))?;
        pdf::print(native.view(), output, Box::new(move |result| printed((id, result.err().map(|error| error.to_string())))))
    }

    fn send_content(&self) -> io::Result<()> {
        let (Some(_), Some(content)) = (&self.native, &self.content) else { return Ok(()) };
        let data = serde_json::to_string(content).map_err(io::Error::other)?;
        self.eval(&format!("(()=>{{const c={data};window.noteppBinding=c.binding;window.np.setTheme(c.dark);window.np.render(c.kind,c.payload);}})();"))
    }

    fn event(&mut self, event: Event, cx: &mut Context<Self>) {
        let result = match event {
            Event::Loaded => {
                self.phase = Phase::Loaded;
                if let Some(content) = &self.content {
                    cx.emit(PreviewEvent::Ready(content.binding));
                }
                self.send_content().and_then(|()| self.native.as_ref().map_or(Ok(()), |native| native.visible(self.active)))
            }
            Event::Message(message) => self.message(&message, cx),
            Event::Error(error) => Err(io::Error::other(error)),
        };
        if let Err(error) = result {
            cx.emit(PreviewEvent::Error(error.to_string()));
        }
        cx.notify();
    }

    fn message(&mut self, message: &str, cx: &mut Context<Self>) -> io::Result<()> {
        if message.len() > EXPORT_LIMIT {
            return Err(io::Error::other("Preview message exceeds the export limit."));
        }
        let envelope: Envelope = serde_json::from_str(message).map_err(io::Error::other)?;
        if let Some(reply) = envelope.body.strip_prefix("preview-export:") {
            cx.emit(PreviewEvent::Export(envelope.binding, reply.to_owned()));
            return Ok(());
        }
        if let Some(reply) = envelope.body.strip_prefix("agent-done:") {
            cx.emit(PreviewEvent::Diagram(reply.to_owned()));
            return Ok(());
        }
        if message.len() > 48 * 1024 * 1024 + 4096 {
            return Err(io::Error::other("Preview message exceeds the document limit."));
        }
        if envelope.body.len() > 8 * 1024 * 1024 {
            return Err(io::Error::other("Preview content exceeds the 8 MiB document limit."));
        }
        let current = self.content.as_ref().map(|content| content.binding);
        envelope.validate(current, self.active)?;
        if let Some(error) = envelope.body.strip_prefix("error:") {
            return Err(io::Error::other(format!("Preview page: {}", error.chars().take(512).collect::<String>())));
        }
        if let Some(error) = envelope.body.strip_prefix("library-error:") {
            let (name, detail) = error.split_once(':').ok_or_else(|| io::Error::other("Invalid preview library failure."))?;
            self.libraries.remove(name);
            return Err(io::Error::other(format!("Preview library: {}", detail.chars().take(512).collect::<String>())));
        }
        if envelope.body.starts_with("need-") {
            return self.load_library(&envelope.body);
        }
        if let Some(binding) = envelope.binding {
            cx.emit(PreviewEvent::Message(binding, envelope.body));
        }
        Ok(())
    }

    fn load_library(&mut self, request: &str) -> io::Result<()> {
        let (name, callback) = match request {
            "need-mermaid" => ("mermaid", "mermaidLoaded"),
            "need-highlight" => ("highlight", "highlightLoaded"),
            "need-katex" => ("katex", "katexLoaded"),
            "need-jsoneditor" => ("jsoneditor", "jsonLoaded"),
            _ => return Err(io::Error::other(format!("Unsupported preview library: {request}"))),
        };
        if self.libraries.contains(name) {
            return Ok(());
        }
        let Some(native) = &self.native else { return Err(io::Error::other("Preview browser is not initialized.")) };
        let extra = if name == "jsoneditor" {
            "const css=document.createElement('link');css.rel='stylesheet';css.href=new URL('/jsoneditor.min.css',location.href);css.onerror=()=>fail('Cannot load JSON editor styles');document.head.appendChild(css);"
        } else {
            ""
        };
        let script = format!(
            "(()=>{{const fail=(detail)=>window.noteppPost('library-error:{name}:'+detail);{extra}const load=(name,done)=>{{const s=document.createElement('script');s.src=new URL('/'+name+'.min.js',location.href);s.onload=done;s.onerror=()=>fail('Cannot load '+name);document.head.appendChild(s);}};{} }})();",
            if name == "jsoneditor" {
                format!("load('json5',()=>load('{name}',()=>window.np.{callback}()));")
            } else {
                format!("load('{name}',()=>window.np.{callback}());")
            }
        );
        native.eval(&script)?;
        self.libraries.insert(name);
        Ok(())
    }
}

impl Render for Preview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let target = cx.entity();
        div()
            .id("native-preview")
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .children((self.phase == Phase::Failed).then(|| {
                div()
                    .id("native-preview-error")
                    .role(gpui_kit::Role::Alert)
                    .p_4()
                    .text_color(cx.theme().danger)
                    .child("Preview unavailable. Close and reopen Live Preview to retry.")
            }))
            .child(
                canvas(
                    move |bounds, window, cx| {
                        target.update(cx, |view, cx| {
                            if view.native.is_none() && view.phase != Phase::Failed {
                                let result = view
                                    .receive
                                    .clone()
                                    .ok_or_else(|| io::Error::other("Preview callback was not installed."))
                                    .and_then(|receive| Native::new(window, &view.profile, cx.background_executor().clone(), view.remote_images, receive));
                                match result {
                                    Ok(native) => view.native = Some(native),
                                    Err(error) => {
                                        view.phase = Phase::Failed;
                                        cx.emit(PreviewEvent::Error(format!("Cannot initialize native preview: {error}")));
                                        cx.notify();
                                    }
                                }
                            }
                            if let Some(native) = &view.native
                                && let Err(error) = native.bounds(bounds)
                            {
                                cx.emit(PreviewEvent::Error(error.to_string()));
                            }
                        });
                    },
                    |_, (), _, _| {},
                )
                .flex_1()
                .min_h_0(),
            )
    }
}

pub(crate) fn render_content(binding: Binding, path: Option<&std::path::Path>, text: &str, dark: bool) -> io::Result<Content> {
    let extension = path.and_then(|path| path.extension()).and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase);
    let (kind, payload) = match extension.as_deref() {
        Some("json") => ("json", text.to_owned()),
        Some("html" | "htm") => ("html", text.to_owned()),
        Some("mmd" | "mermaid") => ("mermaid", text.to_owned()),
        Some("md" | "markdown") if notepp_core::preview::is_bare_mermaid(text) => ("mermaid", text.to_owned()),
        Some("md" | "markdown") | None => ("markdown", notepp_core::preview::markdown_to_html_in(text, path.and_then(std::path::Path::parent))),
        _ => return Err(io::Error::new(io::ErrorKind::Unsupported, "Preview supports Markdown, HTML, Mermaid and JSON documents.")),
    };
    Ok(Content { binding, kind, payload, dark })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renderer_retains_binding_and_uses_existing_safe_markdown_engine() {
        let binding = Binding { document: 9, revision: 7 };
        let rendered = render_content(binding, None, "# Title\n<script>alert(1)</script>", true).unwrap();
        assert_eq!(rendered.binding, binding);
        assert!(rendered.payload.contains("&lt;script&gt;"));
        assert!(!rendered.payload.contains("<script>"));
        assert_eq!(render_content(binding, Some(std::path::Path::new("a.json")), "{\"x\":1}", false).unwrap().kind, "json");
        assert!(render_content(binding, Some(std::path::Path::new("a.png")), "", false).is_err());
    }

    #[test]
    fn native_envelopes_require_the_current_active_document_and_revision() {
        let binding = Binding { document: 1, revision: 7 };
        let envelope = Envelope { binding: Some(binding), body: "json:{\"x\":1}".into() };
        assert!(envelope.validate(Some(binding), true).is_ok());
        assert!(envelope.validate(Some(binding), false).is_err());
        assert!(envelope.validate(None, true).is_err());
        assert!(envelope.validate(Some(Binding { document: 2, ..binding }), true).is_err());
        assert!(envelope.validate(Some(Binding { revision: 8, ..binding }), true).is_err());
        assert!(Envelope { binding: None, body: "close".into() }.validate(Some(binding), true).is_err());
    }
}
