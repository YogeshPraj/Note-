//! Native controls and sizers follow wxWidgets' DPI changes; refresh view-specific editor margins as well.

use super::*;

#[derive(Debug, Default)]
pub(super) struct State {
    scales: Vec<i32>,
}

pub(super) fn wire(app: &Shared, frame: Frame) {
    let app = Rc::downgrade(app);
    frame.on_size(move |event| {
        if let Some(app) = app.upgrade()
            && let Ok(app) = app.try_borrow()
            && !app.lifecycle.closing
        {
            app.ws.set_margins_visible(!app.distraction);
        }

        event.skip(true);
    });
}

impl App {
    pub(super) fn poll_dpi(&mut self) {
        let scales: Vec<_> = std::iter::once(self.main_stc)
            .chain(std::iter::once(self.dock_stc))
            .chain(self.float_windows.iter().filter_map(|window| match window.body {
                float_pane::Body::Editor(editor) => Some(editor),
                _ => None,
            }))
            .map(|editor| crate::widgets::theme::for_window(&editor).px(100))
            .collect();
        if self.dpi.scales != scales {
            self.dpi.scales = scales;
            self.ws.set_margins_visible(!self.distraction);
        }
    }
}
