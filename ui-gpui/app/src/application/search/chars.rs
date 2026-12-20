//! Find Characters in Range: select the next character whose code point lies in a range (non-ASCII, ASCII or a custom
//! decimal / `0x` hex range), like the original dialog. The scan runs on a worker over a snapshot; a result is applied
//! only while the document is still the same revision.
use super::{error::SearchError, ops::select_range};
use crate::application::Application;
use gpui_kit::{Context, Entity, Window};
use notepp_core::search::find_char_in_range;
use notepp_ui_gpui::forms::{Form, FormEvent, Kind, Spec, Values, ctl};
use std::ops::RangeInclusive;

const NON_ASCII: usize = 100;
const ASCII: usize = 101;
const MY_RANGE: usize = 102;
const FROM: usize = 103;
const TO: usize = 104;
const UP: usize = 121;
const DOWN: usize = 122;
const WRAP: usize = 123;
const STATUS: usize = 130;

/// A decimal number, or hex with a `0x` prefix.
pub(super) fn number(text: &str) -> Option<u32> {
    let text = text.trim();
    match text.strip_prefix("0x").or_else(|| text.strip_prefix("0X")) {
        Some(hex) => u32::from_str_radix(hex, 16).ok(),
        None => text.parse().ok(),
    }
}

/// The code point range the dialog describes, `None` for an invalid custom range.
pub(super) fn code_range(non_ascii: bool, ascii: bool, from: &str, to: &str) -> Option<RangeInclusive<u32>> {
    if non_ascii {
        Some(0x80..=u32::MAX)
    } else if ascii {
        Some(0x00..=0x7F)
    } else {
        match (number(from), number(to)) {
            (Some(lo), Some(hi)) if lo <= hi => Some(lo..=hi),
            _ => None,
        }
    }
}

fn spec() -> Spec<'static> {
    Spec {
        title: "Find characters in range",
        size: (360, 270),
        ctls: vec![
            ctl(110, Kind::Group, "Search mode", 12, 8, 336, 118),
            ctl(NON_ASCII, Kind::Radio(true), "&Non-ASCII characters (128 - 255 and above)", 26, 28, 310, 20),
            ctl(ASCII, Kind::Radio(false), "&ASCII characters (0 - 127)", 26, 52, 310, 20),
            ctl(MY_RANGE, Kind::Radio(false), "&My range:", 26, 80, 90, 20),
            ctl(FROM, Kind::Edit, "0", 120, 78, 60, 22),
            ctl(111, Kind::Label, "to", 188, 81, 16, 18),
            ctl(TO, Kind::Edit, "255", 208, 78, 60, 22),
            ctl(112, Kind::Label, "(decimal, or 0x for hex)", 26, 102, 250, 18),
            ctl(120, Kind::Group, "Direction", 12, 132, 336, 48),
            ctl(UP, Kind::Radio(true), "&Up", 26, 150, 80, 20),
            ctl(DOWN, Kind::Radio(false), "&Down", 120, 150, 80, 20),
            ctl(WRAP, Kind::Check, "&Wrap around", 26, 188, 200, 20),
            ctl(STATUS, Kind::Label, "", 12, 214, 336, 18),
        ],
        ok: "Find",
        buttons: None,
        on_change: None,
        on_apply: None,
    }
}

impl Application {
    /// `ID_FIND_CHARS`: opens the dialog; Find selects the next match and keeps the dialog open, as the original does.
    pub(super) fn search_chars(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.document().is_none() {
            self.report(SearchError::NoDocument, cx);
            return;
        }
        let host = self.open_form(
            spec(),
            None,
            |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => app.chars_find(&host.form, values, window, cx),
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(_) => {
                    host.form.update(cx, |form, cx| {
                        let mine = form.checked(MY_RANGE).unwrap_or(false);
                        for id in [FROM, TO] {
                            if let Err(error) = form.set_enabled(id, mine, cx) {
                                eprintln!("Find characters: {error}");
                            }
                        }
                    });
                }
            },
            window,
            cx,
        );
        if let Some(host) = host {
            host.form.update(cx, |form, cx| {
                for id in [DOWN, WRAP] {
                    if let Err(error) = form.set_checked(id, true, cx) {
                        eprintln!("Find characters: {error}");
                    }
                }
                for id in [FROM, TO] {
                    if let Err(error) = form.set_enabled(id, false, cx) {
                        eprintln!("Find characters: {error}");
                    }
                }
            });
        }
    }

    fn chars_status(form: &Entity<Form>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        form.update(cx, |form, cx| {
            if let Err(error) = form.set_text(STATUS, text, window, cx) {
                eprintln!("Find characters: {error}");
            }
        });
    }

    fn chars_find(&mut self, form: &Entity<Form>, values: &Values, window: &mut Window, cx: &mut Context<Self>) {
        let Some(range) = code_range(values.checked(NON_ASCII), values.checked(ASCII), values.text(FROM), values.text(TO)) else {
            Self::chars_status(form, "Enter a valid range, e.g. 0 to 255", window, cx);
            return;
        };
        let (forward, wrap) = (values.checked(DOWN), values.checked(WRAP));
        let Some(doc) = self.document() else {
            Self::chars_status(form, "There is no document to search.", window, cx);
            return;
        };
        let (id, editor) = (doc.id, doc.editor.clone());
        let (revision, selection, text) = editor.read_with(cx, |editor, _| (editor.model.revision(), editor.model.selection(), editor.model.text()));
        let from = if forward { selection.end } else { selection.start };
        let form = form.clone();
        self.spawn_job(
            move || find_char_in_range(&text, *range.start(), *range.end(), from, forward, wrap),
            move |app, found, window, cx| {
                let current = app.document().filter(|doc| doc.id == id).map(|doc| doc.editor.clone());
                let message = match (current, found) {
                    (Some(editor), Some((start, end))) if editor.read(cx).model.revision() == revision => match select_range(&editor, start..end, window, cx) {
                        Ok(()) => "Found".to_owned(),
                        Err(error) => error.to_string(),
                    },
                    (Some(_), Some(_)) => "The document changed while searching; search again.".to_owned(),
                    (Some(_), None) => "No character in that range".to_owned(),
                    (None, _) => "The document was closed.".to_owned(),
                };
                Self::chars_status(&form, &message, window, cx);
            },
            window,
            cx,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_accept_decimal_and_hex() {
        assert_eq!(number(" 255 "), Some(255));
        assert_eq!(number("0x1F600"), Some(0x1F600));
        assert_eq!(number("0xZZ"), None);
        assert_eq!(number("-1"), None);
    }

    #[test]
    fn ranges_follow_the_selected_mode() {
        assert_eq!(code_range(true, false, "", ""), Some(0x80..=u32::MAX));
        assert_eq!(code_range(false, true, "", ""), Some(0..=0x7F));
        assert_eq!(code_range(false, false, "0x41", "90"), Some(0x41..=90));
        assert_eq!(code_range(false, false, "90", "65"), None);
        assert_eq!(code_range(false, false, "a", "9"), None);
    }
}
