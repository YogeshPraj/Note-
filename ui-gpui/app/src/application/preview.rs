use super::{Application, Page};
use crate::preview::{Binding, Preview, PreviewEvent};
use gpui_kit::{AppContext as _, Context, Entity, Subscription, Task, Window};
use std::{io, time::Duration};

#[path = "preview_diagram.rs"]
pub(crate) mod diagram;
#[path = "preview_export.rs"]
mod export;

/// Command IDs handled by `preview_export_command`.
pub(super) use export::COMMANDS as EXPORT_COMMANDS;
/// Command IDs handled by `print_command`.
pub(super) use export::PRINT_COMMANDS;

/// Why the preview is mounted: to show the document, or only to host a print.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Host {
    #[default]
    Document,
    Print,
}

#[allow(clippy::struct_excessive_bools, reason = "independent switches of one pane: content changed, shown, covered, maximized")]
#[derive(Default)]
pub(super) struct State {
    export: export::State,
    diagram: diagram::State,
    pub view: Option<Entity<Preview>>,
    task: Option<Task<()>>,
    subscription: Option<Subscription>,
    pub changed: bool,
    pub enabled: bool,
    pub host: Host,
    pub overlay: bool,
    /// The preview fills the document's area; the editor is hidden until it is restored.
    pub maximized: bool,
    pub dialogs: usize,
}

