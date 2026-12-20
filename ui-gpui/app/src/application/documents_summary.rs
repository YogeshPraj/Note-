//! View > Summary: real counts of the active document and its selection, computed off the UI thread.
use super::Application;
use gpui_kit::{Context, Window};
use notepp_core::view::{Counts, count_text};
use notepp_ui_gpui::contract::dialog::Icon;
use std::{io, path::PathBuf};

struct Report {
    path: Option<PathBuf>,
    disk_bytes: Option<u64>,
    counts: Counts,
    selection: Option<Counts>,
    encoding: &'static str,
}

fn describe(report: &Report) -> String {
    let mut parts = vec![match &report.path {
        Some(path) => format!("Full file path: {}\n", path.display()),
        None => "Untitled (not saved yet)\n".to_owned(),
    }];
    if let Some(bytes) = report.disk_bytes {
        parts.push(format!("File size on disk: {bytes} bytes\n"));
    }
    let counts = &report.counts;
    parts.push(format!(
        "\nCharacters (without line endings): {}\nWords: {}\nLines: {}\nDocument length: {} bytes\nEncoding: {}\n",
        counts.chars, counts.words, counts.lines, counts.bytes, report.encoding
    ));
    if let Some(selection) = &report.selection {
        parts.push(format!("\nSelection: {} characters, {} words, {} lines", selection.chars, selection.words, selection.lines));
    }
    parts.concat()
}

impl Application {
    pub(super) fn show_summary(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(doc) = self.document() else {
            return self.report("Summary needs a text document.", cx);
        };
        let (id, path, encoding) = (doc.id, doc.path.clone(), doc.encoding.label());
        let model = &doc.editor.read(cx).model;
        let (text, selected) = (model.text(), model.selected_text());
        self.run_job(
            "Counting...",
            false,
            window,
            cx,
            move |_| {
                let disk_bytes = path.as_ref().and_then(|path| std::fs::metadata(path).ok()).map(|metadata| metadata.len());
                let selection = (!selected.is_empty()).then(|| count_text(&selected));
                Ok::<_, io::Error>(Report { path, disk_bytes, counts: count_text(&text), selection, encoding })
            },
            move |app, report, window, cx| {
                if app.document_index(id).is_some() {
                    app.tell("Summary", &describe(&report), Icon::Info, window, cx);
                } else {
                    app.report("The document was closed before its summary finished.", cx);
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_names_counts_encoding_selection_and_unsaved_state() {
        let report = Report { path: None, disk_bytes: None, counts: count_text("one two\nthree"), selection: Some(count_text("two")), encoding: "UTF-8" };
        let text = describe(&report);
        assert!(text.starts_with("Untitled (not saved yet)"));
        assert!(text.contains("Words: 3") && text.contains("Lines: 2") && text.contains("Encoding: UTF-8"));
        assert!(text.contains("Selection: 3 characters, 1 words, 1 lines"));
    }
}
