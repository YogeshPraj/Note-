use super::{Application, Page, layout::model::Place};
use gpui_kit::{Context, Window};
use notepp_core::commands as c;
use notepp_ui_gpui::contract::chrome::TabEvent;

impl Application {
    pub(super) fn strip_indices(&self, cx: &Context<Self>) -> Vec<usize> {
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
}
