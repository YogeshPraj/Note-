//! OS UTF-16 input and IME transactions over the sole extracted UTF-8 model.
use super::{Editor, Model};
use gpui_kit::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window};
use std::{io, ops::Range};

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

    fn bytes_for_utf16(&self, range: Range<usize>) -> io::Result<Range<usize>> {
        if range.start > range.end {
            return Err(io::Error::other("Reversed OS input range."));
        }
        Ok(self.model.offset_from_utf16(range.start)?..self.model.offset_from_utf16(range.end)?)
    }

    fn to_utf16(&self, range: Range<usize>) -> io::Result<Range<usize>> {
        Ok(self.model.offset_to_utf16(range.start)?..self.model.offset_to_utf16(range.end)?)
    }

    pub(super) fn finish_composition(&mut self) {
        finish(&mut self.model, &mut self.marked);
    }

    fn replace_input(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        marked: bool,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = if self.busy {
            Err(io::Error::other("A document operation is in progress."))
        } else {
            apply_input(&mut self.model, &mut self.marked, range, text, marked, selected)
        };
        if let Err(error) = result {
            Self::error(error, cx);
        }
        self.changed(window, cx);
    }

    pub(super) fn paste_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            if let Some(text) = item.text() {
                self.detect_language_of(&text);
                self.replace_input(None, &text, false, None, window, cx);
            } else {
                Self::error("The clipboard does not contain text.", cx);
            }
        } else {
            Self::error("The clipboard is empty or unavailable.", cx);
        }
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(&mut self, range: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        match self.bytes_for_utf16(range.clone()) {
            Ok(bytes) => {
                *actual = Some(range);
                Some(self.model.text()[bytes].to_owned())
            }
            Err(error) => {
                Self::error(error, cx);
                None
            }
        }
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, cx: &mut Context<Self>) -> Option<UTF16Selection> {
        match self.to_utf16(self.model.selection()) {
            Ok(range) => Some(UTF16Selection { range, reversed: self.model.selection_reversed() }),
            Err(error) => {
                Self::error(error, cx);
                None
            }
        }
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.clone().and_then(|range| self.to_utf16(range).ok())
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finish_composition();
        self.changed(window, cx);
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_input(range, text, false, None, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.replace_input(range, text, true, selected, window, cx);
    }

    fn bounds_for_range(&mut self, range: Range<usize>, _: Bounds<Pixels>, _: &mut Window, cx: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        match self.bytes_for_utf16(range) {
            Ok(range) => self.range_bounds(range),
            Err(error) => {
                Self::error(error, cx);
                None
            }
        }
    }

    fn character_index_for_point(&mut self, point: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) -> Option<usize> {
        let byte = self.point_offset(point)?;
        match self.model.offset_to_utf16(byte) {
            Ok(units) => Some(units),
            Err(error) => {
                Self::error(error, cx);
                None
            }
        }
    }

    fn text_length_utf16(&mut self, _: &mut Window, cx: &mut Context<Self>) -> Option<usize> {
        match self.model.offset_to_utf16(self.model.len()) {
            Ok(units) => Some(units),
            Err(error) => {
                Self::error(error, cx);
                None
            }
        }
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        match self.bytes_for_utf16(range).and_then(|range| self.model.set_selection(range.start, range.end)) {
            Ok(()) => {
                window.notify_text_selection_changed(&self.focus);
                self.reveal_cursor();
                cx.notify();
            }
            Err(error) => Self::error(error, cx),
        }
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        !self.busy && !self.model.is_read_only()
    }
}

