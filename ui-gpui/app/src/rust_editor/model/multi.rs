//! Secondary selections: carets added by mouse or keyboard, rectangular selections and edits at every caret.
//! Only typing, deletion and motion keep secondary selections; every other edit collapses to the primary one.

use super::blocks::Edits;
use super::{Model, Movement, Position, Selection};
use std::io;

impl Model {
    pub fn has_extras(&self) -> bool {
        !self.extra.is_empty()
    }

    pub fn clear_extras(&mut self) {
        self.extra.clear();
    }

    /// Primary selection first, then secondary ones in document order, as byte ranges.
    #[cfg(test)]
    pub fn all_selections(&self) -> Vec<std::ops::Range<usize>> {
        let mut all = vec![self.selection()];
        all.extend(self.extra.iter().map(|selection| self.byte_offset(selection.start())..self.byte_offset(selection.end())));
        all[1..].sort_by_key(|range| range.start);
        all
    }

    /// Make an empty selection at `offset` the primary one; the previous primary stays active.
    ///
    /// # Errors
    /// Returns `InvalidInput` for invalid offsets.
    pub fn add_caret(&mut self, offset: usize) -> io::Result<()> {
        let position = self.position_at(offset)?;
        self.extra.push(self.selection);
        self.selection = Selection::caret(position);
        self.preferred_column = None;
        self.merge_extras();
        Ok(())
    }

    /// Add a caret one line above or below the primary caret at the same column.
    pub fn add_caret_vertical(&mut self, up: bool) -> bool {
        let head = self.selection.head;
        let line = if up { head.line.checked_sub(1) } else { Some(head.line + 1).filter(|line| *line < self.lines.len()) };
        let Some(line) = line else { return false };
        let column = self.preferred_column.unwrap_or(head.column).min(self.lines[line].chars().count());
        self.extra.push(self.selection);
        self.selection = Selection::caret(Position::new(line, column));
        self.merge_extras();
        true
    }

    /// Rectangular selection from `anchor` to `head`: one selection per line, clipped to short lines.
    ///
    /// # Errors
    /// Returns `InvalidInput` for positions that do not exist.
    pub fn select_column(&mut self, anchor: Position, head: Position) -> io::Result<()> {
        self.validate_position(anchor)?;
        self.validate_position(head)?;
        let (low, high) = (anchor.column.min(head.column), anchor.column.max(head.column));
        let reversed = head.column < anchor.column;
        let mut all: Vec<_> = (anchor.line.min(head.line)..=anchor.line.max(head.line))
            .map(|line| {
                let width = self.lines[line].chars().count();
                let (left, right) = (Position::new(line, low.min(width)), Position::new(line, high.min(width)));
                (line, if reversed { Selection { anchor: right, head: left } } else { Selection { anchor: left, head: right } })
            })
            .collect();
        let Some(index) = all.iter().position(|(line, _)| *line == head.line) else { return Ok(()) };
        self.selection = all.remove(index).1;
        self.extra = all.into_iter().map(|(_, selection)| selection).collect();
        self.preferred_column = None;
        Ok(())
    }

    /// Move every selection; vertical motion does not keep a sticky column for secondary carets.
    pub fn move_all(&mut self, movement: Movement, extend: bool) {
        let mut extras = std::mem::take(&mut self.extra);
        let sticky = self.preferred_column;
        for selection in &mut extras {
            let primary = self.selection;
            self.selection = *selection;
            self.preferred_column = None;
            self.move_cursor(movement, extend);
            *selection = self.selection;
            self.selection = primary;
        }
        self.preferred_column = sticky;
        self.move_cursor(movement, extend);
        self.extra = extras;
        self.merge_extras();
    }

    /// Replacements for typing `text` (or deleting, with `None`) at every selection.
    pub fn selection_edits(&self, text: Option<&str>, backward: bool) -> Edits {
        let inserted = text.map(|text| self.normalized_input(text)).unwrap_or_default();
        let mut edits: Edits = Vec::new();
        for selection in std::iter::once(&self.selection).chain(&self.extra) {
            let mut range = self.byte_offset(selection.start())..self.byte_offset(selection.end());
            if range.is_empty() && text.is_none() {
                let neighbour = self.byte_offset(if backward { self.left(selection.head) } else { self.right(selection.head) });
                range = range.start.min(neighbour)..range.end.max(neighbour);
            } else if range.is_empty() && self.overtype && !inserted.is_empty() && !inserted.contains(['\r', '\n']) {
                range.end = self.byte_offset(self.right(selection.head)).min(self.line_end_of(selection.head.line));
            }
            edits.push((range, inserted.clone()));
        }
        edits.sort_by_key(|edit| edit.0.start);
        edits.dedup_by(|later, earlier| {
            let overlaps = later.0.start < earlier.0.end || (later.0.start == earlier.0.end && later.0.is_empty() && earlier.0.is_empty());
            if overlaps {
                earlier.0.end = earlier.0.end.max(later.0.end);
            }
            overlaps
        });
        edits
    }

    /// Apply `edits` as one undo group and leave a caret after each inserted text, the primary one where it was.
    ///
    /// # Errors
    /// Same as [`Model::replace_all`].
    pub fn apply_at_carets(&mut self, edits: Edits) -> io::Result<()> {
        let primary = self.selection();
        let primary_index = edits.iter().position(|(range, _)| range.start <= primary.start && primary.start <= range.end);
        let (mut added, mut removed) = (0, 0);
        let mut carets = Vec::with_capacity(edits.len());
        for (range, text) in &edits {
            carets.push((range.start + added).saturating_sub(removed) + text.len());
            added += text.len();
            removed += range.len();
        }
        self.replace_all(edits)?;
        let positions: Vec<_> = carets.iter().map(|offset| self.position_at(*offset).ok().map(Selection::caret)).collect();
        let keep = primary_index.unwrap_or(0).min(positions.len().saturating_sub(1));
        if let Some(Some(selection)) = positions.get(keep) {
            self.selection = *selection;
        }
        self.extra = positions.iter().enumerate().filter(|(index, _)| *index != keep).filter_map(|(_, selection)| *selection).collect();
        self.merge_extras();
        Ok(())
    }

    fn line_end_of(&self, line: usize) -> usize {
        self.byte_offset(Position::new(line, self.lines[line].chars().count()))
    }

    /// Drop duplicate or overlapping secondary selections and any that coincide with the primary one.
    fn merge_extras(&mut self) {
        let primary = self.selection;
        let mut extras = std::mem::take(&mut self.extra);
        extras.sort_by_key(|selection| (selection.start(), selection.end()));
        extras.dedup_by(|later, earlier| later.start() < earlier.end() || *later == *earlier);
        extras.retain(|selection| selection.end() < primary.start() || selection.start() > primary.end());
        self.extra = extras;
    }
}
