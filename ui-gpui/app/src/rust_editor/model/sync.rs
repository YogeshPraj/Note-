//! Keeping the model equal to the text the on-screen editor holds. The editing surface (GPUI Component's code editor)
//! owns typing and undo; after each of its changes the model takes the same text, as one exact replacement when it can,
//! so selections, bookmarks and Style Token ranges move with the edit.

use std::hash::{Hash as _, Hasher as _};

use super::Model;

/// The text's fingerprint, to tell whether it is back to what was saved.
pub(super) fn fingerprint(text: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// The bytes `old` and `new` share at their start and at their end (not overlapping), on character boundaries.
pub(crate) fn common_ends(old: &str, new: &str) -> (usize, usize) {
    let mut prefix = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(prefix) || !new.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let room = old.len().min(new.len()) - prefix;
    let mut suffix = old.bytes().rev().zip(new.bytes().rev()).take(room).take_while(|(a, b)| a == b).count();
    while !old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix) {
        suffix -= 1;
    }
    (prefix, suffix)
}

/// [`common_ends`], with a pure insertion moved to end at `caret` when the text allows it there too.
fn placed(old: &str, new: &str, caret: Option<usize>) -> (usize, usize) {
    let (prefix, suffix) = common_ends(old, new);
    let inserted = new.len().saturating_sub(old.len());
    let fits = |start: usize, end: usize| new.get(..start) == old.get(..start) && new.get(end..) == old.get(start..);
    match caret.and_then(|end| end.checked_sub(inserted).map(|start| (start, end))) {
        Some((start, end)) if prefix + suffix == old.len() && inserted > 0 && start != prefix && fits(start, end) => (start, old.len() - start),
        _ => (prefix, suffix),
    }
}

impl Model {
    /// Take `text` from the editing surface. True when the model then holds different text, which the surface must
    /// take back: the surface types and pastes bare `\n` line breaks, and a document with `\r\n` (or `\r`) breaks gets
    /// its own instead, as typing in it always did. An insertion holding a `\r` (an undo restoring original lines) is
    /// kept exactly. `caret` is where the surface's caret is now: after typing it ends what was typed, which places an
    /// insertion the text alone cannot (an `a` typed before `abc`).
    pub fn sync_from(&mut self, text: &str, caret: Option<usize>) -> bool {
        let old = self.text();
        if old == text {
            return false;
        }
        let (prefix, suffix) = placed(&old, text, caret);
        let typed = &text[prefix..text.len() - suffix];
        let inserted = if self.eol != "\n" && typed.contains('\n') && !typed.contains('\r') { typed.replace('\n', &self.eol) } else { typed.to_owned() };
        let mut end = old.len() - suffix;
        if self.overtype && end == prefix && !inserted.is_empty() && !inserted.contains(['\r', '\n']) {
            // Overtype: what was typed replaces as many characters after it, up to the end of the line.
            let after = old[end..].char_indices().take_while(|(_, ch)| !matches!(ch, '\r' | '\n')).nth(inserted.chars().count());
            end = after.map_or_else(|| end + old[end..].find(['\r', '\n']).unwrap_or(old.len() - end), |(at, _)| end + at);
        }
        let read_only = self.read_only;
        // The surface decided the edit was allowed; the model follows it whatever its own state.
        self.read_only = false;
        let wanted = format!("{}{inserted}{}", &old[..prefix], &old[end..]);
        let applied = self.replace_exact(prefix..end, &inserted).is_ok() && self.text() == wanted;
        self.read_only = read_only;
        if !applied {
            self.rebuild(&wanted);
        }
        let now = self.text();
        if self.saved_fingerprint == Some(fingerprint(&now)) {
            self.saved_state = Some(self.state);
        }
        now != text
    }

    /// Start again from `text`, keeping the document's settings; history, bookmarks and styles start empty.
    fn rebuild(&mut self, text: &str) {
        let mut fresh = Model::new(text);
        fresh.read_only = self.read_only;
        fresh.overtype = self.overtype;
        fresh.saved_fingerprint = self.saved_fingerprint;
        fresh.saved_state = None;
        fresh.revision = self.revision + 1;
        fresh.next_state = self.next_state + 1;
        fresh.state = fresh.next_state;
        *self = fresh;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overtype_replaces_as_many_characters_up_to_the_line_end() {
        let mut model = Model::new("abc\r\nd");
        model.set_overtype(true);
        assert!(model.sync_from("XYabc\r\nd", None), "the surface must take the overtyped text");
        assert_eq!(model.text(), "XYc\r\nd");
        assert!(!model.sync_from("XYcZ\r\nd", None));
        assert_eq!(model.text(), "XYcZ\r\nd", "nothing to replace at the end of the line");
        model.undo().unwrap();
        assert_eq!(model.text(), "XYc\r\nd");
    }

    #[test]
    fn an_insertion_is_placed_where_the_caret_ended_it() {
        let mut model = Model::new("abc");
        model.set_overtype(true);
        assert!(model.sync_from("aabc", Some(1)), "an `a` typed over the `a` leaves `abc`, which the surface takes");
        assert_eq!(model.text(), "abc");
        assert_eq!(placed("abc", "abbc", Some(2)), (1, 2));
        assert_eq!(placed("abc", "abbc", Some(3)), (2, 1));
        assert_eq!(placed("abc", "abbc", Some(0)), (2, 1), "a caret that cannot end the insertion is ignored");
    }

    #[test]
    fn ends_stay_on_character_boundaries() {
        assert_eq!(common_ends("abc", "abXc"), (2, 1));
        assert_eq!(common_ends("h\u{e9}", "h\u{e8}"), (1, 0), "never inside a character");
        assert_eq!(common_ends("aaa", "aa"), (2, 0), "prefix and suffix never overlap");
        assert_eq!(common_ends("", "x"), (0, 0));
    }

    #[test]
    fn typing_follows_as_one_edit_and_keeps_separators() {
        let mut model = Model::new("one\r\ntwo\nthree");
        assert!(!model.sync_from("one\r\ntwo!\nthree", None));
        assert_eq!(model.text(), "one\r\ntwo!\nthree");
        assert!(model.is_dirty());
        assert!(model.can_undo(), "the edit is in the model's history like any other");
    }

    #[test]
    fn a_line_break_typed_in_a_crlf_document_is_a_crlf() {
        let mut model = Model::new("one\r\ntwo");
        assert!(model.sync_from("one\n    \r\ntwo", None), "the surface must take the corrected text back");
        assert_eq!(model.text(), "one\r\n    \r\ntwo");
        let mut unix = Model::new("one\ntwo");
        assert!(!unix.sync_from("one\n\ntwo", None));
        let mut restored = Model::new("a\r\nb");
        assert!(!restored.sync_from("a\r\nx\ny\r\nb", None), "text with \\r in it is kept exactly");
    }

    #[test]
    fn back_to_the_saved_text_is_not_dirty() {
        let mut model = Model::new("abc");
        model.mark_saved();
        model.sync_from("abcd", None);
        assert!(model.is_dirty());
        model.sync_from("abc", None);
        assert!(!model.is_dirty(), "undo on the surface brought the saved text back");
    }

    #[test]
    fn an_edit_the_model_refuses_still_ends_in_the_same_text() {
        let mut model = Model::new("a\r\nb");
        model.set_read_only(true);
        model.sync_from("a\rX\nb", None);
        assert_eq!(model.text(), "a\rX\nb");
        assert!(model.is_read_only(), "the document's settings survive a rebuild");
    }
}