impl Application {
    pub(super) fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.preview.enabled && self.preview.host == Host::Print && self.preview.diagram.active() {
            // The user opens the preview while a hidden host is still drawing: keep the host and let the pending diagram finish.
            self.preview.host = Host::Document;
            self.preview.changed = true;
            self.sync(cx);
            return;
        }
        if self.preview.enabled {
            self.disable_preview(cx);
            return;
        }
        self.enable_preview(window, cx);
    }

    /// Closes the preview, including one mounted only to print.
    pub(super) fn disable_preview(&mut self, cx: &mut Context<Self>) {
        self.preview.host = Host::Document;
        if self.preview.enabled {
            self.cancel_diagram(cx);
            self.abort_preview_export(cx);
            self.preview.enabled = false;
            self.preview.maximized = false;
            self.preview.task = None;
            self.preview.subscription = None;
            self.preview.view = None;
            for page in &self.pages {
                if let Page::Document(doc) = page {
                    doc.editor.update(cx, |editor, cx| editor.set_preview(None, false, cx));
                }
            }
            self.sync(cx);
        }
    }

    /// Mounts the preview only as a print host: no document content is rendered and no render error is reported.
    pub(super) fn enable_print_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.enable_preview(window, cx);
        if self.preview.enabled {
            self.preview.host = Host::Print;
        }
    }

    fn enable_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.clone() else {
            self.report("The preview has no native window owner.", cx);
            return;
        };
        match Preview::mount(&owner, self.session_dir.clone(), self.settings.preview_remote_images, window, cx) {
            Ok(view) => {
                self.preview.subscription = Some(cx.subscribe_in(&view, window, |app, _, event, window, cx| match event {
                    PreviewEvent::Error(error) => app.report(error, cx),
                    PreviewEvent::Message(binding, message) => app.preview_message(*binding, message, window, cx),
                    PreviewEvent::Export(binding, reply) => app.preview_export_reply(*binding, reply, window, cx),
                    PreviewEvent::Printed(id, error) => app.preview_export_printed(*id, error.clone(), cx),
                    PreviewEvent::Diagram(reply) => app.preview_diagram_reply(reply, cx),
                    PreviewEvent::Ready(binding) => {
                        if app.matches_preview(*binding, cx) {
                            app.update_preview_visibility(cx);
                        }
                    }
                }));
                self.preview.view = Some(view);
                self.preview.enabled = true;
                self.preview.changed = true;
                self.preview_timer(window, cx);
                self.update_preview_visibility(cx);
                self.sync(cx);
            }
            Err(error) => self.report(error, cx),
        }
    }

    pub(super) fn update_preview_visibility(&mut self, cx: &mut Context<Self>) {
        let binding = self.document().map(|doc| Binding { document: doc.id, revision: doc.editor.read(cx).model.revision() });
        let active = self.preview.enabled && binding.is_some() && !self.preview.overlay && self.preview.dialogs == 0 && !self.busy();
        if let Some(view) = &self.preview.view {
            view.update(cx, |view, cx| view.set_active(active && binding.is_some_and(|binding| view.shows(binding)), cx));
        }
        if let Some(doc) = self.document() {
            let preview = self.preview.view.clone().filter(|_| self.preview.enabled);
            let maximized = self.preview.maximized;
            doc.editor.update(cx, |editor, cx| editor.set_preview(preview, maximized, cx));
        }
        let uncovered = !self.preview.overlay && self.preview.dialogs == 0 && !self.busy();
        for (index, page) in self.pages.iter().enumerate() {
            if let Page::Compare(view) = page {
                view.update(cx, |view, cx| view.set_active(uncovered && index == self.active, cx));
            }
        }
    }

    fn preview_timer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preview.task = Some(cx.spawn_in(window, async move |entity, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(150)).await;
                crate::platform::webview::pump();
                if cx
                    .update(|_, cx| {
                        entity.update(cx, |app, cx| {
                            app.diagram_tick(cx);
                            app.export_tick(cx);
                        })
                    })
                    .is_err()
                {
                    break;
                }
                let source = cx.update(|_, cx| entity.update(cx, |app, cx| app.preview_source(cx)));
                let source = match source {
                    Ok(Ok(Some(source))) => source,
                    Ok(Ok(None)) => continue,
                    _ => break,
                };
                let (binding, path, text, dark) = source;
                let result = cx.background_spawn(async move { crate::preview::render_content(binding, path.as_deref(), &text, dark) }).await;
                let completion = cx.update(|_, cx| {
                    entity.update(cx, |app, cx| {
                        if !app.matches_preview(binding, cx) || app.dark != dark {
                            app.preview.changed = true;
                            return;
                        }
                        match result {
                            Ok(content) => {
                                if let Some(view) = &app.preview.view {
                                    view.update(cx, |view, cx| view.set_content(content, cx));
                                }
                                app.update_preview_visibility(cx);
                            }
                            Err(error) => app.report(error, cx),
                        }
                    })
                });
                if completion.is_err() {
                    break;
                }
            }
        }));
    }

    fn preview_source(&mut self, cx: &Context<Self>) -> Option<(Binding, Option<std::path::PathBuf>, String, bool)> {
        if !self.preview.changed || !self.preview.enabled || self.preview.host == Host::Print || self.busy() {
            return None;
        }
        let doc = self.document()?;
        let binding = Binding { document: doc.id, revision: doc.editor.read(cx).model.revision() };
        let source = (binding, doc.path.clone(), doc.editor.read(cx).model.text(), self.dark);
        self.preview.changed = false;
        Some(source)
    }

    /// Let the preview fill the document's area, or put the editor back beside it.
    fn toggle_preview_max(&mut self, cx: &mut Context<Self>) {
        self.preview.maximized = !self.preview.maximized;
        if let Some(view) = &self.preview.view
            && let Err(error) = view.read(cx).eval(&format!("window.np.setMax({})", self.preview.maximized))
        {
            self.report(error, cx);
        }
        self.update_preview_visibility(cx);
    }

    /// A link clicked in the preview opens in the browser; anything but a web or mail link is ignored.
    fn preview_link(&mut self, url: &str, cx: &mut Context<Self>) {
        let Some(url) = notepp_core::preview::external_link(url) else { return };
        // As in the wx shell: handing a link to the system's browser returns at once.
        if let Err(error) = crate::platform::native::open_default(url) {
            self.report(format!("Cannot open the link: {error}"), cx);
        }
    }

    /// A diagram copied from the preview's own Copy button.
    fn preview_copy_image(&mut self, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((width, height, rgba)) = notepp_core::preview::parse_image(message) else {
            return self.report("The preview sent a picture that cannot be read.", cx);
        };
        let copied = crate::platform::clipboard::owner(window).and_then(|owner| crate::platform::clipboard::rich::copy_image(owner, width, height, &rgba));
        match copied {
            Ok(()) => self.report("Picture copied to the clipboard.", cx),
            Err(error) => self.report(format!("The clipboard rejected the picture: {error}"), cx),
        }
    }

    pub(super) fn matches_preview(&self, binding: Binding, cx: &Context<Self>) -> bool {
        self.preview.enabled && self.document().is_some_and(|doc| doc.id == binding.document && doc.editor.read(cx).model.revision() == binding.revision)
    }

    pub(super) fn preview_message(&mut self, binding: Binding, message: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.matches_preview(binding, cx) || self.busy() || self.closing.is_some() {
            self.report("Preview message no longer matches an editable document.", cx);
            return;
        }
        match message {
            "close" => self.toggle_preview(window, cx),
            "refresh" => self.preview.changed = true,
            "tab:next" => self.command(notepp_core::commands::ID_NEXT_TAB, window, cx),
            "tab:prev" => self.command(notepp_core::commands::ID_PREV_TAB, window, cx),
            _ if message.starts_with("json:") || message.starts_with("jsonfix:") => {
                let Some((_, text)) = message.split_once(':') else { return };
                let result = self.document().ok_or_else(|| io::Error::other("Preview document was closed.")).and_then(|doc| {
                    if !doc.path.as_ref().and_then(|path| path.extension()).is_some_and(|extension| extension.eq_ignore_ascii_case("json")) {
                        return Err(io::Error::other("Only a JSON document may receive JSON preview edits."));
                    }
                    doc.editor.update(cx, |editor, cx| editor.replace_preview(text, window, cx))
                });
                if let Err(error) = result {
                    self.report(error, cx);
                }
            }
            _ if message.starts_with("line:") || message.starts_with("ratio:") => {
                if let Err(error) = self.preview_scroll(message, cx) {
                    self.report(error, cx);
                }
            }
            _ if message.starts_with("jpath:") => self.preview_node(binding, &message[6..], window, cx),
            "max" => self.toggle_preview_max(cx),
            _ if message.starts_with("menu:") => self.media_menu(&message[5..], window, cx),
            _ if message.starts_with("open:") => self.preview_link(&message[5..], cx),
            _ if message.starts_with("copy-image:") => self.preview_copy_image(message, window, cx),
            _ => self.report(format!("Preview action is not yet supported: {}", message.split(':').next().unwrap_or("unknown")), cx),
        }
    }

    fn preview_scroll(&mut self, message: &str, cx: &mut Context<Self>) -> io::Result<()> {
        let doc = self.document().ok_or_else(|| io::Error::other("Preview document was closed."))?;
        doc.editor.update(cx, |editor, cx| {
            let line = if let Some(value) = message.strip_prefix("line:") {
                let value = value.parse::<f64>().map_err(io::Error::other)?;
                if !value.is_finite() || value < 0.0 {
                    return Err(io::Error::other("Invalid preview scroll line."));
                }
                value.floor().to_string().parse::<usize>().map_err(io::Error::other)?
            } else {
                let value = message.strip_prefix("ratio:").ok_or_else(|| io::Error::other("Invalid preview scroll action."))?;
                let ratio = value.parse::<usize>().map_err(io::Error::other)?;
                if ratio > 1000 {
                    return Err(io::Error::other("Invalid preview scroll ratio."));
                }
                let last = editor.model.lines().len().saturating_sub(1);
                last / 1000 * ratio + last % 1000 * ratio / 1000
            };
            editor.preview_scroll(line, cx)
        })
    }

    fn preview_node(&mut self, binding: Binding, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            self.report("Preview document was closed.", cx);
            return;
        };
        let text = doc.editor.read(cx).model.text();
        let path = path.to_owned();
        let scan = cx.background_spawn(async move {
            let path = notepp_core::jsonpath::parse_path(&path).ok_or_else(|| io::Error::other("Invalid JSON preview node path."))?;
            notepp_core::jsonpath::line_of(&text, &path).ok_or_else(|| io::Error::other("JSON preview node was not found."))
        });
        cx.spawn_in(window, async move |entity, cx| {
            let result = scan.await;
            if let Err(error) = entity.update_in(cx, |app, window, cx| {
                if !app.matches_preview(binding, cx) || app.busy() || app.closing.is_some() {
                    return;
                }
                match result {
                    Ok(line) => {
                        if let Some(doc) = app.document()
                            && let Err(error) = doc.editor.update(cx, |editor, cx| editor.preview_node(line, window, cx))
                        {
                            app.report(error, cx);
                        }
                    }
                    Err(error) => app.report(error, cx),
                }
            }) {
                eprintln!("JSON preview node completion could not reach its owner: {error}");
            }
        })
        .detach();
    }
}
