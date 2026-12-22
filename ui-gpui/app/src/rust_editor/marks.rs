//! Bookmarks, brace matching, begin/end selection and positional APIs the application drives from its dialogs.
use super::{Editor, limits, model::Position};
use notepp_core::commands as c;
use std::io;

pub(super) const MARK_COMMANDS: &[usize] = &[
    c::ID_BM_TOGGLE,
    c::ID_BM_NEXT,
    c::ID_BM_PREV,
    c::ID_BM_CLEAR,
    c::ID_BM_CUT,
    c::ID_BM_COPY,
    c::ID_BM_PASTE,
    c::ID_BM_DELETE,
    c::ID_BM_DELETE_UNMARKED,
    c::ID_BM_INVERT,
    c::ID_BRACE_GOTO,
    c::ID_BRACE_SEL,
    c::ID_BEGIN_END_SEL,
];

const OPEN: &str = "([{";
const CLOSE: &str = ")]}";

/// Position of the brace matching the one at or just before `at`, with the position of that brace itself.
pub(super) fn matching_brace(lines: &[String], at: Position) -> Option<(Position, Position)> {
    let chars: Vec<char> = lines.get(at.line)?.chars().collect();
    let pick = [Some(at.column), at.column.checked_sub(1)].into_iter().flatten().find(|column| chars.get(*column).is_some_and(|c| is_brace(*c)))?;
    let brace = chars[pick];
    let (forward, partner) = match OPEN.find(brace) {
        Some(index) => (true, CLOSE.chars().nth(index)?),
        None => (false, OPEN.chars().nth(CLOSE.find(brace)?)?),
    };
    let (mut depth, mut line, mut column) = (0usize, at.line, pick);
    loop {
        let row: Vec<char> = if line == at.line { chars.clone() } else { lines.get(line)?.chars().collect() };
        let range: Box<dyn Iterator<Item = usize>> = match (forward, line == at.line) {
            (true, true) => Box::new(column..row.len()),
            (true, false) => Box::new(0..row.len()),
            (false, true) => Box::new((0..=column).rev()),
            (false, false) => Box::new((0..row.len()).rev()),
        };
        for index in range {
            match row[index] {
                c if c == brace => depth += 1,
                c if c == partner => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((Position::new(at.line, pick), Position::new(line, index)));
                    }
                }
                _ => {}
            }
        }
        line = if forward { line + 1 } else { line.checked_sub(1)? };
        column = 0;
    }
}

fn is_brace(c: char) -> bool {
    OPEN.contains(c) || CLOSE.contains(c)
}

impl Editor {
    pub(super) fn mark_command(&mut self, id: usize, window: &gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) -> io::Result<()> {
        let line = self.model.caret_position().line;
        match id {
            c::ID_BM_TOGGLE => {
                self.model.toggle_bookmark(line);
                Ok(())
            }
            c::ID_BM_NEXT | c::ID_BM_PREV => {
                let target = self.model.next_bookmark(line, id == c::ID_BM_NEXT).ok_or_else(|| io::Error::other("There are no bookmarks."))?;
                self.model.goto_position(Position::new(target, 0), false)
            }
            c::ID_BM_CLEAR => {
                self.model.clear_bookmarks();
                Ok(())
            }
            c::ID_BM_INVERT => {
                let all: Vec<usize> = (0..self.model.line_count()).filter(|line| !self.model.has_bookmark(*line)).collect();
                self.model.set_bookmarks(all);
                Ok(())
            }
            c::ID_BM_CUT | c::ID_BM_COPY => self.copy_marked(id == c::ID_BM_CUT, window),
            c::ID_BM_PASTE => self.paste_marked(cx),
            c::ID_BM_DELETE => self.delete_lines_where(true),
            c::ID_BM_DELETE_UNMARKED => self.delete_lines_where(false),
            c::ID_BRACE_GOTO | c::ID_BRACE_SEL => self.brace(id == c::ID_BRACE_SEL),
            _ => self.begin_end_select(),
        }
    }

    fn marked_text(&self) -> io::Result<String> {
        let mut text = String::new();
        for line in self.model.bookmarks() {
            text.push_str(&self.model.text_in(self.model.line_start(line)?..self.model.line_after(line)?)?);
        }
        if text.is_empty() { Err(io::Error::other("There are no bookmarked lines.")) } else { Ok(text) }
    }

    fn copy_marked(&mut self, cut: bool, window: &gpui_kit::Window) -> io::Result<()> {
        if cut && self.model.is_read_only() {
            return Err(io::Error::other("The document is read-only."));
        }
        let text = self.marked_text()?;
        crate::platform::clipboard::owner(window).and_then(|owner| crate::platform::clipboard::copy_text(owner, &text))?;
        if cut { self.delete_lines_where(true) } else { Ok(()) }
    }

