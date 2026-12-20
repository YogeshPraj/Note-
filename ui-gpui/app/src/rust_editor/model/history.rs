//! Modified `RSCode` `edit_stack.rs` `AppliedEdit`/`SingleModelEditStackElement`:
//! local byte deltas and directional before/after cursors replace workbench resources.
//! The alternative-version savepoint scheme comes from editor/edit.rs `History`.
//! Copyright (c) 2026 - present Artur Rok. Apache-2.0; upstream LICENSE/NOTICE apply.

use super::{Model, Selection, invalid};
use std::io;

#[derive(Debug)]
pub(super) struct AppliedEdit {
    pub start: usize,
    pub removed: String,
    pub inserted: String,
    /// Set for batch insertions, so undo and redo can carry Style Token ranges across them.
    pub batch: Option<super::track::Batch>,
}

#[derive(Debug)]
pub(super) struct Group {
    changes: Vec<AppliedEdit>,
    before: Selection,
    after: Selection,
    before_state: u64,
    after_state: u64,
}

impl Model {
    /// Nestable explicit grouping for typing or IME; no document snapshots are stored.
    pub fn begin_transaction(&mut self) {
        self.transaction_depth = self.transaction_depth.saturating_add(1);
    }

    /// Close an explicit group; an unmatched close is harmless.
    pub fn end_transaction(&mut self) {
        self.transaction_depth = self.transaction_depth.saturating_sub(1);
        if self.transaction_depth == 0 {
            self.flush_pending();
        }
    }

    pub fn can_undo(&self) -> bool {
        self.pending.is_some() || !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Revert one delta group, restoring its cursor direction and savepoint identity.
    ///
    /// # Errors
    /// Returns `PermissionDenied` for read-only text, or `InvalidInput` inside a transaction.
    pub fn undo(&mut self) -> io::Result<bool> {
        self.check_history_access()?;
        let Some(group) = self.undo.pop() else { return Ok(false) };
        for edit in group.changes.iter().rev() {
            let range = edit.start..edit.start + edit.inserted.len();
            match &edit.batch {
                Some(batch) => self.apply_batch(range, &edit.removed, batch, true)?,
                None => self.apply_raw(range, &edit.removed)?,
            }
        }
        self.selection = group.before;
        self.state = group.before_state;
        self.redo.push(group);
        self.refresh_eol();
        Ok(true)
    }

    /// Reapply one delta group without re-normalizing its retained EOL bytes.
    ///
    /// # Errors
    /// Returns `PermissionDenied` for read-only text, or `InvalidInput` inside a transaction.
    pub fn redo(&mut self) -> io::Result<bool> {
        self.check_history_access()?;
        let Some(group) = self.redo.pop() else { return Ok(false) };
        for edit in &group.changes {
            let range = edit.start..edit.start + edit.removed.len();
            match &edit.batch {
                Some(batch) => self.apply_batch(range, &edit.inserted, batch, false)?,
                None => self.apply_raw(range, &edit.inserted)?,
            }
        }
        self.selection = group.after;
        self.state = group.after_state;
        self.undo.push(group);
        self.refresh_eol();
        Ok(true)
    }

    fn check_history_access(&self) -> io::Result<()> {
        self.writable()?;
        if self.transaction_depth != 0 {
            return Err(invalid("close the editing transaction before undo or redo"));
        }
        Ok(())
    }

    pub(super) fn flush_pending(&mut self) {
        if let Some(group) = self.pending.take() {
            self.undo.push(group);
        }
    }

    pub(super) fn record(&mut self, edit: AppliedEdit, before: Selection, before_state: u64) {
        self.redo.clear();
        if let Some(group) = self.pending.as_mut() {
            group.changes.push(edit);
            group.after = self.selection;
            group.after_state = self.state;
        } else {
            self.pending = Some(Group { changes: vec![edit], before, after: self.selection, before_state, after_state: self.state });
        }
        if self.transaction_depth == 0 {
            self.flush_pending();
        }
    }
}
