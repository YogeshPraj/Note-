//! Text the commands insert or delete through the model, inside the approved document and line limits. Typing and IME
//! composition belong to the editing surface (see `bridge.rs`).
use super::{Editor, Model};
use gpui_kit::Context;
use std::io;

impl Editor {
    pub(super) fn checked_replace(&mut self, text: &str) -> io::Result<()> {
        if self.model.has_extras() || self.model.is_overtype() {
            let edits = self.model.selection_edits(Some(text), false);
            super::limits::check_batch(&self.model, &edits)?;
            return self.model.apply_at_carets(edits);
        }
        let text = self.model.normalized_input(text);
        super::limits::check_replacement(&self.model, &self.model.selection(), &text)?;
        self.model.replace_exact(self.model.selection(), &text)
    }

    pub(super) fn checked_delete(&mut self, backward: bool) -> io::Result<()> {
        if self.model.has_extras() {
            let edits = self.model.selection_edits(None, backward);
            super::limits::check_batch(&self.model, &edits)?;
            return self.model.apply_at_carets(edits);
        }
        delete(&mut self.model, backward)
    }

    pub(super) fn paste_text(&mut self, cx: &mut Context<Self>) -> io::Result<()> {
        let item = cx.read_from_clipboard().ok_or_else(|| io::Error::other("The clipboard is empty or unavailable."))?;
        let text = item.text().ok_or_else(|| io::Error::other("The clipboard does not contain text."))?;
        self.detect_language_of(&text);
        self.checked_replace(&text)
    }
}

fn delete(model: &mut Model, backward: bool) -> io::Result<()> {
    let original = model.selection();
    let (anchor, head) = if model.selection_reversed() { (original.end, original.start) } else { (original.start, original.end) };
    if original.is_empty() {
        model.move_cursor(if backward { super::model::Movement::Left } else { super::model::Movement::Right }, true);
    }
    let range = model.selection();
    model.set_selection(anchor, head)?;
    super::limits::check_replacement(model, &range, "")?;
    model.delete(backward)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deleting_a_newline_cannot_exceed_the_approved_line_limit() {
        let text = "a".repeat(65536) + "\r\nb";
        let mut model = Model::new(&text);
        model.set_selection(65536, 65536).unwrap();
        assert!(delete(&mut model, false).is_err());
        assert_eq!(model.text(), text);
        assert_eq!(model.selection(), 65536..65536);
        assert!(!model.can_undo());
    }
}
