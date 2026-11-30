//! Native asynchronous web-view printing, followed by an atomic save on the worker.

use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use notepp_core::error::Error;
use wxdragon::prelude::*;

use crate::app::Shared;
use crate::widgets::{progress, web_pane::WebPane};

#[derive(Debug)]
struct Temporary {
    directory: PathBuf,
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_dir_all(&self.directory) {
            crate::app::trace(0, &format!("Cannot remove temporary PDF files at {}: {error}", self.directory.display()));
        }
    }
}

pub(super) fn export(shared: &Shared, id: u64, destination: PathBuf) {
    let (view, frame) = {
        let app = shared.borrow();
        (app.view.clone(), app.frame)
    };
    let temporary = match temporary() {
        Ok(temporary) => temporary,
        Err(error) => {
            view.eval(&format!("window.noteppExport.finishPdf({id})"));
            return super::report(shared, &error);
        }
    };
    let output = temporary.directory.join("document.pdf");
    let expired = Rc::new(Cell::new(false));
    let timeout = timeout(shared, &view, id, &expired);
    let app = Rc::downgrade(shared);
    let page = view.clone();
    ui_kit::native::web_pdf::start(&view, &output, move |status| {
        drop(timeout);
        // Never run script or enter a modal loop inside a WebView2 callback.
        crate::widgets::defer::later(&frame, move || {
            if let Some(shared) = app.upgrade() {
                complete(&shared, &page, id, status, &destination, &temporary, expired.get());
            }
        });
    });
}

fn timeout(shared: &Shared, view: &WebPane, id: u64, expired: &Rc<Cell<bool>>) -> Timer<Frame> {
    let timer = Timer::new(&shared.borrow().frame);
    let app = Rc::downgrade(shared);
    let page = view.clone();
    let expired = expired.clone();
    timer.on_tick(move |_| {
        expired.set(true);
        page.eval(&format!("window.noteppExport.cancelPdf({id})"));
        if let Some(app) = app.upgrade() {
            super::report(&app, &Error::Timeout(60));
        }
    });
    timer.start(60_000, true);
    timer
}

fn complete(shared: &Shared, page: &WebPane, id: u64, status: i32, destination: &std::path::Path, temporary: &Temporary, expired: bool) {
    if status == -1 {
        return super::report(shared, &Error::Request("The PDF renderer closed before printing completed.".into()));
    }
    let cancelled = page.run_script(&format!("window.noteppExport.finishPdf({id})")).and_then(|value| serde_json::from_str::<bool>(&value).ok());
    if expired || cancelled == Some(true) {
        return;
    }
    if status != 1 || cancelled.is_none() {
        return super::report(shared, &Error::Request("The embedded web view could not complete PDF printing.".into()));
    }
    let frame = shared.borrow().frame;
    let output = temporary.directory.join("document.pdf");
    let destination = destination.to_path_buf();
    match progress::run(&frame, "Export Markdown", "Saving PDF...", move |p| save(&output, &destination, p)) {
        Some(Ok(())) => super::notify(shared, Ok(())),
        Some(Err(Error::Cancelled)) | None => {}
        Some(Err(error)) => super::report(shared, &error),
    }
}

fn temporary() -> Result<Temporary, Error> {
    let suffix = notepp_core::mcp::access::random_hex::<16>()?;
    let directory = std::env::temp_dir().join(format!("notepp-export-{suffix}"));
    std::fs::create_dir(&directory).map_err(|error| Error::Io(error.to_string()))?;
    Ok(Temporary { directory })
}

fn save(output: &std::path::Path, destination: &std::path::Path, p: &progress::Progress) -> Result<(), Error> {
    let bytes = std::fs::read(output).map_err(|error| Error::Io(error.to_string()))?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(Error::Corrupt("The web view did not produce a PDF.".into()));
    }
    if p.cancelled() {
        return Err(Error::Cancelled);
    }
    p.set(90, "Saving export...");
    notepp_core::files::atomic_write(destination, &bytes).map_err(|error| Error::Io(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_valid_native_pdf_replaces_the_destination() {
        let temporary = temporary().unwrap();
        let output = temporary.directory.join("rendered.pdf");
        let destination = temporary.directory.join("existing.pdf");
        std::fs::write(&destination, b"existing").unwrap();
        std::fs::write(&output, b"not a PDF").unwrap();
        assert!(matches!(save(&output, &destination, &progress::Progress::default()), Err(Error::Corrupt(_))));
        assert_eq!(std::fs::read(&destination).unwrap(), b"existing");
        std::fs::write(&output, b"%PDF-1.7\nnative output").unwrap();
        save(&output, &destination, &progress::Progress::default()).unwrap();
        assert_eq!(std::fs::read(&destination).unwrap(), b"%PDF-1.7\nnative output");
    }
}
