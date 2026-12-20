//! Per-document file attributes: clearing the OS read-only flag off the UI thread, and the line ending of new blank documents.
use super::{Application, Page};
use gpui_kit::{Context, Window};
use std::{io, path::Path};

/// Clear the file-system read-only attribute. Unrelated to the in-editor read-only flag, which is never changed here.
#[allow(clippy::permissions_set_readonly_false, reason = "clears the DOS read-only attribute")]
fn clear_attribute(path: &Path) -> io::Result<()> {
    let mut permissions = std::fs::metadata(path)?.permissions();
    if !permissions.readonly() {
        return Ok(());
    }
    permissions.set_readonly(false);
    std::fs::set_permissions(path, permissions)
}

/// The settings key as the exact separator; empty is the platform default, as in the original; `None` for an unknown key.
fn separator(key: &str) -> Option<&'static str> {
    match key {
        "crlf" => Some("\r\n"),
        "lf" => Some("\n"),
        "cr" => Some("\r"),
        "" => Some(if cfg!(windows) { "\r\n" } else { "\n" }),
        _ => None,
    }
}

impl Application {
    /// Clear the saved file's read-only attribute on a worker. The result is only reported for the document and path
    /// that were active when it started.
    pub(super) fn clear_read_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, Some(path))) = self.document().map(|doc| (doc.id, doc.path.clone())) else {
            self.report("Save the file first.", cx);
            return;
        };
        let owner = path.clone();
        self.run_job(
            "Clearing the read-only attribute...",
            false,
            window,
            cx,
            move |_| clear_attribute(&path),
            move |app, (), _, cx| {
                let same = app
                    .document_index(id)
                    .and_then(|index| app.pages.get(index))
                    .is_some_and(|page| matches!(page, Page::Document(doc) if doc.path.as_deref() == Some(owner.as_path())));
                let message =
                    if same { "The file's read-only attribute was cleared." } else { "The read-only attribute was cleared on a file that is no longer open." };
                app.report(message, cx);
            },
        );
    }

    /// Give a just-created blank document the line ending from Settings. Never marks it dirty and never touches
    /// opened files: the model only accepts the change while it is blank.
    pub(super) fn apply_new_document_eol(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(eol) = separator(&self.settings.new_doc_eol) else {
            if !self.settings.new_doc_eol.is_empty() {
                let message = format!("Unknown new-document line ending \"{}\"; the platform default is used.", self.settings.new_doc_eol);
                self.report(message, cx);
            }
            return;
        };
        if let Some(Page::Document(doc)) = self.document_index(id).and_then(|index| self.pages.get(index)) {
            doc.editor.update(cx, |editor, _| editor.model.set_default_eol(eol));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_keys_map_to_exact_separators_and_unknown_is_refused() {
        assert_eq!([separator("crlf"), separator("lf"), separator("cr"), separator("x")], [Some("\r\n"), Some("\n"), Some("\r"), None]);
        assert_eq!(separator(""), Some(if cfg!(windows) { "\r\n" } else { "\n" }));
    }

    #[test]
    fn attribute_is_cleared_only_on_the_file_and_missing_files_fail() {
        let dir = std::env::temp_dir().join(format!("notepp-attrs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        let mut permissions = std::fs::metadata(&file).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&file, permissions).unwrap();
        clear_attribute(&file).unwrap();
        assert!(!std::fs::metadata(&file).unwrap().permissions().readonly());
        assert!(clear_attribute(&dir.join("missing.txt")).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
