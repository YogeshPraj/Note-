//! Search > Go To Line: ask for a 1-based line and an optional 1-based column, then move the caret of the document the dialog was opened for.
use gpui_kit::{Context, Window};
use notepp_ui_gpui::forms::{FormEvent, Kind, Spec, ctl};

use crate::application::{Application, Page};

const LINE: usize = 101;
const COLUMN: usize = 103;

/// The 1-based line and optional column typed by the user.
///
/// # Errors
/// A text that is not a positive whole number, or a line beyond `lines`.
fn parse_target(line: &str, column: &str, lines: usize) -> Result<(usize, Option<usize>), String> {
    let number =
        |text: &str, what: &str| text.trim().parse::<usize>().ok().filter(|n| *n >= 1).ok_or_else(|| format!("The {what} must be a whole number from 1."));
    let line = number(line, "line")?;
    if line > lines {
        return Err(format!("The document has {lines} line(s); the line must be from 1 to {lines}."));
    }
    let column = if column.trim().is_empty() { None } else { Some(number(column, "column")?) };
    Ok((line, column))
}

impl Application {
    pub(super) fn native_goto(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Page::Document(doc)) = self.pages.get(self.active) else { return };
        let (id, editor) = (doc.id, doc.editor.clone());
        let lines = editor.read_with(cx, |editor, _| editor.model.line_count().max(1));
        let prompt = format!("Line number (1 - {lines}):");
        let spec = Spec {
            title: "Go To Line",
            size: (300, 170),
            ctls: vec![
                ctl(100, Kind::Label, &prompt, 14, 12, 272, 20),
                ctl(LINE, Kind::Number(Some(1), i32::try_from(lines).ok()), "", 14, 34, 272, 24),
                ctl(102, Kind::Label, "Column (optional):", 14, 64, 272, 20),
                ctl(COLUMN, Kind::Number(Some(1), None), "", 14, 86, 272, 24),
            ],
            ok: "Go",
            buttons: None,
            on_change: None,
            on_apply: None,
        };
        self.open_form(
            spec,
            None,
            move |app, host, event, window, cx| match event {
                FormEvent::Applied(values) => match parse_target(values.text(LINE), values.text(COLUMN), lines) {
                    Ok((line, column)) => {
                        host.close(app, window, cx);
                        app.native_goto_to(id, line, column, window, cx);
                    }
                    Err(message) => app.report(message, cx),
                },
                FormEvent::Cancelled => host.close(app, window, cx),
                FormEvent::Changed(_) => {}
            },
            window,
            cx,
        );
    }

    /// The editor itself refuses a line that no longer exists (the document may have shrunk while the form was open).
    fn native_goto_to(&mut self, id: u64, line: usize, column: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.pages.iter().find_map(|page| match page {
            Page::Document(doc) if doc.id == id => Some(doc.editor.clone()),
            _ => None,
        });
        let Some(editor) = editor else { return self.report("The document was closed; the caret was not moved.", cx) };
        if let Err(error) = editor.update(cx, |editor, cx| editor.goto_line(line, column, window, cx)) {
            self.report(format!("Cannot go to line {line}: {error}"), cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_one_based_line_and_optional_column() {
        assert_eq!(parse_target(" 3 ", "", 10), Ok((3, None)));
        assert_eq!(parse_target("10", "7", 10), Ok((10, Some(7))));
    }

    #[test]
    fn refuses_zero_text_and_lines_past_the_end_without_clamping() {
        assert!(parse_target("0", "", 10).is_err());
        assert!(parse_target("x", "", 10).is_err());
        assert!(parse_target("11", "", 10).is_err());
        assert!(parse_target("2", "0", 10).is_err());
        assert!(parse_target("2", "-1", 10).is_err());
    }
}
