//! Tab > Compare with File / Clipboard: core's side-by-side HTML comparison (the original builder) opened as its own read-only page.
//! The page is a snapshot of the active document's text when the command ran; reading and building run off the UI thread and can be
//! cancelled, and the compared document is never touched.
use super::{
    Application, Page,
    documents_compare_view::{CompareEvent, CompareView, Snapshot},
    files::filters,
};
use gpui_kit::{AppContext as _, Context, Window};
use notepp_core::compare;
use notepp_ui_gpui::contract::dialog::{FileRequest, Request, Response};
use std::{
    io,
    path::{Path, PathBuf},
};

const MAX_BYTES: u64 = 8 * 1024 * 1024;

enum Right {
    Text(String),
    File(PathBuf),
}

fn read_text(path: &Path) -> io::Result<String> {
    if std::fs::metadata(path)?.len() > MAX_BYTES {
        return Err(io::Error::other("The file is larger than 8 MiB."));
    }
    Ok(notepp_core::doc::decode(&std::fs::read(path)?).0)
}

fn display_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

impl Application {
    pub(super) fn compare_clipboard(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match cx.read_from_clipboard().and_then(|item| item.text()) {
            Some(text) if !text.is_empty() => self.start_compare("Clipboard".into(), Right::Text(text), window, cx),
            _ => self.report("The clipboard has no text to compare.", cx),
        }
    }

    pub(super) fn compare_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.document().is_none() {
            return self.report("Compare needs a text document.", cx);
        }
        self.present(
            Request::Open(FileRequest::new("Compare with", filters())),
            |app, result, window, cx| match result {
                Ok(Response::Files(Some(paths))) => match paths.into_iter().next() {
                    Some(path) => app.start_compare(display_name(&path), Right::File(path), window, cx),
                    None => app.report("No file was chosen to compare.", cx),
                },
                Ok(Response::Files(None)) => {}
                Ok(_) => app.report("Unexpected response from the Compare dialog.", cx),
                Err(error) => app.report(error, cx),
            },
            window,
            cx,
        );
    }

    fn start_compare(&mut self, right_name: String, right: Right, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            return self.report("Compare needs a text document.", cx);
        };
        let left_name = doc.path.as_deref().map_or_else(|| "Untitled".to_owned(), display_name);
        let (id, left, dark) = (doc.id, doc.editor.read(cx).model.text(), self.dark);
        let revision = doc.editor.read(cx).model.revision();
        let title = format!("Compare: {left_name} / {right_name}");
        self.run_job(
            "Comparing...",
            false,
            window,
            cx,
            move |_| {
                let right = match right {
                    Right::Text(text) => text,
                    Right::File(path) => read_text(&path)?,
                };
                Ok(compare::diff_html(&left_name, &left, &right_name, &right, dark))
            },
            move |app, html, window, cx| {
                app.open_compare((id, revision), Snapshot { id: 0, title, html, dark }, window, cx);
            },
        );
    }

    /// The page shows the text taken at command time, so it opens only while that document still has that revision.
    fn compared_is_current(&self, id: u64, revision: u64, cx: &Context<Self>) -> bool {
        self.document_index(id).and_then(|index| self.pages.get(index)).is_some_and(|page| match page {
            Page::Document(doc) => doc.editor.read(cx).model.revision() == revision,
            _ => false,
        })
    }

    /// The comparison always opens in the main window, which owns the native hosts of auxiliary pages: from a floating window the
    /// mount is deferred to the main window, and the source revision is checked again there.
    fn open_compare(&mut self, source: (u64, u64), snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        let main = self.bench(cx).and_then(|bench| bench.read(cx).main_window()).filter(|&main| main != window.window_handle());
        let Some(main) = main else {
            return self.mount_compare(source, snapshot, window, cx);
        };
        let this = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            let opened = cx.update_window(main, move |_, window, cx| this.update(cx, |app, cx| app.mount_compare(source, snapshot, window, cx)));
            if !matches!(opened, Ok(Ok(()))) {
                eprintln!("Cannot open the comparison in the main window.");
            }
        })
        .detach();
    }

    fn mount_compare(&mut self, source: (u64, u64), snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        if !self.compared_is_current(source.0, source.1, cx) {
            return self.report("The compared document was closed or edited meanwhile; the comparison was dropped.", cx);
        }
        let Some(owner) = self.owner.clone() else {
            return self.report("The comparison has no native window owner.", cx);
        };
        let Some(id) = self.next_id.checked_add(1) else {
            return self.report("No more tab identities.", cx);
        };
        match CompareView::mount(&owner, self.session_dir.clone(), Snapshot { id, ..snapshot }, window, cx) {
            Ok(view) => {
                self.next_id = id;
                cx.subscribe(&view, |app, _, event, cx| {
                    let CompareEvent::Error(error) = event;
                    app.report(error, cx);
                })
                .detach();
                self.pages.push(Page::Compare(view));
                self.select(self.pages.len() - 1, window, cx);
            }
            Err(error) => self.report(error, cx),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compared_text_and_names_reach_the_page_only_escaped() {
        let html = compare::diff_html("a<b", "<script>x</script>\n", "c", "ok\n", false);
        // Inline marks may split escaped text, so check only that no raw markup from the inputs appears.
        assert!(!html.contains("<script>x") && !html.contains("a<b") && html.contains("&lt;"));
    }
}
