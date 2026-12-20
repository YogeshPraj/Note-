//! Save As can use the host's picker or a destination already selected by the shell.

use super::*;

impl<S: Send> Workspace<S> {
    pub fn save_as(&mut self, ui: &dyn Ui) -> bool {
        if !self.allow_document_save(ui) {
            return false;
        }
        let t = &self.tabs[self.active];
        let suggested = match t.kind {
            TabKind::Whiteboard if !t.title.contains('.') => format!("{}.excalidraw", t.title),
            TabKind::Image => t.path.as_ref().map_or_else(|| t.title.clone(), |p| p.to_string_lossy().into_owned()),
            _ => t.title.clone(),
        };
        let picked = if t.kind == TabKind::Image { ui.pick_save_image(&suggested) } else { ui.pick_save(&suggested) };
        let Some(path) = picked else { return false };
        self.save_as_to(ui, path)
    }

    /// Save to an already chosen destination, adopting it only for document saves.
    /// Word exports leave the current tab unchanged and return false, just like `save_as`.
    pub fn save_as_to(&mut self, ui: &dyn Ui, mut path: PathBuf) -> bool {
        if !self.allow_document_save(ui) {
            return false;
        }
        if self.is_image() {
            path = crate::image::png_path(&path);
        }
        if self.tabs[self.active].kind == TabKind::Text && crate::docx::is_docx_path(&path) {
            self.exported = self.export_to(ui, &path);
            return false;
        }
        self.write_and_adopt(ui, path)
    }
}
