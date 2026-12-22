use super::{Application, Page, layout::model::Place};
use gpui_kit::{Context, Window};
use notepp_core::commands as c;
use notepp_ui_gpui::contract::chrome::TabEvent;

impl Application {
    pub(super) fn strip_indices(&self, cx: &gpui_kit::App) -> Vec<usize> {
        self.pages
            .iter()
            .enumerate()
            .filter_map(|(index, page)| {
                let place = match page {
                    Page::Document(doc) => self.layout.place(doc.id),
                    Page::Media(view) => self.layout.place(view.read(cx).id()),
                    _ => Place::Strip,
                };
                (place != Place::Float).then_some(index)
            })
            .collect()
    }

    pub(super) fn tab_target(&self, id: usize) -> Option<usize> {
        super::navigation::tab_index(id).filter(|&index| index < self.pages.len())
    }

    pub(super) fn cycle_tab(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let indices = self.strip_indices(cx);
        if indices.len() <= 1 {
            return;
        }
        let Some(current) = indices.iter().position(|&index| index == self.active) else { return };
        let next = if backwards { (current + indices.len() - 1) % indices.len() } else { (current + 1) % indices.len() };
        self.select(indices[next], window, cx);
    }

    pub(super) fn tab_event(&mut self, event: &TabEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            TabEvent::New => self.command(c::ID_NEW, window, cx),
            TabEvent::Select(index) => {
                if let Some(index) = self.strip_event_index(*index, cx) {
                    self.select(index, window, cx);
                }
            }
            TabEvent::Close(index) => {
                if let Some(index) = self.strip_event_index(*index, cx) {
                    self.request_close(index, window, cx);
                }
            }
            TabEvent::Move(from, to) => {
                let Some(from) = self.strip_event_index(*from, cx) else { return };
                let Some(to) = self.strip_event_index(*to, cx) else { return };
                self.move_tab(from, to, cx);
            }
            TabEvent::Context(index, x, y) => {
                if let Some(index) = self.strip_event_index(*index, cx) {
                    self.tab_popup(index, *x, *y, window, cx);
                }
            }
        }
    }

    fn strip_event_index(&mut self, index: usize, cx: &mut Context<Self>) -> Option<usize> {
        let target = self.strip_indices(cx).get(index).copied();
        if target.is_none() {
            self.report("The requested tab is no longer in this window.", cx);
        }
        target
    }

    /// The hover text of the tab at strip `position`: its name and folder, then the start of its text (as the wx strip).
    pub(super) fn tab_preview(&self, position: usize, cx: &gpui_kit::App) -> String {
        const LINES: usize = 12;
        const WIDTH: usize = 90;
        let Some(page) = self.strip_indices(cx).get(position).and_then(|index| self.pages.get(*index)) else { return String::new() };
        let (title, path, body) = match page {
            Page::Document(doc) => {
                let editor = doc.editor.read(cx);
                let lines = editor.model.lines();
                let head = lines.get(..lines.len().min(LINES + 1)).unwrap_or_default().join("\n");
                let title =
                    doc.path.as_ref().and_then(|path| path.file_name()).map_or_else(|| format!("Untitled {}", doc.id), |name| name.to_string_lossy().into());
                (title, doc.path.clone(), notepp_core::workspace::preview_lines(&head, LINES, WIDTH))
            }
            Page::Media(view) => {
                let media = view.read(cx);
                (media.title().to_owned(), media.path().map(std::path::Path::to_path_buf), String::new())
            }
            other => (other.title().into(), None, String::new()),
        };
        let mut text = title;
        if let Some(folder) = path.as_deref().and_then(std::path::Path::parent) {
            text = format!("{text}\n{}", notepp_core::library::plain(folder.to_path_buf()).display());
        }
        if body.is_empty() { text } else { format!("{text}\n\n{body}") }
    }
}
