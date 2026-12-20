//! Line blocks, atomic batch edits, EOL conversion and bookmark lines for the Note++ editing commands.
//! Everything here mutates through `replace_exact`, so each operation is one undoable group.

use super::{Model, Position, Selection, invalid};
use std::{io, ops::Range};

/// Replacements in document byte offsets; they must not overlap.
pub type Edits = Vec<(Range<usize>, String)>;

impl Model {
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }

    pub fn caret_position(&self) -> Position {
        self.selection.head
    }

    pub fn selection_positions(&self) -> (Position, Position) {
        (self.selection.start(), self.selection.end())
    }

    /// Byte offset of the first byte of `line`.
    ///
    /// # Errors
    /// Returns `InvalidInput` when the line does not exist.
    pub fn line_start(&self, line: usize) -> io::Result<usize> {
        self.offset_at(Position::new(line, 0))
    }

    /// Byte offset just before the line's separator.
    ///
    /// # Errors
    /// Returns `InvalidInput` when the line does not exist.
    pub fn line_end(&self, line: usize) -> io::Result<usize> {
        let text = self.lines.get(line).ok_or_else(|| invalid("line exceeds document length"))?;
        Ok(self.byte_offset(Position::new(line, 0)) + text.len())
    }

    /// Byte offset after the line's separator (or the end of the last line).
    ///
    /// # Errors
    /// Returns `InvalidInput` when the line does not exist.
    pub fn line_after(&self, line: usize) -> io::Result<usize> {
        Ok(self.line_end(line)? + self.separators.get(line).map_or(0, String::len))
    }

    /// First and last line touched by the selection; a multi-line selection ending at column 0 excludes that line.
    pub fn selected_lines(&self) -> (usize, usize) {
        let (start, end) = self.selection_positions();
        (start.line, if end.line > start.line && end.column == 0 { end.line - 1 } else { end.line })
    }

    /// Exact text of a byte range, original separators included.
    ///
    /// # Errors
    /// Returns `InvalidInput` for reversed ranges or invalid boundaries.
    pub fn text_in(&self, range: Range<usize>) -> io::Result<String> {
        if range.start > range.end {
            return Err(invalid("text range is reversed"));
        }
        Ok(self.text_between(self.position_at(range.start)?, self.position_at(range.end)?))
    }

    /// Move or extend the primary selection to an exact position, dropping secondary selections.
    ///
    /// # Errors
    /// Returns `InvalidInput` when the position does not exist.
    pub fn goto_position(&mut self, position: Position, extend: bool) -> io::Result<()> {
        self.validate_position(position)?;
        self.selection = self.selection.moved(position, extend);
        self.preferred_column = None;
        self.extra.clear();
        Ok(())
    }

    /// Apply non-overlapping replacements as one undo group.
    ///
    /// # Errors
    /// Rejects read-only documents, overlaps and invalid boundaries before changing anything.
    pub fn replace_all(&mut self, mut edits: Edits) -> io::Result<()> {
        self.writable()?;
        edits.sort_by_key(|edit| edit.0.start);
        if edits.windows(2).any(|pair| pair[0].0.end > pair[1].0.start) {
            return Err(invalid("batch edits overlap"));
        }
        for (range, _) in &edits {
            self.validate_range(range)?;
        }
        self.begin_transaction();
        let result = edits.into_iter().rev().try_for_each(|(range, text)| self.replace_exact(range, &text));
        self.end_transaction();
        result
    }

    /// Convert every separator to `eol` as one undoable edit that keeps the selection.
    ///
    /// # Errors
    /// Rejects read-only documents and rejects unknown separators.
    pub fn convert_eol(&mut self, eol: &str) -> io::Result<()> {
        if !matches!(eol, "\r\n" | "\n" | "\r") {
            return Err(invalid("unknown line ending"));
        }
        self.writable()?;
        let selection = self.selection;
        let text = self.lines.join(eol);
        if self.separators.iter().all(|separator| separator == eol) {
            self.eol = eol.into();
            return Ok(());
        }
        self.replace_exact(0..self.len(), &text)?;
        self.selection = selection;
        self.eol = eol.into();
        Ok(())
    }

    /// After undo/redo a uniform document returns to its single separator convention.
    pub(super) fn refresh_eol(&mut self) {
        if let Some(first) = self.separators.first()
            && self.separators.iter().all(|separator| separator == first)
        {
            self.eol = first.clone();
        }
    }

    /// The separator that ends `line` (empty for the last line or a missing line).
    pub fn separator(&self, line: usize) -> &str {
        self.separators.get(line).map_or("", String::as_str)
    }

    /// Select between two exact positions, keeping the direction (head is where the caret sits).
    ///
    /// # Errors
    /// Returns `InvalidInput` when a position does not exist.
    pub fn select_positions(&mut self, anchor: Position, head: Position) -> io::Result<()> {
        self.validate_position(anchor)?;
        self.validate_position(head)?;
        self.selection = Selection { anchor, head };
        self.preferred_column = None;
        self.extra.clear();
        Ok(())
    }

    /// Selection direction as `(anchor, head)` positions.
    pub fn anchor_head(&self) -> (Position, Position) {
        (self.selection.anchor, self.selection.head)
    }

    pub fn is_overtype(&self) -> bool {
        self.overtype
    }

    pub fn set_overtype(&mut self, overtype: bool) {
        self.overtype = overtype;
    }

    pub fn bookmarks(&self) -> Vec<usize> {
        self.bookmarks.iter().copied().collect()
    }

    pub fn has_bookmark(&self, line: usize) -> bool {
        self.bookmarks.contains(&line)
    }

    /// Toggle a bookmark; false when the line does not exist.
    pub fn toggle_bookmark(&mut self, line: usize) -> bool {
        if line >= self.lines.len() {
            return false;
        }
        if !self.bookmarks.remove(&line) {
            self.bookmarks.insert(line);
        }
        true
    }

    pub fn clear_bookmarks(&mut self) {
        self.bookmarks.clear();
    }

    pub fn set_bookmarks(&mut self, lines: impl IntoIterator<Item = usize>) {
        let count = self.lines.len();
        self.bookmarks = lines.into_iter().filter(|line| *line < count).collect();
    }

    /// The next bookmarked line after (or before) `line`, wrapping around the document.
    pub fn next_bookmark(&self, line: usize, forward: bool) -> Option<usize> {
        if forward {
            self.bookmarks.range(line + 1..).next().or_else(|| self.bookmarks.iter().next()).copied()
        } else {
            self.bookmarks.range(..line).next_back().or_else(|| self.bookmarks.iter().next_back()).copied()
        }
    }

    /// Marks follow their lines: lines merged away lose theirs, later lines shift with inserted or removed breaks.
    pub(super) fn shift_bookmarks(&mut self, first: usize, last: usize, new_count: usize) {
        if self.bookmarks.is_empty() || new_count == last - first + 1 {
            return;
        }
        let old_count = last - first + 1;
        let moved = |line: usize| if new_count >= old_count { line + (new_count - old_count) } else { line.saturating_sub(old_count - new_count) };
        self.bookmarks = std::mem::take(&mut self.bookmarks)
            .into_iter()
            .filter_map(|line| match line {
                line if line <= first => Some(line),
                line if line <= last => None,
                line => Some(moved(line)),
            })
            .collect();
    }
}
