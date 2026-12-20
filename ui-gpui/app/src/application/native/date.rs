//! Edit > Insert > Date Time (customized): ask for a format and insert it into the document the dialog was opened for.
use gpui_kit::{Context, Window};
use notepp_core::edit::format_date_time;
use notepp_ui_gpui::forms::{FormEvent, Kind, Spec, ctl};

use crate::application::{Application, Page};
use crate::platform::native::local_time;

const FORMAT: usize = 101;
const DEFAULT_FORMAT: &str = "yyyy-MM-dd HH:mm:ss";

/// Why a custom date could not be inserted.
fn refusal(found: Option<(bool, u64)>, revision: u64) -> Option<&'static str> {
    match found {
        None => Some("The document was closed; nothing was inserted."),
        Some((true, _)) => Some("The document is read-only; nothing was inserted."),
        Some((false, now)) if now != revision => Some("The document changed in the meantime; nothing was inserted."),
        Some(_) => None,
    }
}

impl Application {
    pub(super) fn native_date_custom(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Page::Document(doc)) = self.pages.get(self.active) else { return };
        let (id, editor) = (doc.id, doc.editor.clone());
        let (read_only, revision) = editor.read_with(cx, |editor, _| (editor.model.is_read_only(), editor.model.revision()));
        if read_only {
            return self.report("The document is read-only; nothing can be inserted.", cx);
        }
        let current = self.native.as_ref().map(|hosted| hosted.date_format.clone()).filter(|format| !format.is_empty());
        let current = current.unwrap_or_else(|| DEFAULT_FORMAT.to_string());
        let spec = Spec {
            title: "Date Time (customized)",
            size: (420, 140),
            ctls: vec![
                ctl(100, Kind::Label, "Format: yyyy MM dd HH mm ss tt dddd MMMM  ('quoted text' is kept as is)", 14, 12, 392, 34),
                ctl(FORMAT, Kind::Edit, &current, 14, 52, 392, 24),
            ],
            ok: "Insert",
            buttons: None,
            on_change: None,
            on_apply: None,
        };
        self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => {
                    let format = values.text(FORMAT).trim().to_string();
                    if format.is_empty() {
                        return;
                    }
                    host.close(app, window, cx);
                    app.native_insert_date(id, revision, format, window, cx);
                }
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        );
    }

    fn native_insert_date(&mut self, id: u64, revision: u64, format: String, window: &mut Window, cx: &mut Context<Self>) {
        let found = self.pages.iter().find_map(|page| match page {
            Page::Document(doc) if doc.id == id => Some(doc.editor.clone()),
            _ => None,
        });
        let state = found.as_ref().map(|editor| editor.read_with(cx, |editor, _| (editor.model.is_read_only(), editor.model.revision())));
        if let Some(message) = refusal(state, revision) {
            return self.report(message, cx);
        }
        let Some(editor) = found else { return };
        let text = format_date_time(&format, &local_time());
        if let Err(error) = editor.update(cx, |editor, cx| editor.insert_text(&text, window, cx)) {
            return self.report(format!("Cannot insert the date: {error}"), cx);
        }
        if let Some(hosted) = self.native.as_mut() {
            hosted.date_format = format;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_closed_read_only_and_changed_documents() {
        assert!(refusal(None, 3).is_some());
        assert!(refusal(Some((true, 3)), 3).is_some());
        assert!(refusal(Some((false, 4)), 3).is_some());
        assert_eq!(refusal(Some((false, 3)), 3), None);
    }

    #[test]
    fn default_format_renders_a_timestamp() {
        let text = format_date_time(DEFAULT_FORMAT, &local_time());
        assert_eq!(text.len(), 19);
    }
}
