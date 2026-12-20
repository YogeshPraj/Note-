//! Column selection (rectangular), the column-mode toggle and fold/bookmark gutter interaction.
use super::{Editor, model::Position};
use notepp_core::commands as c;
use std::io;

pub(super) const COMMANDS: &[usize] = &[c::ID_COLUMN_MODE, c::ID_BEGIN_END_COL];

impl Editor {
    pub(super) fn column_command(&mut self, id: usize) -> io::Result<()> {
        if id == c::ID_COLUMN_MODE {
            self.state.column_mode = !self.state.column_mode;
            return Ok(());
        }
        if let Some(anchor) = self.state.column_pending.take() {
            return self.select_columns(anchor, self.model.cursor());
        }
        self.state.column_pending = Some(self.model.cursor());
        Err(io::Error::other("Column selection started; run the command again at the other corner."))
    }

    /// Rectangle between two byte offsets; columns are character columns, so short lines are clipped.
    pub(super) fn select_columns(&mut self, anchor: usize, head: usize) -> io::Result<()> {
        let (anchor, head): (Position, Position) = (self.model.position_at(anchor)?, self.model.position_at(head)?);
        self.model.select_column(anchor, head)
    }

    /// Gutter marker for a line: collapsed fold or bookmark.
    pub(super) fn gutter_mark(&self, line: usize) -> &'static str {
        if self.settings.fold_margin && self.is_folded_header(line) {
            "+"
        } else if self.settings.bookmark_margin && self.model.has_bookmark(line) {
            "*"
        } else {
            ""
        }
    }

    /// A click in the line-number gutter toggles the fold of that line, or its bookmark when it is not a fold header.
    pub(super) fn gutter_click(&mut self, position: gpui_kit::Point<gpui_kit::Pixels>, cx: &mut gpui_kit::Context<Self>) -> bool {
        let Some(bounds) = self.layout.bounds else { return false };
        if self.layout.gutter <= gpui_kit::px(0.) || position.x >= bounds.left() + self.layout.gutter {
            return false;
        }
        let Some(row) = self.layout.rows.iter().find(|row| position.y < row.origin.y + self.layout.height) else { return false };
        let line = row.number;
        self.sync_folds();
        let folded = self.settings.fold_margin && self.toggle_fold(line);
        if !folded && self.settings.bookmark_margin {
            self.model.toggle_bookmark(line);
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rust_editor::model::Model;

    #[test]
    fn rectangle_selects_one_range_per_line_and_clips_short_lines() {
        let mut model = Model::new("abcdef\nab\nabcdef");
        assert!(model.select_column(Position::new(0, 1), Position::new(2, 4)).is_ok());
        assert_eq!(model.all_selections(), vec![7 + 3 + 1..7 + 3 + 4, 1..4, 7 + 1..7 + 2]);
    }
}
