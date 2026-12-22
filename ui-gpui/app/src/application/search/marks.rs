//! Mark's options and Copy Marked Text, and handing finished results to the panel.
use super::error::SearchError;
use crate::{
    application::{Application, results::ResultSet},
    rust_editor::Editor,
};
use gpui_kit::{ClipboardItem, Context, Entity};
use std::ops::Range;

/// The 0-based line of each offset in `spans`, which are sorted; CR LF, LF and a lone CR each end a line.
fn lines_of(text: &str, spans: &[Range<usize>]) -> Vec<usize> {
    let bytes = text.as_bytes();
    let (mut line, mut at, mut lines) = (0, 0, Vec::with_capacity(spans.len()));
    for span in spans {
        while at < span.start.min(bytes.len()) {
            if bytes[at] == b'\n' || (bytes[at] == b'\r' && bytes.get(at + 1) != Some(&b'\n')) {
                line += 1;
            }
            at += 1;
        }
        if lines.last() != Some(&line) {
            lines.push(line);
        }
    }
    lines
}

/// Earlier marks and new ones as one sorted list without repeats.
fn merged(mut old: Vec<Range<usize>>, new: Vec<Range<usize>>) -> Vec<Range<usize>> {
    old.extend(new);
    old.sort_by_key(|range| (range.start, range.end));
    old.dedup();
    old
}

impl Application {
    /// New results become the panel's current list, named by the Find text that produced them.
    pub(super) fn search_show(&mut self, set: ResultSet, cx: &mut Context<Self>) {
        if let Some(view) = &self.search.view {
            view.update(cx, |view, cx| {
                let query = view.opts(cx).find;
                view.set_results(set, query, cx);
            });
        }
    }

    /// Show Mark All's matches, adding to earlier ones unless "Purge for each search" is on, and bookmark their lines
    /// when "Bookmark line" is on. `clear` (Clear Marks) removes every mark.
    pub(super) fn search_mark(&mut self, editor: &Entity<Editor>, spans: Vec<Range<usize>>, clear: bool, cx: &mut Context<Self>) {
        let (purge, bookmark) = self.search.view.as_ref().map_or((true, false), |view| {
            let flags = view.read(cx).settings(cx);
            (flags.purge, flags.bookmark)
        });
        editor.update(cx, |editor, cx| {
            if bookmark && !clear {
                let mut lines = editor.model.bookmarks();
                lines.extend(lines_of(&editor.model.text(), &spans));
                editor.model.set_bookmarks(lines);
            }
            let marks = if clear || purge { spans } else { merged(editor.marked_ranges(), spans) };
            editor.set_search_marks(marks, cx);
        });
    }

    /// Copy Marked Text: every marked piece of the selected document, one per line.
    pub(super) fn search_copy_marked(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.document().map(|doc| doc.editor.clone()) else {
            self.report(SearchError::NoDocument, cx);
            return;
        };
        let (text, eol, marks) = editor.read_with(cx, |editor, _| (editor.model.text(), editor.model.eol().to_owned(), editor.marked_ranges()));
        let pieces: Vec<&str> = marks.iter().filter_map(|range| text.get(range.clone())).collect();
        if pieces.is_empty() {
            self.search_say("Nothing is marked; run Mark All first.", cx);
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(pieces.join(&eol)));
        self.search_say(format!("Copied {} marked pieces.", pieces.len()), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marked_offsets_map_to_lines_once_each() {
        let text = "a\r\nb x x\rc\nd";
        assert_eq!(lines_of(text, &[0..1, 5..6, 7..8, 9..10, 11..12]), vec![0, 1, 2, 3]);
    }

    #[test]
    fn marks_add_up_without_repeats() {
        assert_eq!(merged(vec![4..5, 0..1], vec![0..1, 2..3]), vec![0..1, 2..3, 4..5]);
    }
}
