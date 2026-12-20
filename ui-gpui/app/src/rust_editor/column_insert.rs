//! Column Editor: text or a number sequence inserted at the caret column of every selected line, as one undoable edit.
use super::{
    Editor, limits,
    model::{Model, Position},
};
use notepp_core::edit::{ColumnNumbers, number_sequence};
use std::io;

/// What the Column Editor inserts on each line.
#[derive(Clone, Debug)]
pub(crate) enum ColumnFill {
    Text(String),
    Numbers(ColumnNumbers),
}

impl ColumnFill {
    /// The single undoable batch that inserts this fill at the caret column of every selected line.
    fn apply(&self, model: &mut Model) -> io::Result<()> {
        let (first, last) = model.selected_lines();
        let column = model.caret_position().column;
        let count = last - first + 1;
        let pieces = match self {
            Self::Text(text) if text.contains(['\r', '\n']) => return Err(io::Error::other("Column text cannot contain line breaks.")),
            Self::Text(text) => vec![text.clone(); count],
            Self::Numbers(numbers) => number_sequence(numbers, count),
        };
        let mut edits = Vec::with_capacity(count);
        let mut line_start = model.offset_at(Position::new(first, 0))?;
        for (line, piece) in (first..=last).zip(pieces) {
            let body = &model.lines()[line];
            let width = body.chars().count();
            let byte = body.char_indices().nth(column).map_or(body.len(), |(index, _)| index);
            let at = line_start + byte;
            edits.push((at..at, format!("{}{piece}", " ".repeat(column.saturating_sub(width)))));
            line_start += body.len() + model.separator(line).len();
        }
        limits::check_batch(model, &edits)?;
        model.insert_many(&edits)
    }
}

impl Editor {
    /// Insert `fill` at the caret column of each line touched by the selection; shorter lines are padded with spaces.
    ///
    /// # Errors
    /// Fails for read-only documents, size and line limits, and text containing line breaks.
    pub(crate) fn column_insert(&mut self, fill: &ColumnFill, window: &mut gpui_kit::Window, cx: &mut gpui_kit::Context<Self>) -> io::Result<()> {
        self.finish_composition();
        fill.apply(&mut self.model)?;
        self.changed(window, cx);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use notepp_core::edit::NumFormat;

    #[test]
    fn numbers_pad_utf8_lines_and_undo_as_one_edit() {
        let mut model = Model::new("aé\nabcd\n");
        assert!(model.select_positions(Position::new(0, 0), Position::new(1, 3)).is_ok());
        let numbers = ColumnNumbers { initial: 1, step: 1, repeat: 1, format: NumFormat::Dec, leading_zeros: false };
        assert!(ColumnFill::Numbers(numbers).apply(&mut model).is_ok());
        assert_eq!(model.text(), "aé 1\nabc2d\n");
        assert!(model.undo().is_ok_and(|done| done));
        assert_eq!(model.text(), "aé\nabcd\n");
        assert!(!model.can_undo());
    }

    #[test]
    fn huge_selections_apply_and_undo_as_one_batch_and_styles_follow() {
        let text = "ab\n".repeat(150_000);
        let mut model = Model::new(&text);
        model.set_style_ranges(0, vec![1..5, 6..7]);
        assert!(model.select_positions(Position::new(0, 1), Position::new(149_999, 1)).is_ok());
        assert!(ColumnFill::Text("--".into()).apply(&mut model).is_ok());
        assert_eq!(model.len(), text.len() + 2 * 150_000);
        assert_eq!(&model.text()[..8], "a--b\na--");
        assert_eq!(model.style_ranges(0), [3..9, 10..11]);
        assert!(model.undo().is_ok_and(|done| done));
        assert_eq!(model.text(), text);
        assert_eq!(model.style_ranges(0), [1..5, 6..7]);
        assert!(model.redo().is_ok_and(|done| done));
        assert_eq!(model.style_ranges(0), [3..9, 10..11]);
        assert!(model.undo().is_ok_and(|done| done));
        assert_eq!(model.style_ranges(0), [1..5, 6..7]);
        assert!(!model.can_undo());
    }

    #[test]
    fn styles_on_inserted_text_vanish_on_undo_and_the_rest_survive() {
        let mut model = Model::new("ab\nab\nab");
        assert!(model.select_positions(Position::new(0, 1), Position::new(2, 1)).is_ok());
        assert!(ColumnFill::Text("--".into()).apply(&mut model).is_ok());
        assert_eq!(model.text(), "a--b\na--b\na--b");
        model.set_style_ranges(1, vec![1..3, 4..5, 6..9, 13..14]);
        assert!(model.undo().is_ok_and(|done| done));
        assert_eq!(model.text(), "ab\nab\nab");
        assert_eq!(model.style_ranges(1), [2..3, 4..5, 7..8]);
    }

    #[test]
    fn oversize_lines_and_breaks_leave_the_model_untouched() {
        let mut model = Model::new("abc\nabc");
        assert!(model.select_positions(Position::new(0, 1), Position::new(1, 1)).is_ok());
        assert!(ColumnFill::Text("x".repeat(70_000)).apply(&mut model).is_err());
        assert!(ColumnFill::Text("a\nb".into()).apply(&mut model).is_err());
        assert_eq!(model.text(), "abc\nabc");
        assert!(!model.can_undo());
        model.set_read_only(true);
        assert!(ColumnFill::Text("x".into()).apply(&mut model).is_err());
        assert_eq!(model.text(), "abc\nabc");
    }
}