fn finish(model: &mut Model, marked: &mut Option<Range<usize>>) {
    if marked.take().is_some() {
        model.end_transaction();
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

fn apply_input(
    model: &mut Model,
    marked_range: &mut Option<Range<usize>>,
    range: Option<Range<usize>>,
    text: &str,
    marked: bool,
    selected: Option<Range<usize>>,
) -> io::Result<()> {
    if model.is_read_only() {
        return Err(io::Error::other("The document is read-only."));
    }
    if !marked && range.is_none() && marked_range.is_none() && (model.has_extras() || model.is_overtype()) {
        let edits = model.selection_edits(Some(text), false);
        super::limits::check_batch(model, &edits)?;
        return model.apply_at_carets(edits);
    }
    let range = range
        .map(|range| {
            if range.start > range.end {
                return Err(io::Error::other("Reversed OS input range."));
            }
            Ok(model.offset_from_utf16(range.start)?..model.offset_from_utf16(range.end)?)
        })
        .transpose()?
        .or_else(|| marked_range.clone())
        .unwrap_or_else(|| model.selection());
    let selected = selected.map(|range| selected_bytes(text, range)).transpose()?;
    let normalized = model.normalized_input(text);
    super::limits::check_replacement(model, &range, &normalized)?;
    if marked {
        check_composition_edges(model, &range, &normalized)?;
    }
    let start = range.start;
    let newly_marked = marked && marked_range.is_none();
    if newly_marked {
        model.begin_transaction();
    }
    if let Err(error) = model.replace_exact(range, &normalized) {
        if newly_marked {
            model.end_transaction();
        }
        return Err(error);
    }
    let end = model.cursor();
    if marked && !text.is_empty() {
        *marked_range = Some(start..end);
        if let Some(selected) = selected {
            // Input EOLs normalize on insertion; calculate selection in the resulting document's UTF-16 space.
            let prefix = model.offset_to_utf16(start)?;
            let normalized_units = |part: &str| part.replace("\r\n", "\n").replace('\r', "\n").replace('\n', model.eol()).encode_utf16().count();
            let first = model.offset_from_utf16(prefix + normalized_units(&text[..selected.start]))?;
            let last = model.offset_from_utf16(prefix + normalized_units(&text[..selected.end]))?;
            model.set_selection(first, last)?;
        }
    } else {
        finish(model, marked_range);
        if newly_marked {
            model.end_transaction();
        }
    }
    Ok(())
}

fn check_composition_edges(model: &Model, range: &Range<usize>, text: &str) -> io::Result<()> {
    if !text.is_empty() && !text.starts_with('\n') && !text.ends_with('\r') {
        return Ok(());
    }
    let original = model.text();
    let left_cr = original[..range.start].ends_with('\r');
    let right_lf = original[range.end..].starts_with('\n');
    if (left_cr && text.starts_with('\n')) || (right_lf && text.ends_with('\r')) || (text.is_empty() && left_cr && right_lf) {
        return Err(io::Error::other("IME composition cannot join an existing CR/LF boundary."));
    }
    Ok(())
}

fn selected_bytes(text: &str, range: Range<usize>) -> io::Result<Range<usize>> {
    let offset = |units| {
        let mut count = 0;
        for (byte, ch) in text.char_indices() {
            if count == units {
                return Ok(byte);
            }
            count += ch.len_utf16();
            if count > units {
                return Err(io::Error::other("Composition selection splits a surrogate pair."));
            }
        }
        if count == units { Ok(text.len()) } else { Err(io::Error::other("Composition selection exceeds inserted text.")) }
    };
    if range.start > range.end {
        return Err(io::Error::other("Reversed composition selection."));
    }
    let range = offset(range.start)?..offset(range.end)?;
    for boundary in [range.start, range.end] {
        if boundary > 0 && text.as_bytes().get(boundary - 1) == Some(&b'\r') && text.as_bytes().get(boundary) == Some(&b'\n') {
            return Err(io::Error::other("Composition selection splits CRLF."));
        }
    }
    Ok(range)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composition_selection_uses_utf16_not_bytes() {
        assert_eq!(selected_bytes("é🙂x", 1..3).unwrap(), 2..6);
        assert!(selected_bytes("é🙂x", 2..3).is_err());
        assert!(selected_bytes("é🙂x", 0..8).is_err());
        assert!(selected_bytes("a\r\nb", 2..2).is_err());
    }

    #[test]
    fn repeated_composition_and_commit_form_one_undo_step() {
        let mut model = Model::new("é\r\nx");
        model.set_selection(4, 4).unwrap();
        let mut marked = None;
        apply_input(&mut model, &mut marked, None, "に", true, Some(1..1)).unwrap();
        apply_input(&mut model, &mut marked, None, "日本", true, Some(2..2)).unwrap();
        apply_input(&mut model, &mut marked, None, "日本", false, None).unwrap();
        assert_eq!(model.text(), "é\r\n日本x");
        assert!(marked.is_none());
        model.undo().unwrap();
        assert_eq!(model.text(), "é\r\nx");
        assert!(!model.is_dirty());
        model.redo().unwrap();
        assert_eq!(model.text(), "é\r\n日本x");
    }

    #[test]
    fn invalid_input_and_read_only_preserve_source_and_history() {
        let mut model = Model::new("🙂");
        let mut marked = None;
        assert!(apply_input(&mut model, &mut marked, Some(1..2), "x", false, None).is_err());
        assert!(!model.can_undo());
        model.set_read_only(true);
        assert!(apply_input(&mut model, &mut marked, None, "x", true, None).is_err());
        assert_eq!(model.text(), "🙂");
        assert!(marked.is_none());
        assert!(!model.can_undo());
    }

    #[test]
    fn normalized_input_cannot_exceed_the_document_limit() {
        let text = ("a".repeat(65534) + "\r\n").repeat(128);
        let mut model = Model::new(&text);
        model.set_selection(model.len() - 3, model.len() - 2).unwrap();
        let revision = model.revision();
        assert!(apply_input(&mut model, &mut None, None, "\n", false, None).is_err());
        assert_eq!(model.revision(), revision);
        assert_eq!(model.text(), text);
        assert!(!model.can_undo());
    }

    #[test]
    fn composition_cannot_consume_an_existing_line_ending_by_joining_it() {
        let mut model = Model::new("a\rx\nb");
        let mut marked = None;
        assert!(apply_input(&mut model, &mut marked, Some(3..3), "\n", true, None).is_err());
        assert_eq!(model.text(), "a\rx\nb");
        assert!(marked.is_none());
        assert!(!model.can_undo());
    }

    #[test]
    fn multiline_composition_caret_tracks_normalized_crlf() {
        let mut model = Model::new("a\r\nz");
        model.set_selection(3, 3).unwrap();
        let mut marked = None;
        apply_input(&mut model, &mut marked, None, "é\n🙂", true, Some(2..4)).unwrap();
        assert_eq!(model.text(), "a\r\né\r\n🙂z");
        assert_eq!(model.selected_text(), "🙂");
        finish(&mut model, &mut marked);
        model.undo().unwrap();
        assert_eq!(model.text(), "a\r\nz");
    }

    #[test]
    fn deleting_newline_or_pasting_cannot_exceed_the_approved_line_limit() {
        let text = "a".repeat(65536) + "\r\nb";
        let mut model = Model::new(&text);
        model.set_selection(65536, 65536).unwrap();
        assert!(delete(&mut model, false).is_err());
        assert_eq!(model.text(), text);
        assert_eq!(model.selection(), 65536..65536);
        assert!(apply_input(&mut model, &mut None, None, "x", false, None).is_err());
        assert_eq!(model.text(), text);
        assert!(!model.can_undo());
    }
}
