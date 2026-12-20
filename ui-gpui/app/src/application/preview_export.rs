//! Export and copy of the live Markdown preview: command entry, destination selection and capture lifecycle.
use super::Application;
use crate::preview::{Binding, capture::Request, work::Scratch};
use gpui_kit::{Context, Window};
use notepp_core::commands as c;
use notepp_ui_gpui::contract::dialog::{Buttons, FileFilter, FileRequest, Icon, Message, Reply, Request as Dialog, Response};
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[path = "preview_export_finish.rs"]
mod finish;
#[path = "preview_export_print.rs"]
mod print;

pub(in crate::application) use print::PRINT_COMMANDS;

pub(in crate::application) const COMMANDS: &[usize] = &[c::ID_PREVIEW_PDF, c::ID_PREVIEW_DOCX, c::ID_PREVIEW_PNG, c::ID_PREVIEW_COPY, c::ID_PREVIEW_COPY_IMAGE];
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(45);
const PRINT_TIMEOUT: Duration = Duration::from_secs(60);
const CHANGED: &str = "The document changed during capture. Export it again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Pdf,
    Docx,
    Png,
    Copy,
    CopyImage,
    /// Plain-text system print of the document snapshot; never produced by `preview_export_command`.
    Print,
}

impl Action {
    fn from_command(id: usize) -> Option<Self> {
        Some(match id {
            c::ID_PREVIEW_PDF => Self::Pdf,
            c::ID_PREVIEW_DOCX => Self::Docx,
            c::ID_PREVIEW_PNG => Self::Png,
            c::ID_PREVIEW_COPY => Self::Copy,
            c::ID_PREVIEW_COPY_IMAGE => Self::CopyImage,
            _ => return None,
        })
    }

    fn script_name(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
            Self::Png => "png",
            Self::Copy => "clipboard",
            Self::CopyImage => "image",
            Self::Print => "print",
        }
    }

    fn extension(self) -> Option<&'static str> {
        match self {
            Self::Pdf => Some("pdf"),
            Self::Docx => Some("docx"),
            Self::Png => Some("png"),
            Self::Copy | Self::CopyImage | Self::Print => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Waiting,
    Capturing,
    Printing,
    Finishing,
}

struct Pending {
    id: u64,
    action: Action,
    binding: Binding,
    source: String,
    destination: Option<PathBuf>,
    stage: Stage,
    deadline: Instant,
    scratch: Option<Scratch>,
    print_error: Option<String>,
    cancelled: bool,
    script: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    next: u64,
    pending: Option<Pending>,
}

impl State {
    pub(super) fn active(&self) -> bool {
        self.pending.is_some()
    }
}

