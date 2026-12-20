//! Column selection (rectangular) and the column-mode toggle.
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rust_editor::model::Model;

    #[test]
    fn rectangle_selects_one_range_per_line_and_clips_short_lines() {
        let mut model = Model::new("abcdef\nab\nabcdef");
        assert!(model.select_column(Position::new(0, 1), Position::new(2, 4)).is_ok());
        assert_eq!(model.selections().into_iter().map(|(range, _)| range).collect::<Vec<_>>(), vec![7 + 3 + 1..7 + 3 + 4, 1..4, 7 + 1..7 + 2]);
    }
}
