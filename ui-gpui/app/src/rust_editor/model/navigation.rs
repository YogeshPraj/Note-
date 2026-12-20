//! Modified `RSCode` cursor.rs edge movement and directional selection.
//! Scalar steps replace its dependency on grapheme, folding and injected-text services.
//! Copyright (c) 2026 - present Artur Rok. Apache-2.0; upstream LICENSE/NOTICE apply.

use super::{Model, Movement, Position};

impl Model {
    /// Move by Unicode scalars; vertical motion preserves the preferred scalar column.
    /// Read-only documents still support navigation and selection.
    pub fn move_cursor(&mut self, movement: Movement, extend: bool) {
        let head = self.selection.head;
        let vertical = matches!(movement, Movement::Up | Movement::Down);
        let position = if !extend && self.selection.anchor != head && matches!(movement, Movement::Left | Movement::Right) {
            if movement == Movement::Left { self.selection.start() } else { self.selection.end() }
        } else {
            match movement {
                Movement::Left => self.left(head),
                Movement::Right => self.right(head),
                Movement::Up | Movement::Down => {
                    let column = *self.preferred_column.get_or_insert(head.column);
                    let line = if movement == Movement::Up { head.line.saturating_sub(1) } else { (head.line + 1).min(self.lines.len() - 1) };
                    Position::new(line, column.min(self.lines[line].chars().count()))
                }
                Movement::Home => Position::new(head.line, 0),
                Movement::End => Position::new(head.line, self.lines[head.line].chars().count()),
            }
        };
        if !vertical {
            self.preferred_column = None;
        }
        self.selection = self.selection.moved(position, extend);
    }

    pub(super) fn left(&self, position: Position) -> Position {
        match position {
            Position { column: 0, line: 0 } => position,
            Position { column: 0, line } => Position::new(line - 1, self.lines[line - 1].chars().count()),
            Position { line, column } => Position::new(line, column - 1),
        }
    }

    pub(super) fn right(&self, position: Position) -> Position {
        if position.column < self.lines[position.line].chars().count() {
            Position::new(position.line, position.column + 1)
        } else if position.line + 1 < self.lines.len() {
            Position::new(position.line + 1, 0)
        } else {
            position
        }
    }
}
