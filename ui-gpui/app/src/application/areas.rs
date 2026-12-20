use super::Application;
use gpui_kit::{Context, Window};
use notepp_ui_gpui::contract::accessibility::{Bar, Exit};

const AREAS: &[Option<Bar>] = &[None, Some(Bar::Tools), Some(Bar::Tabs), Some(Bar::Status)];

impl Application {
    pub(super) fn cycle_area(&mut self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let chrome = self.floating_chrome(window, cx).unwrap_or_else(|| self.chrome.clone());
        let current = chrome.read(cx).focused_bar(window, cx);
        let index = AREAS.iter().position(|area| *area == current).unwrap_or(0);
        for step in 1..=AREAS.len() {
            let offset = if backwards { AREAS.len() - step } else { step };
            match AREAS[(index + offset) % AREAS.len()] {
                Some(bar) if chrome.read(cx).can_focus_bar(bar) => {
                    chrome.update(cx, |chrome, cx| chrome.focus_bar(bar, window, cx));
                    return;
                }
                None => {
                    self.focus_editor(window, cx);
                    return;
                }
                _ => {}
            }
        }
    }

    pub(super) fn exit_area(&mut self, exit: Exit, window: &mut Window, cx: &mut Context<Self>) {
        match exit {
            Exit::Next => self.cycle_area(false, window, cx),
            Exit::Previous => self.cycle_area(true, window, cx),
            Exit::Editor => self.focus_editor(window, cx),
        }
    }

    fn focus_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(doc) = self.document() {
            doc.editor.update(cx, |editor, cx| editor.focus(window, cx));
        }
    }
}
