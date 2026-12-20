//! System print of the active document as an escaped plain-text snapshot, bound to its document and revision.
use super::{Action, Application, CAPTURE_TIMEOUT, CHANGED, Pending, Stage};
use crate::preview::{Binding, capture};
use gpui_kit::{Context, Window};
use notepp_core::commands as c;
use std::{
    io,
    time::{Duration, Instant},
};

const PRINT_DIALOG_TIMEOUT: Duration = Duration::from_secs(600);

pub(in crate::application) const PRINT_COMMANDS: &[usize] = &[c::ID_PRINT, c::ID_PRINT_NOW];

impl Application {
    /// Handles `ID_PRINT` and `ID_PRINT_NOW`; false only for other commands.
    pub(in crate::application) fn print_command(&mut self, id: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !PRINT_COMMANDS.contains(&id) {
            return false;
        }
        if let Err(reason) = self.print_ready() {
            self.report(reason, cx);
            return true;
        }
        self.confirm_protected(window, cx, Self::prepare_print);
        true
    }

    fn prepare_print(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Err(reason) = self.print_ready() {
            self.report(reason, cx);
            return;
        }
        let Some(doc) = self.document() else { return };
        let editor = doc.editor.read(cx);
        let (binding, text) = (Binding { document: doc.id, revision: editor.model.revision() }, editor.model.text());
        let title = doc.path.as_ref().and_then(|path| path.file_name()).map_or_else(|| "Untitled".to_owned(), |name| name.to_string_lossy().into_owned());
        let (font, points) = (self.settings.font.clone(), u16::try_from(self.settings.font_size.clamp(1, 96)).unwrap_or(10));
        self.preview.export.next = self.preview.export.next.wrapping_add(1);
        let request = self.preview.export.next;
        self.run_job(
            "Preparing print...",
            false,
            window,
            cx,
            move |_| capture::print_text(request, &title, &text, &font, points).map_err(io::Error::other),
            move |app, script, window, cx| app.begin_print(request, binding, script, window, cx),
        );
    }

    pub(in crate::application) fn print_enabled(&self) -> bool {
        self.print_ready().is_ok()
    }

    fn print_ready(&self) -> Result<(), &'static str> {
        if self.preview.export.pending.is_some() || self.preview.diagram.active() {
            Err("A preview export is already running.")
        } else if self.busy() || self.closing.is_some() {
            Err("Another operation is running.")
        } else if self.document().is_none() {
            Err("Printing applies to text documents.")
        } else {
            Ok(())
        }
    }

    fn begin_print(&mut self, id: u64, binding: Binding, script: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.document().is_some_and(|doc| doc.id == binding.document && doc.editor.read(cx).model.revision() == binding.revision) {
            self.report(CHANGED.replace("Export", "Print"), cx);
            return;
        }
        if let Err(reason) = self.print_ready() {
            self.report(reason, cx);
            return;
        }
        if !self.preview.enabled {
            self.enable_print_preview(window, cx);
            if !self.preview.enabled {
                return;
            }
        }
        self.preview.export.pending = Some(Pending {
            id,
            action: Action::Print,
            binding,
            source: String::new(),
            destination: None,
            stage: Stage::Waiting,
            deadline: Instant::now() + CAPTURE_TIMEOUT,
            scratch: None,
            print_error: None,
            cancelled: false,
            script: Some(script),
        });
        self.message = "Preparing print...".into();
        self.sync(cx);
    }

    /// The print surface is ready in the page: hand it to the system print dialog.
    pub(super) fn open_print_dialog(&mut self, cx: &mut Context<Self>) {
        let result = self.preview.view.as_ref().ok_or_else(|| io::Error::other("The preview closed.")).and_then(|view| view.read(cx).print_dialog());
        match result {
            Ok(()) => {
                if let Some(pending) = &mut self.preview.export.pending {
                    pending.stage = Stage::Finishing;
                    pending.deadline = Instant::now() + PRINT_DIALOG_TIMEOUT;
                }
                self.message = "Print dialog opened.".into();
                self.sync(cx);
            }
            Err(error) => {
                self.abort_preview_export(cx);
                self.report(format!("Cannot print\n\n{error}"), cx);
            }
        }
    }
}