    /// Delete the bookmarked (or all other) lines as one undoable edit; bookmarks are cleared with them.
    fn delete_lines_where(&mut self, marked: bool) -> io::Result<()> {
        let mut edits = Vec::new();
        for line in (0..self.model.line_count()).filter(|line| self.model.has_bookmark(*line) == marked) {
            edits.push((self.model.line_start(line)?..self.model.line_after(line)?, String::new()));
        }
        if edits.is_empty() {
            return Err(io::Error::other("Nothing to delete."));
        }
        let keep: Vec<usize> = if marked { Vec::new() } else { self.model.bookmarks() };
        self.model.replace_all(edits)?;
        let remaining: Vec<usize> = (0..keep.len()).collect();
        self.model.set_bookmarks(remaining);
        self.model.goto_position(Position::new(0, 0), false)
    }

    fn paste_marked(&mut self, cx: &mut gpui_kit::Context<Self>) -> io::Result<()> {
        let text = cx.read_from_clipboard().and_then(|item| item.text()).ok_or_else(|| io::Error::other("The clipboard does not contain text."))?;
        let text = self.model.normalized_input(text.trim_end_matches(['\r', '\n']));
        let edits: Vec<_> = self
            .model
            .bookmarks()
            .into_iter()
            .map(|line| Ok((self.model.line_start(line)?..self.model.line_end(line)?, text.clone())))
            .collect::<io::Result<_>>()?;
        if edits.is_empty() {
            return Err(io::Error::other("There are no bookmarked lines."));
        }
        limits::check_batch(&self.model, &edits)?;
        let marks = self.model.bookmarks();
        self.model.replace_all(edits)?;
        self.model.set_bookmarks(marks);
        Ok(())
    }

    fn brace(&mut self, select: bool) -> io::Result<()> {
        let (from, to) = matching_brace(self.model.lines(), self.model.caret_position()).ok_or_else(|| io::Error::other("No matching brace."))?;
        if select {
            let (low, high) = if from <= to { (from, Position::new(to.line, to.column + 1)) } else { (to, Position::new(from.line, from.column + 1)) };
            self.model.select_positions(low, high)
        } else {
            self.model.goto_position(to, false)
        }
    }

    /// First call remembers the caret; the second selects from it to the caret.
    fn begin_end_select(&mut self) -> io::Result<()> {
        match self.state.anchor.take() {
            None => {
                self.state.anchor = Some(self.model.cursor());
                Err(io::Error::other("Selection start set; run the command again at the end."))
            }
            Some(start) => {
                let end = self.model.cursor();
                self.model.set_selection(start.min(self.model.len()), end)
            }
        }
    }

    /// Finish pending composition before the application edits the model directly.
    ///
    /// # Errors
    /// Fails while a document operation is in progress.
    pub(crate) fn prepare_external_edit(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> io::Result<()> {
        if self.busy {
            return Err(io::Error::other("A document operation is in progress."));
        }
        Ok(())
    }

    /// Highlight byte ranges of the current text; an empty list clears them and any edit drops them.
    pub(crate) fn set_search_marks(&mut self, marks: Vec<std::ops::Range<usize>>, cx: &mut gpui_kit::Context<Self>) {
        self.state.marks = (self.model.revision(), marks);
        cx.notify();
    }

    /// The Mark highlights shown now, for Copy Marked Text and for adding marks to them.
    pub(crate) fn marked_ranges(&self) -> Vec<std::ops::Range<usize>> {
        self.search_marks().to_vec()
    }

    /// Search highlights valid for the current revision.
    pub(super) fn search_marks(&self) -> &[std::ops::Range<usize>] {
        if self.state.marks.0 == self.model.revision() { &self.state.marks.1 } else { &[] }
    }

    /// Go to a 1-based line, and optionally 1-based column.
    ///
    /// # Errors
    /// Returns `InvalidInput` when the line does not exist.
    pub(crate) fn goto_line(&mut self, line: usize, column: Option<usize>, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) -> io::Result<()> {
        let index =
            line.checked_sub(1).filter(|index| *index < self.model.line_count()).ok_or_else(|| io::Error::other("The line is outside the document."))?;
        let width = self.model.lines()[index].chars().count();
        self.model.goto_position(Position::new(index, column.map_or(0, |column| column.saturating_sub(1)).min(width)), false)?;
        self.changed(window, cx);
        Ok(())
    }

    /// Insert text such as a formatted date at every caret as one undoable edit.
    ///
    /// # Errors
    /// Fails for read-only documents, size and line limits.
    pub(crate) fn insert_text(&mut self, text: &str, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) -> io::Result<()> {
        let edits = self.model.selection_edits(Some(text), false);
        limits::check_batch(&self.model, &edits)?;
        self.model.apply_at_carets(edits)?;
        self.changed(window, cx);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.split('\n').map(str::to_owned).collect()
    }

    #[test]
    fn braces_match_across_lines_and_nesting_in_both_directions() {
        let doc = lines("f(a(b),\n c)");
        assert_eq!(matching_brace(&doc, Position::new(0, 1)).map(|pair| pair.1), Some(Position::new(1, 2)));
        assert_eq!(matching_brace(&doc, Position::new(1, 3)).map(|pair| pair.1), Some(Position::new(0, 1)));
        assert_eq!(matching_brace(&doc, Position::new(0, 3)).map(|pair| pair.1), Some(Position::new(0, 5)));
        assert_eq!(matching_brace(&lines("(("), Position::new(0, 0)), None);
        assert_eq!(matching_brace(&lines("abc"), Position::new(0, 1)), None);
    }
}
