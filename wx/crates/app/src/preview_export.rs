//! Markdown preview exports; the page snapshots a document before the worker writes a separate file.

mod payload;
mod pdf;
mod save_as;

pub(crate) use save_as::run as save_as;

use std::path::PathBuf;
use std::time::Instant;

use notepp_core::commands as c;
use notepp_core::error::Error;
use notepp_core::registry;
use notepp_core::workspace::Ui;
use wxdragon::prelude::*;

use crate::app::Shared;
use crate::widgets::{ask, progress};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Pdf,
    Docx,
    Png,
    Clipboard,
    Image,
}

impl Action {
    fn of(id: usize) -> Option<Self> {
        match id {
            c::ID_PREVIEW_PDF => Some(Self::Pdf),
            c::ID_PREVIEW_DOCX => Some(Self::Docx),
            c::ID_PREVIEW_PNG => Some(Self::Png),
            c::ID_PREVIEW_COPY => Some(Self::Clipboard),
            c::ID_PREVIEW_COPY_IMAGE => Some(Self::Image),
            _ => None,
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Png => "png",
            Self::Clipboard => "clipboard",
            Self::Image => "image",
        }
    }

    fn extension(self) -> Option<&'static str> {
        match self {
            Self::Pdf => Some("pdf"),
            Self::Docx => Some("docx"),
            Self::Png => Some("png"),
            Self::Clipboard | Self::Image => None,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Pending {
    id: u64,
    action: Action,
    tab: u64,
    key: (isize, usize, u64),
    source: String,
    destination: Option<PathBuf>,
    started: Instant,
    sent: bool,
}

pub(crate) fn owns(id: usize) -> bool {
    Action::of(id).is_some()
}

pub(crate) fn configure(view: &crate::widgets::web_pane::WebPane) {
    let ids = [c::ID_PREVIEW_PDF, c::ID_PREVIEW_DOCX, c::ID_PREVIEW_PNG, c::ID_PREVIEW_COPY, c::ID_PREVIEW_COPY_IMAGE];
    let specs: Vec<_> =
        ids.iter().filter_map(|&id| registry::spec(id).map(|spec| serde_json::json!({ "id": id, "label": spec.menu, "tooltip": spec.tooltip() }))).collect();
    view.eval(&format!("window.noteppExport.configure({})", serde_json::json!(specs)));
}

pub(crate) fn start(shared: &Shared, id: usize) {
    start_at(shared, id, None);
}

fn start_at(shared: &Shared, id: usize, destination: Option<PathBuf>) {
    let Some(action) = Action::of(id) else { return };
    let (frame, title, protected) = {
        let app = shared.borrow();
        if !registry::is_enabled(id, registry::CommandState::of(&app.ws)) {
            return;
        }
        (app.frame, app.ws.tabs[app.ws.active].title.clone(), app.ws.is_encrypted())
    };
    if protected && !ask::yes_no(&frame, "Export protected document", "This copies decrypted content outside the protected document. Continue?", true) {
        return;
    }
    let destination = match destination.map_or_else(|| pick_destination(&frame, &title, action), |path| Ok(Some(path))) {
        Ok(path) => path,
        Err(Error::Cancelled) => return,
        Err(e) => return report(shared, &e),
    };
    let mut app = shared.borrow_mut();
    if app.preview.export.as_ref().is_some_and(|p| p.started.elapsed().as_secs() < 45) {
        app.ui.error("A preview export is already running.");
        return;
    }
    app.preview.export = None;
    if !registry::is_enabled(id, registry::CommandState::of(&app.ws)) {
        app.ui.error("Switch back to the Markdown document before exporting.");
        return;
    }
    app.set_preview(true);
    app.preview_update(true);
    app.preview.export_sequence += 1;
    let sequence = app.preview.export_sequence;
    let source = notepp_core::sci::get_text(&app.ws.sci);
    let source = if action == Action::Docx && notepp_core::preview::is_bare_mermaid(&source) { format!("```mermaid\n{source}\n```") } else { source };
    app.preview.export = Some(Pending {
        id: sequence,
        action,
        tab: app.ws.tabs[app.ws.active].id,
        key: app.ws.preview_key(),
        source,
        destination,
        started: Instant::now(),
        sent: false,
    });
    capture_pending(&mut app);
}

pub(crate) fn capture_pending(app: &mut crate::app::App) {
    if !app.view.is_ready() {
        return;
    }
    let Some(pending) = app.preview.export.as_mut() else { return };
    if pending.sent || app.preview.key != Some(pending.key) {
        return;
    }
    pending.sent = true;
    let action = pending.action;
    let request = serde_json::json!({
        "id": pending.id, "action": action.key(), "sources": notepp_core::preview::image_sources(&pending.source)
    });
    let view = app.view.clone();
    let frame = app.frame;
    crate::widgets::defer::later(&frame, move || {
        if matches!(action, Action::Png | Action::Image) {
            crate::preview::load_exporter(&view);
        }
        view.eval(&format!("window.noteppExport.capture({request})"));
    });
}

fn pick_destination(frame: &Frame, title: &str, action: Action) -> Result<Option<PathBuf>, Error> {
    let Some(ext) = action.extension() else { return Ok(None) };
    let stem = std::path::Path::new(title).file_stem().unwrap_or_default().to_string_lossy();
    let name = format!("{stem}.{ext}");
    let filter = format!("{} file|*.{ext}", ext.to_uppercase());
    let Some(mut path) = ask::save_file(frame, &format!("Export {}", ext.to_uppercase()), &name, &filter) else { return Err(Error::Cancelled) };
    if path.extension().is_none() {
        path.set_extension(ext);
        if path.exists() && !ask::yes_no(frame, "Replace file", &format!("{} already exists. Replace it?", path.display()), true) {
            return Err(Error::Cancelled);
        }
    }
    if !path.extension().is_some_and(|s| s.eq_ignore_ascii_case(ext)) {
        return Err(Error::InvalidRequest(format!("Choose a .{ext} destination.")));
    }
    Ok(Some(path))
}

pub(crate) fn finish(shared: &Shared, raw: &str) {
    let reply = match payload::Reply::parse(raw) {
        Ok(reply) => reply,
        Err(e) => {
            shared.borrow_mut().preview.export = None;
            return report(shared, &e);
        }
    };
    let pending = {
        let mut app = shared.borrow_mut();
        if app.preview.export.as_ref().is_none_or(|p| p.id != reply.id) {
            return;
        }
        app.preview.export.take()
    };
    let Some(pending) = pending else { return };
    if let Some(error) = reply.error.as_deref() {
        if error != "Export cancelled." {
            report(shared, &Error::Request(error.to_string()));
        }
        return;
    }
    let (frame, owner, current) = {
        let app = shared.borrow();
        (
            app.frame,
            crate::platform::wx::to_isize(app.frame.get_handle().addr()),
            app.ws.tabs[app.ws.active].id == pending.tab && app.ws.preview_key() == pending.key,
        )
    };
    if !current {
        shared.borrow().view.eval(&format!("window.noteppExport.finishPdf({})", pending.id));
        return report(shared, &Error::Request("The document changed during capture. Export it again.".into()));
    }
    if pending.action == Action::Pdf {
        return finish_pdf(shared, pending, &reply);
    }
    if pending.action == Action::Clipboard {
        let result = payload::copy_html(owner, &reply);
        return notify(shared, result);
    }
    let action = pending.action;
    let outcome = progress::run(&frame, "Export Markdown", "Preparing export...", move |p| build(pending, &reply, p));
    match outcome {
        Some(Ok(Some((w, h, pixels)))) if action == Action::Image => {
            if crate::services::clipboard::copy_image(w, h, &pixels) {
                notify(shared, Ok(()));
            } else {
                report(shared, &Error::Request("Cannot copy the image: the clipboard is busy.".into()));
            }
        }
        Some(Ok(_)) => notify(shared, Ok(())),
        Some(Err(Error::Cancelled)) | None => {}
        Some(Err(e)) => report(shared, &e),
    }
}

type Picture = (u32, u32, Vec<u8>);

fn finish_pdf(shared: &Shared, pending: Pending, reply: &payload::Reply) {
    let (view, frame) = {
        let app = shared.borrow();
        (app.view.clone(), app.frame)
    };
    if !reply.print_ready {
        view.eval(&format!("window.noteppExport.finishPdf({})", pending.id));
        return report(shared, &payload::missing("print snapshot"));
    }
    let Some(destination) = pending.destination else {
        view.eval(&format!("window.noteppExport.finishPdf({})", pending.id));
        return report(shared, &payload::missing("destination"));
    };
    let app = shared.clone();
    crate::widgets::defer::later(&frame, move || pdf::export(&app, pending.id, destination));
}

fn build(pending: Pending, reply: &payload::Reply, p: &progress::Progress) -> Result<Option<Picture>, Error> {
    if p.cancelled() {
        return Err(Error::Cancelled);
    }
    p.set(20, "Rendering document...");
    let bytes = match pending.action {
        Action::Docx => {
            let images = reply.embedded_images()?;
            notepp_core::docx::from_markdown_with_images(&pending.source, &images)?
        }
        Action::Png | Action::Image => {
            let bytes = reply.png_bytes()?;
            let image = notepp_core::image::decode_export_png(&bytes)?;
            if pending.action == Action::Image {
                return Ok(Some(image));
            }
            bytes
        }
        Action::Clipboard | Action::Pdf => return Err(payload::missing("export action")),
    };
    if p.cancelled() {
        return Err(Error::Cancelled);
    }
    let destination = pending.destination.ok_or_else(|| payload::missing("destination"))?;
    p.set(90, "Saving export...");
    notepp_core::files::atomic_write(&destination, &bytes).map_err(|e| Error::Io(e.to_string()))?;
    Ok(None)
}

fn report(shared: &Shared, error: &Error) {
    shared.borrow().ui.error(&format!("Cannot export Markdown\n\n{error}"));
}

fn notify(shared: &Shared, result: Result<(), Error>) {
    match result {
        Ok(()) => {
            let mut app = shared.borrow_mut();
            app.flash = Some("Markdown export complete".into());
            app.refresh();
        }
        Err(e) => report(shared, &e),
    }
}
