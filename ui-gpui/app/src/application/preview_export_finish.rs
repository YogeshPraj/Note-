//! Replies, native PDF completion and delivery of preview exports.
use super::{Action, Application, CHANGED, PRINT_TIMEOUT, Stage};
use crate::{
    platform::clipboard,
    preview::{
        Binding,
        reply::{Header, Reply},
        work::{self, Scratch},
    },
};
use gpui_kit::{Context, Window};
use std::{io, path::PathBuf, time::Duration};

const FINISH_TIMEOUT: Duration = Duration::from_secs(15);
const CANCELLED: &str = "Export cancelled.";

/// Keeps the failure as the source of a user-facing export error.
#[derive(Debug)]
struct ExportFailure(io::Error);

impl std::fmt::Display for ExportFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cannot export Markdown\n\n{}", self.0)
    }
}

impl std::error::Error for ExportFailure {}

fn export_error(error: io::Error) -> io::Error {
    io::Error::new(error.kind(), ExportFailure(error))
}

impl Application {
    /// Handles one validated-by-id reply from the exporter page.
    pub(in crate::application) fn preview_export_reply(&mut self, binding: Option<Binding>, raw: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = &self.preview.export.pending else { return };
        let (id, expected, action, stage) = (pending.id, pending.binding, pending.action, pending.stage);
        let header = match Header::parse(raw) {
            Ok(header) => header,
            Err(error) => return self.fail_export(error, cx),
        };
        if header.id != id {
            return;
        }
        if binding != Some(expected) && action != Action::Print {
            return self.fail_export(CHANGED, cx);
        }
        if header.finished {
            self.finish_print(header.cancelled, window, cx);
        } else if let Some(error) = header.error {
            if error == CANCELLED {
                self.abort_preview_export(cx);
            } else {
                self.fail_export(error, cx);
            }
        } else if stage != Stage::Capturing {
            self.fail_export("The preview sent an unexpected export reply.", cx);
        } else if header.print_ready && action == Action::Print {
            self.open_print_dialog(cx);
        } else if header.print_ready && action == Action::Pdf {
            self.start_print(id, cx);
        } else {
            self.deliver(action, raw.to_owned(), window, cx);
        }
    }

    fn start_print(&mut self, id: u64, cx: &mut Context<Self>) {
        let scratch = Scratch::create(&self.profile.join("export"));
        let result = scratch.and_then(|scratch| {
            let view = self.preview.view.as_ref().ok_or_else(|| io::Error::other("The preview closed."))?;
            view.read(cx).print_pdf(id, &scratch.pdf())?;
            Ok(scratch)
        });
        match result {
            Ok(scratch) => {
                if let Some(pending) = &mut self.preview.export.pending {
                    pending.scratch = Some(scratch);
                }
                self.set_stage(Stage::Printing, Some(PRINT_TIMEOUT));
                self.message = "Printing PDF...".into();
                self.sync(cx);
            }
            Err(error) => self.fail_export(error, cx),
        }
    }

    /// Native printing ended; the page removes its print surface before the file is committed.
    pub(in crate::application) fn preview_export_printed(&mut self, id: u64, error: Option<String>, cx: &mut Context<Self>) {
        let Some(pending) = &mut self.preview.export.pending else { return };
        if pending.id != id || pending.stage != Stage::Printing {
            return;
        }
        pending.print_error = error;
        self.set_stage(Stage::Finishing, Some(FINISH_TIMEOUT));
        let result = self.preview.view.as_ref().ok_or_else(|| io::Error::other("The preview closed.")).and_then(|view| view.read(cx).finish_pdf(id));
        if let Err(error) = result {
            self.fail_export(error, cx);
        }
    }

    fn finish_print(&mut self, page_cancelled: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.preview.export.pending.take() else { return };
        if pending.action == Action::Print {
            self.message = "Print finished.".into();
            if self.preview.host == super::super::Host::Print {
                self.disable_preview(cx);
            }
            return self.sync(cx);
        }
        let Some(error) = pending.print_error else {
            if pending.cancelled || page_cancelled {
                self.message = "Preview export cancelled.".into();
                return self.sync(cx);
            }
            let (Some(scratch), Some(destination)) = (pending.scratch, pending.destination) else { return };
            return self.save_pdf(scratch, destination, window, cx);
        };
        if !pending.cancelled {
            self.report(format!("Cannot export Markdown\n\n{error}"), cx);
        }
        self.sync(cx);
    }

    fn save_pdf(&mut self, scratch: Scratch, destination: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.run_job(
            "Saving PDF...",
            true,
            window,
            cx,
            move |cancel| work::commit_pdf(&scratch.pdf(), &destination, cancel).map_err(export_error),
            |app, (), _, cx| app.export_done(cx),
        );
    }

    fn export_done(&mut self, cx: &mut Context<Self>) {
        self.message = "Markdown export complete".into();
        self.sync(cx);
    }

    fn deliver(&mut self, action: Action, raw: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pending) = self.preview.export.pending.take() else { return };
        self.sync(cx);
        let (source, binding, destination) = (pending.source, pending.binding, pending.destination);
        match (action, destination) {
            (Action::Docx, Some(path)) => self.run_job(
                "Exporting DOCX...",
                true,
                window,
                cx,
                move |cancel| Reply::parse(&raw).and_then(|reply| work::write_docx(&source, &reply, &path, cancel)).map_err(export_error),
                |app, (), _, cx| app.export_done(cx),
            ),
            (Action::Png, Some(path)) => self.run_job(
                "Exporting PNG...",
                true,
                window,
                cx,
                move |cancel| Reply::parse(&raw).and_then(|reply| work::write_png(&reply, &path, cancel)).map_err(export_error),
                |app, (), _, cx| app.export_done(cx),
            ),
            (Action::CopyImage, _) => self.run_job(
                "Copying image...",
                false,
                window,
                cx,
                move |_| Reply::parse(&raw).and_then(|reply| work::decode_bitmap(&reply)).map_err(export_error),
                move |app, bitmap, window, cx| {
                    let result = app
                        .guard_copy(binding, cx)
                        .and_then(|()| clipboard::rich::copy_image(clipboard::owner(window)?, bitmap.width, bitmap.height, &bitmap.rgba).map_err(export_error));
                    app.copy_done(result, cx);
                },
            ),
            (Action::Copy, _) => {
                let result = self.guard_copy(binding, cx).and_then(|()| {
                    let reply = Reply::parse(&raw)?;
                    clipboard::rich::copy_html(clipboard::owner(window)?, reply.fragment()?, reply.text()?)
                });
                self.copy_done(result.map_err(export_error), cx);
            }
            _ => self.report("The export has no destination.", cx),
        }
    }

    fn guard_copy(&self, binding: Binding, cx: &Context<Self>) -> io::Result<()> {
        if self.matches_preview(binding, cx) { Ok(()) } else { Err(io::Error::other(CHANGED)) }
    }

    fn copy_done(&mut self, result: io::Result<()>, cx: &mut Context<Self>) {
        match result {
            Ok(()) => self.export_done(cx),
            Err(error) => self.report(error, cx),
        }
    }
}
