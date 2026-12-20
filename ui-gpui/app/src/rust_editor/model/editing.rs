//! Modified `RSCode` edit.rs `replace`, `end_of` and line normalization:
//! keep only affected line splices and exact inverse deltas, without host services.
//! Copyright (c) 2026 - present Artur Rok. Apache-2.0; upstream LICENSE/NOTICE apply.

use super::{Model, Position, Selection, history, invalid};
use std::io;
use std::ops::Range;

impl Model {
    /// Replace an ordered UTF-8 range, normalizing inserted line breaks to `eol()`.
    /// Each call is one undo step unless a transaction is open.
    ///
    /// # Errors
    /// Returns `PermissionDenied` for read-only text, or `InvalidInput` for invalid ranges.
    pub fn replace(&mut self, range: Range<usize>, text: &str) -> io::Result<()> {
        let inserted = self.normalized_input(text);
        self.replace_exact(range, &inserted)
    }

    pub(crate) fn normalized_input(&self, text: &str) -> String {
        text.replace("\r\n", "\n").replace('\r', "\n").replace('\n', &self.eol)
    }

    /// Apply a transformation without normalizing unchanged line separators.
    ///
    /// # Errors
    /// Rejects read-only documents and invalid UTF-8/CRLF boundaries.
    pub fn replace_exact(&mut self, range: Range<usize>, inserted: &str) -> io::Result<()> {
        self.replace_recorded(range, inserted, None)
    }

    /// `replace_exact`, optionally remembering the batch mapping used to move Style Token ranges on undo and redo.
    pub(super) fn replace_recorded(&mut self, range: Range<usize>, inserted: &str, batch: Option<super::track::Batch>) -> io::Result<()> {
        self.writable()?;
        let (start, end) = self.validate_range(&range)?;
        let (range, inserted) = self.eol_edges(range, start, end, inserted);
        let (start, end) = self.validate_range(&range)?;
        let removed = self.text_between(start, end);
        let before = self.selection;
        if removed == inserted.as_ref() {
            self.selection = Selection::caret(end);
            self.preferred_column = None;
            return Ok(());
        }
        let before_state = self.state;
        self.apply_raw(range.clone(), &inserted)?;
        self.next_state = self.next_state.saturating_add(1);
        self.state = self.next_state;
        let edit = history::AppliedEdit { start: range.start, removed, inserted: inserted.into_owned(), batch };
        self.record(edit, before, before_state);
        Ok(())
    }

    /// Delete the selection, or the adjacent scalar/complete line ending.
    ///
    /// # Errors
    /// Returns `PermissionDenied` for read-only text.
    pub fn delete(&mut self, backward: bool) -> io::Result<()> {
        self.writable()?;
        let mut range = self.selection();
        if range.is_empty() {
            let head = self.selection.head;
            let neighbour = if backward { self.left(head) } else { self.right(head) };
            let offset = self.byte_offset(neighbour);
            range = range.start.min(offset)..range.end.max(offset);
        }
        self.replace(range, "")
    }

    pub(super) fn writable(&self) -> io::Result<()> {
        if self.read_only { Err(io::Error::new(io::ErrorKind::PermissionDenied, "document is read-only")) } else { Ok(()) }
    }

    pub(super) fn validate_range(&self, range: &Range<usize>) -> io::Result<(Position, Position)> {
        if range.start > range.end {
            return Err(invalid("replacement range is reversed"));
        }
        Ok((self.position_at(range.start)?, self.position_at(range.end)?))
    }

    fn eol_edges<'a>(&self, mut range: Range<usize>, start: Position, end: Position, text: &'a str) -> (Range<usize>, std::borrow::Cow<'a, str>) {
        let left_cr = start.column == 0 && start.line.checked_sub(1).and_then(|line| self.separators.get(line)).is_some_and(|separator| separator == "\r");
        let right_lf = end.column == self.lines[end.line].chars().count() && self.separators.get(end.line).is_some_and(|separator| separator == "\n");
        let joined = text.is_empty() && left_cr && right_lf;
        let left = joined || (left_cr && text.starts_with('\n'));
        let right = joined || (right_lf && text.ends_with('\r'));
        if !left && !right {
            return (range, std::borrow::Cow::Borrowed(text));
        }
        // Include newly joined CRLF edges in history so undo never splits their boundary.
        range.start -= usize::from(left);
        range.end += usize::from(right);
        (range, std::borrow::Cow::Owned(format!("{}{text}{}", if left { "\r" } else { "" }, if right { "\n" } else { "" })))
    }

    pub(super) fn apply_raw(&mut self, range: Range<usize>, text: &str) -> io::Result<()> {
        let (start, end) = self.validate_range(&range)?;
        let prefix: String = self.lines[start.line].chars().take(start.column).collect();
        let suffix: String = self.lines[end.line].chars().skip(end.column).collect();
        let joined = prefix + text + &suffix;
        let (lines, separators) = split_lines(&joined);
        self.shift_bookmarks(start.line, end.line, lines.len());
        self.track_edit(&range, text.len());
        self.extra.clear();
        self.lines.splice(start.line..=end.line, lines);
        self.separators.splice(start.line..end.line, separators);
        self.selection = Selection::caret(end_of(start, text));
        self.preferred_column = None;
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }
}

/// `RSCode`'s `end_of`, operating on normalized logical line breaks.
fn end_of(start: Position, text: &str) -> Position {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    match text.rsplit_once('\n') {
        Some((before, last)) => Position::new(start.line + before.matches('\n').count() + 1, last.chars().count()),
        None => Position::new(start.line, start.column + text.chars().count()),
    }
}

/// Unlike upstream normalization, retain each original separator for lossless saves.
pub(super) fn split_lines(text: &str) -> (Vec<String>, Vec<String>) {
    let mut lines = Vec::new();
    let mut separators = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((index, c)) = chars.next() {
        if c != '\r' && c != '\n' {
            continue;
        }
        lines.push(text[start..index].into());
        let mut end = index + c.len_utf8();
        if c == '\r' && chars.peek().is_some_and(|(_, next)| *next == '\n') {
            chars.next();
            end += 1;
        }
        separators.push(text[index..end].into());
        start = end;
    }
    lines.push(text[start..].into());
    (lines, separators)
}
