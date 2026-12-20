//! Bounded `RSCode` text-model extraction, not the `RSCode` workbench.
//!
//! Modified for Note++: strict UTF-8 APIs, original mixed-EOL retention, a single owned
//! document, and local delta history replace upstream services. Scalar navigation is
//! intentional here; grapheme, folding, multicursor and language services are not extracted.
//! Adapted from rokartur/rscode commit 623e146de5002d5ba16e8b206a4f43382ddbd668:
//! `native/crates/app/src/editor/{cursor.rs,edit.rs,edit_stack.rs}`.
//! Copyright (c) 2026 - present Artur Rok. Apache-2.0; see the accompanying
//! `RSCode` LICENSE/NOTICE, including its Microsoft MIT attribution.

mod blocks;
mod columns;
mod editing;
mod history;
mod multi;
mod navigation;
mod positions;
pub(crate) mod sync;
#[cfg(test)]
mod tests;
mod track;

use std::io;
use std::ops::Range;

/// Zero-based line and Unicode scalar column, as in `RSCode`'s cursor model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

impl Position {
    pub const fn new(line: usize, column: usize) -> Self {
        Self { line, column }
    }
}

/// `RSCode`'s directional selection: anchor stays put while the head moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Selection {
    anchor: Position,
    head: Position,
}

impl Selection {
    fn caret(position: Position) -> Self {
        Self { anchor: position, head: position }
    }

    fn start(self) -> Position {
        self.anchor.min(self.head)
    }

    fn end(self) -> Position {
        self.anchor.max(self.head)
    }

    fn moved(self, position: Position, extend: bool) -> Self {
        if extend { Self { anchor: self.anchor, head: position } } else { Self::caret(position) }
    }
}

/// Supported scalar-based cursor movements (not grapheme-based).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Movement {
    Left,
    Right,
}

/// The authoritative document and editing history for one opt-in editor tab.
#[derive(Debug)]
pub struct Model {
    lines: Vec<String>,
    separators: Vec<String>,
    eol: String,
    selection: Selection,
    preferred_column: Option<usize>,
    read_only: bool,
    revision: u64,
    state: u64,
    saved_state: Option<u64>,
    /// The saved text's fingerprint: an edit on the surface that brings it back is not a change (see `sync_from`).
    saved_fingerprint: Option<u64>,
    next_state: u64,
    undo: Vec<history::Group>,
    redo: Vec<history::Group>,
    pending: Option<history::Group>,
    transaction_depth: usize,
    extra: Vec<Selection>,
    bookmarks: std::collections::BTreeSet<usize>,
    overtype: bool,
    styles: [Vec<Range<usize>>; track::SLOTS],
}

impl Model {
    pub fn new(text: &str) -> Self {
        let (lines, separators) = editing::split_lines(text);
        let eol = separators.first().cloned().unwrap_or_else(|| "\n".into());
        Self {
            lines,
            separators,
            eol,
            selection: Selection::default(),
            preferred_column: None,
            read_only: false,
            revision: 0,
            state: 0,
            saved_state: Some(0),
            saved_fingerprint: Some(sync::fingerprint(text)),
            next_state: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            pending: None,
            transaction_depth: 0,
            extra: Vec::new(),
            bookmarks: std::collections::BTreeSet::new(),
            overtype: false,
            styles: Default::default(),
        }
    }

    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Default convention for inserted line breaks; existing separators stay exact.
    pub fn eol(&self) -> &str {
        &self.eol
    }

    /// Line-break convention for a blank document; ignored (returns false) once the model holds text or separators or `eol` is not a real break.
    pub fn set_default_eol(&mut self, eol: &str) -> bool {
        let blank = self.separators.is_empty() && self.lines.iter().all(String::is_empty);
        let valid = matches!(eol, "\r\n" | "\n" | "\r");
        if blank && valid {
            eol.clone_into(&mut self.eol);
        }
        blank && valid
    }

    pub fn text(&self) -> String {
        let mut text = String::with_capacity(self.len());
        for (index, line) in self.lines.iter().enumerate() {
            text.push_str(line);
            if let Some(separator) = self.separators.get(index) {
                text.push_str(separator);
            }
        }
        text
    }

    pub fn len(&self) -> usize {
        self.lines.iter().map(String::len).sum::<usize>() + self.separators.iter().map(String::len).sum::<usize>()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn selection(&self) -> Range<usize> {
        self.byte_offset(self.selection.start())..self.byte_offset(self.selection.end())
    }

    pub fn selection_reversed(&self) -> bool {
        self.selection.head < self.selection.anchor
    }

    pub fn cursor(&self) -> usize {
        self.byte_offset(self.selection.head)
    }

    /// Set a directional selection using exact UTF-8 boundaries.
    ///
    /// # Errors
    /// Returns `InvalidInput` for out-of-bounds, UTF-8-interior or CRLF-interior offsets.
    pub fn set_selection(&mut self, anchor: usize, head: usize) -> io::Result<()> {
        let anchor = self.position_at(anchor)?;
        let head = self.position_at(head)?;
        self.selection = Selection { anchor, head };
        self.preferred_column = None;
        Ok(())
    }

    /// Select an ordered byte range.
    ///
    /// # Errors
    /// Returns `InvalidInput` for reversed or invalid ranges.
    pub fn select(&mut self, range: Range<usize>) -> io::Result<()> {
        if range.start > range.end {
            return Err(invalid("selection range is reversed"));
        }
        self.set_selection(range.start, range.end)
    }

    pub fn selected_text(&self) -> String {
        self.text_between(self.selection.start(), self.selection.end())
    }

    pub fn is_dirty(&self) -> bool {
        Some(self.state) != self.saved_state
    }

    /// Establish a savepoint and an undo boundary, including inside a transaction.
    pub fn mark_saved(&mut self) {
        self.flush_pending();
        self.saved_state = Some(self.state);
        self.saved_fingerprint = Some(sync::fingerprint(&self.text()));
    }

    /// A recovered document has no known savepoint in its newly created history.
    pub fn mark_unsaved(&mut self) {
        self.saved_state = None;
        self.saved_fingerprint = None;
    }

    pub fn is_read_only(&self) -> bool {
        self.read_only
    }

    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Monotonically advances for content changes, including undo/redo, not selection.
    pub fn revision(&self) -> u64 {
        self.revision
    }
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}
