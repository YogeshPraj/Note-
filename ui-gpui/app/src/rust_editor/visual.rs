//! Wrapped-text geometry shared by painting and keyboard movement: wrap width and Up/Down over visual rows.
use super::{Editor, draw::expand, model::Position, wrap};
use gpui_kit::Pixels;
use notepp_core::num::to_usize;
use std::io;

impl Editor {
    /// Characters per visual row for a viewport; `usize::MAX` when wrapping is off.
    pub(super) fn wrap_columns(&self, width: Pixels, gutter: Pixels, cell: Pixels) -> usize {
        if !self.state.flow.wrap {
            return usize::MAX;
        }
        let fit = to_usize(crate::platform::pixel_integer(((width - gutter) / cell.max(gpui_kit::px(1.))).floor()).max(1));
        if self.state.flow.marks { fit.saturating_sub(1).max(1) } else { fit }
    }

    fn drawn_parts(&self, line: usize, columns: usize) -> (String, Vec<(usize, usize)>, Vec<std::ops::Range<usize>>) {
        let symbols = self.state.symbols;
        let text = self.model.lines().get(line).map_or("", String::as_str);
        let (drawn, map) = expand(text, self.tab_width(), symbols);
        let parts = wrap::segments(&drawn, columns);
        (drawn, map, parts)
    }

    fn visible_neighbour(&self, line: usize, up: bool) -> Option<usize> {
        if up { (0..line).rev().find(|other| !self.is_hidden(*other)) } else { (line + 1..self.model.line_count()).find(|other| !self.is_hidden(*other)) }
    }

    /// Move the caret one visual row up or down inside wrapped text, keeping its column.
    /// Returns false when there is no row to move to, so the normal line motion applies.
    ///
    /// # Errors
    /// Returns the model error when the target position is invalid.
    pub(super) fn visual_vertical(&mut self, up: bool, extend: bool) -> io::Result<bool> {
        let Some(bounds) = self.layout.bounds else { return Ok(false) };
        let columns = self.wrap_columns(bounds.size.width, self.layout.gutter, self.layout.cell);
        let caret = self.model.caret_position();
        let text = self.model.lines().get(caret.line).cloned().unwrap_or_default();
        let byte = text.char_indices().nth(caret.column).map_or(text.len(), |(index, _)| index);
        let (drawn, map, parts) = self.drawn_parts(caret.line, columns);
        let placed = wrap::place(&drawn, &map, &parts, byte);
        let column = self.state.sticky.filter(|(offset, _)| *offset == self.model.cursor()).map_or(placed.column, |(_, column)| column);
        let leaves = if up { placed.segment == 0 } else { placed.segment + 1 >= parts.len() };
        let (line, segment) = if leaves {
            let Some(other) = self.visible_neighbour(caret.line, up) else { return Ok(false) };
            (other, if up { usize::MAX } else { 0 })
        } else if up {
            (caret.line, placed.segment.saturating_sub(1))
        } else {
            (caret.line, placed.segment + 1)
        };
        let (target, map, parts) = if line == caret.line { (drawn, map, parts) } else { self.drawn_parts(line, columns) };
        let index = segment.min(parts.len().saturating_sub(1));
        let Some(part) = parts.get(index) else { return Ok(false) };
        let landed = wrap::land(&target, &map, part, column, index + 1 == parts.len());
        let source = self.model.lines().get(line).map_or("", String::as_str);
        let position = Position::new(line, source.get(..landed).map_or(0, |head| head.chars().count()));
        self.model.goto_position(position, extend)?;
        self.state.sticky = Some((self.model.cursor(), column));
        Ok(true)
    }
}
