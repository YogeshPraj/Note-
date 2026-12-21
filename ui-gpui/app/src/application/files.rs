#[cfg(test)]
mod close_tests;
mod closing;
mod dialogs;
mod transfer;

pub(crate) use transfer::{SaveDone, SaveEnd};

use super::{Application, Page};
use gpui_kit::{Context, Window};
use notepp_ui_gpui::contract::dialog::{Buttons, FileFilter, FileRequest, Icon, Message, Reply, Request, Response};
use std::{
    collections::{HashSet, VecDeque},
    path::PathBuf,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CloseKind {
    Tabs,
    Exit,
    SaveAll,
}

#[derive(Debug)]
pub(super) struct Closing {
    kind: CloseKind,
    remaining: VecDeque<u64>,
    discard: HashSet<u64>,
}

impl Application {
    pub(super) fn choose_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut request = FileRequest::new("Open", filters());
        request.multiple = true;
        self.present(
            Request::Open(request),
            |app, result, window, cx| match result {
                Ok(Response::Files(Some(paths))) => app.open_paths(paths, window, cx),
                Ok(Response::Files(None)) => {}
                Ok(_) => app.report("Unexpected response from the Open dialog.", cx),
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    pub(super) fn save_document(&mut self, id: u64, save_as: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_editors(window, cx);
        let Some(index) = self.document_index(id) else {
            self.report("The document to save was closed.", cx);
            return;
        };
        let Page::Document(doc) = &self.pages[index] else {
            return;
        };
        if doc.editor.read(cx).model.is_read_only() {
            self.closing = None;
            self.report("The document is read-only.", cx);
            return;
        }
        if !save_as && let Some(path) = doc.path.clone() {
            self.write_document(id, path, window, cx);
            return;
        }
        // Only Markdown (or untitled) documents may export; the choice is bound to this document and revision.
        let markdown = self.preview_markdown_document();
        let revision = doc.editor.read(cx).model.revision();
        let mut request = FileRequest::new("Save As", save_filters(markdown));
        request.directory = doc.path.as_ref().and_then(|path| path.parent()).map(std::path::Path::to_path_buf);
        request.name = doc.path.as_ref().and_then(|path| path.file_name()).map_or_else(|| "Untitled.txt".into(), |name| name.to_string_lossy().into());
        self.present(
            Request::Save(request),
            move |app, result, window, cx| match result {
                Ok(Response::Saved(Some(selection))) => {
                    match Some(markdown).filter(|eligible| *eligible).and_then(|_| Application::export_command_for_path(&selection.path)) {
                        Some(command) => {
                            app.closing = None;
                            app.export_bound(id, revision, command, selection.path, window, cx);
                        }
                        None => app.write_document(id, selection.path, window, cx),
                    }
                }
                Ok(Response::Saved(None)) => {
                    app.closing = None;
                    app.sync(cx);
                }
                other => {
                    app.closing = None;
                    app.report(format!("Cannot choose a save destination: {other:?}"), cx);
                }
            },
            window,
            cx,
        );
    }

    /// Export to a Save As destination only if the tab that asked is still the same text; otherwise nothing runs.
    fn export_bound(&mut self, id: u64, revision: u64, command: usize, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let index =
            self.document_index(id).filter(|index| matches!(&self.pages[*index], Page::Document(doc) if doc.editor.read(cx).model.revision() == revision));
        match index {
            Some(index) => {
                self.select(index, window, cx);
                self.export_to_destination(command, path, window, cx);
            }
            None => self.report("The document changed or was closed while choosing the destination; nothing was exported.", cx),
        }
    }

    fn prompt_close(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        // The page being closed was selected first.
        let name = self.pages.get(self.active).map_or_else(String::new, |page| self.chrome_tab(page, cx).title);
        self.present(
            Request::Message(Message {
                title: format!("Do you want to save the changes to {name}?"),
                text: "Your changes will be lost if you don't save them.".into(),
                icon: Icon::Warning,
                buttons: Buttons::SaveDiscardCancel,
            }),
            move |app, result, window, cx| match result {
                Ok(Response::Message(Reply::Yes)) => app.save_page(id, window, cx),
                Ok(Response::Message(Reply::No)) => app.discard_close(id, window, cx),
                Ok(Response::Message(Reply::Cancel)) => {
                    app.closing = None;
                    app.sync(cx);
                }
                other => {
                    app.closing = None;
                    app.report(format!("Cannot confirm document close: {other:?}"), cx);
                }
            },
            window,
            cx,
        );
    }
}

/// Save As choices; export formats are offered only for Markdown documents.
fn save_filters(markdown: bool) -> Vec<FileFilter> {
    let mut list = filters();
    if markdown {
        let export = [("PDF document", "*.pdf"), ("Word document", "*.docx"), ("PNG image", "*.png")];
        list.splice(1..1, export.iter().map(|(name, pattern)| FileFilter::new(name, &[*pattern])));
    }
    list
}

pub(super) fn filters() -> Vec<FileFilter> {
    vec![FileFilter::new("Text and Markdown", &["*.txt", "*.md", "*.markdown", "*.rs", "*.json", "*.toml", "*.log"]), FileFilter::new("All files", &["*"])]
}