impl Application {
    /// Handles `ID_PREVIEW_PDF/DOCX/PNG/COPY/COPY_IMAGE`; false only for other commands.
    pub(in crate::application) fn preview_export_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(action) = Action::from_command(id) else { return false };
        if let Err(reason) = self.export_ready() {
            self.report(reason, cx);
        } else {
            self.confirm_protected(window, cx, move |app, window, cx| {
                if action.extension().is_some() {
                    app.choose_destination(action, window, cx);
                } else {
                    app.begin_export(action, None, window, cx);
                }
            });
        }
        true
    }

    /// Protected documents need explicit consent before decrypted content leaves them; the consent is bound to the document and revision.
    fn confirm_protected(&mut self, window: &mut Window, cx: &mut Context<Self>, proceed: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        let Some(doc) = self.document() else { return };
        if !doc.meta.protected {
            return proceed(self, window, cx);
        }
        let key = (doc.id, doc.editor.read(cx).model.revision());
        let text = "This copies decrypted content outside the protected document. Continue?".to_owned();
        let message = Message { title: "Protected document".into(), text, icon: Icon::Warning, buttons: Buttons::YesNo { safe_no: true } };
        self.present(
            Dialog::Message(message),
            move |app, result, window, cx| match result {
                Ok(Response::Message(Reply::Yes)) => {
                    if app.document().is_some_and(|doc| (doc.id, doc.editor.read(cx).model.revision()) == key) {
                        proceed(app, window, cx);
                    } else {
                        app.report(CHANGED, cx);
                    }
                }
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    /// Save As with an already chosen destination: `id` is a PDF/DOCX/PNG export command and `path` carries its extension.
    pub(in crate::application) fn export_to_destination(&mut self, id: usize, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(action) = Action::from_command(id).filter(|action| action.extension().is_some()) else { return false };
        if let Err(reason) = self.export_ready().and_then(|()| check_extension(action, &path)) {
            self.report(reason, cx);
        } else {
            self.confirm_protected(window, cx, move |app, window, cx| app.begin_export(action, Some(path.clone()), window, cx));
        }
        true
    }

    /// The export command for a Save As destination extension, if it is a preview export format.
    pub(in crate::application) fn export_command_for_path(path: &Path) -> Option<usize> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "pdf" => Some(c::ID_PREVIEW_PDF),
            "docx" => Some(c::ID_PREVIEW_DOCX),
            "png" => Some(c::ID_PREVIEW_PNG),
            _ => None,
        }
    }

    /// Whether the active document is one the preview exports (Markdown or an untitled document).
    pub(in crate::application) fn preview_markdown_document(&self) -> bool {
        self.document().is_some_and(|doc| match doc.path.as_ref().and_then(|path| path.extension()).and_then(|ext| ext.to_str()) {
            None => true,
            Some(extension) => extension.eq_ignore_ascii_case("md") || extension.eq_ignore_ascii_case("markdown"),
        })
    }

    pub(in crate::application) fn preview_export_enabled(&self) -> bool {
        self.export_ready().is_ok()
    }

    pub(in crate::application) fn preview_export_active(&self) -> bool {
        self.preview.export.pending.is_some()
    }

    fn export_ready(&self) -> Result<(), &'static str> {
        if self.preview.export.pending.is_some() || self.preview.diagram.active() {
            Err("A preview export is already running.")
        } else if self.busy() || self.closing.is_some() {
            Err("Another operation is running.")
        } else if !self.preview_markdown_document() {
            Err("Export applies to Markdown documents.")
        } else {
            Ok(())
        }
    }

    fn choose_destination(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(extension), Some(doc)) = (action.extension(), self.document()) else { return };
        let mut request = FileRequest::new("Export preview", vec![FileFilter::new(&extension.to_ascii_uppercase(), &[format!("*.{extension}").as_str()])]);
        request.directory = doc.path.as_ref().and_then(|path| path.parent()).map(Path::to_path_buf);
        let stem = doc.path.as_ref().and_then(|path| path.file_stem()).map_or_else(|| "Untitled".into(), |stem| stem.to_string_lossy().into_owned());
        request.name = format!("{stem}.{extension}");
        self.present(
            Dialog::Save(request),
            move |app, result, window, cx| match result {
                Ok(Response::Saved(Some(selection))) => app.confirm_destination(action, selection.path, window, cx),
                Ok(Response::Saved(None)) => {}
                other => app.report(format!("Cannot choose an export destination: {other:?}"), cx),
            },
            window,
            cx,
        );
    }

    fn confirm_destination(&mut self, action: Action, mut path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(extension), appended) = (action.extension(), path.extension().is_none()) else { return };
        if appended {
            path.as_mut_os_string().push(format!(".{extension}"));
        } else if let Err(reason) = check_extension(action, &path) {
            self.report(reason, cx);
            return;
        }
        if !appended || !path.exists() {
            self.begin_export(action, Some(path), window, cx);
            return;
        }
        let text = format!("{} already exists. Replace it?", path.display());
        let message = Message { title: "Replace file".into(), text, icon: Icon::Warning, buttons: Buttons::YesNo { safe_no: true } };
        self.present(
            Dialog::Message(message),
            move |app, result, window, cx| match result {
                Ok(Response::Message(Reply::Yes)) => app.begin_export(action, Some(path.clone()), window, cx),
                Ok(_) => {}
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    fn begin_export(&mut self, action: Action, destination: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(reason) = self.export_ready() {
            self.report(reason, cx);
            return;
        }
        let Some(doc) = self.document() else { return };
        let editor = doc.editor.read(cx);
        let (binding, source) = (Binding { document: doc.id, revision: editor.model.revision() }, editor.model.text());
        if !self.preview.enabled {
            self.toggle_preview(window, cx);
            if !self.preview.enabled {
                return;
            }
        }
        self.preview.export.next = self.preview.export.next.wrapping_add(1);
        let id = self.preview.export.next;
        self.preview.export.pending = Some(Pending {
            id,
            action,
            binding,
            source,
            destination,
            stage: Stage::Waiting,
            deadline: Instant::now() + CAPTURE_TIMEOUT,
            scratch: None,
            print_error: None,
            cancelled: false,
            script: None,
        });
        self.preview.changed = true;
        self.message = "Preparing preview export...".into();
        self.sync(cx);
    }

    /// Driven by the preview timer: sends the capture once the page shows this revision and enforces timeouts and revision guards.
    pub(in crate::application) fn export_tick(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = &self.preview.export.pending else { return };
        let (id, action, binding, stage) = (pending.id, pending.action, pending.binding, pending.stage);
        if action == Action::Print && stage == Stage::Finishing {
            // The system dialog owns the page now; only the long timeout ends it.
            if Instant::now() > pending.deadline {
                self.abort_preview_export(cx);
            }
            return;
        }
        if Instant::now() > pending.deadline {
            self.fail_export("The preview export timed out.", cx);
        } else if !self.matches_preview(binding, cx) {
            self.fail_export(CHANGED, cx);
        } else if stage == Stage::Waiting {
            let Some(view) = self.preview.view.clone() else { return };
            let view = view.read(cx);
            if !view.ready() || (action != Action::Print && view.binding() != Some(binding)) {
                return;
            }
            let sources = notepp_core::preview::image_sources(&pending.source);
            let started = match &pending.script {
                Some(script) => view.eval(script),
                None => view.capture(&Request { id, action: action.script_name(), sources: &sources }),
            };
            match started {
                Ok(()) => self.set_stage(Stage::Capturing, None),
                Err(error) => self.fail_export(error, cx),
            }
        }
    }

    fn set_stage(&mut self, stage: Stage, timeout: Option<Duration>) {
        if let Some(pending) = &mut self.preview.export.pending {
            pending.stage = stage;
            if let Some(timeout) = timeout {
                pending.deadline = Instant::now() + timeout;
            }
        }
    }

    /// Stops any pending export without reporting; used when the preview closes.
    pub(in crate::application) fn abort_preview_export(&mut self, cx: &mut Context<Self>) {
        if let Some(pending) = self.preview.export.pending.take()
            && let Some(view) = &self.preview.view
        {
            let view = view.read(cx);
            if let Err(error) = view.cancel_export(pending.id).and_then(|()| view.finish_pdf(pending.id)) {
                eprintln!("Cannot cancel preview export: {error}");
            }
        }
        self.sync(cx);
        if self.preview.host == super::Host::Print {
            self.disable_preview(cx);
        }
    }

    /// Cancels the export for `ID_CANCEL_FILE_WORK`; true when an export was pending.
    pub(in crate::application) fn cancel_preview_export(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(pending) = &mut self.preview.export.pending else { return false };
        pending.cancelled = true;
        let (id, stage) = (pending.id, pending.stage);
        if let Some(view) = &self.preview.view
            && let Err(error) = view.read(cx).cancel_export(id)
        {
            eprintln!("Cannot cancel preview export: {error}");
        }
        if matches!(stage, Stage::Waiting | Stage::Capturing) {
            self.abort_preview_export(cx);
            self.message = "Preview export cancelled.".into();
        }
        true
    }

    fn fail_export(&mut self, error: impl std::fmt::Display, cx: &mut Context<Self>) {
        self.abort_preview_export(cx);
        self.report(format!("Cannot export Markdown\n\n{error}"), cx);
    }
}

fn check_extension(action: Action, path: &Path) -> Result<(), &'static str> {
    let expected = action.extension();
    let actual = path.extension().and_then(|extension| extension.to_str());
    if expected.is_some() && actual.is_some_and(|actual| expected.is_some_and(|expected| actual.eq_ignore_ascii_case(expected))) {
        Ok(())
    } else {
        Err("The destination extension does not match the export format.")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn destination_extension_selects_and_validates_the_format() {
        assert_eq!(Application::export_command_for_path(Path::new("a.PDF")), Some(c::ID_PREVIEW_PDF));
        assert_eq!(Application::export_command_for_path(Path::new("a.txt")), None);
        assert!(check_extension(Action::Docx, Path::new("a.DOCX")).is_ok());
        assert!(check_extension(Action::Docx, Path::new("a.pdf")).is_err());
        assert!(check_extension(Action::Png, Path::new("a")).is_err());
    }
}
