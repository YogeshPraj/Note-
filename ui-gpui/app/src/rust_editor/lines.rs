//! Editor commands that work on whole lines or the selected text: transformations, case, line moves and indentation.
use super::{Editor, limits, model::Position, ops};
use notepp_core::{commands as c, edit::Scope};
use std::io;

const NO_SELECTION: &str = "Select some text first.";

impl Editor {
    pub(super) fn line_command(&mut self, id: usize, window: &gpui_kit::Window) -> io::Result<()> {
        match id {
            c::ID_L_DUP => self.duplicate(),
            c::ID_L_DEL => self.delete_lines(None),
            c::ID_L_CUT => self.delete_lines(Some(window)),
            c::ID_L_COPY => self.copy_lines(window),
            c::ID_L_UP => self.move_lines(true),
            c::ID_L_DOWN => self.move_lines(false),
            c::ID_L_TRANSPOSE => self.transpose(),
            c::ID_L_INS_ABOVE => self.insert_blank(true),
            c::ID_L_INS_BELOW => self.insert_blank(false),
            c::ID_INDENT_INC | c::ID_INDENT_DEC => self.indent(id == c::ID_INDENT_INC),
            c::ID_DELETE => self.checked_delete(false),
            id if ops::CASE_COMMANDS.contains(&id) => self.change_case(id),
            id => self.transform_lines(id),
        }
    }

    /// Replace `range` and select the replacement; every text edit made by a command goes through here.
    pub(super) fn replace_selecting(&mut self, range: std::ops::Range<usize>, text: &str) -> io::Result<()> {
        limits::check_replacement(&self.model, &range, text)?;
        self.model.replace_exact(range.clone(), text)?;
        self.model.select(range.start..range.start + text.len())
    }

    pub(super) fn tab_width(&self) -> usize {
        notepp_core::num::to_usize(self.settings.tab_width.clamp(1, 32).unsigned_abs())
    }

    fn layout(&self) -> ops::Layout<'static> {
        let eol = match self.model.eol() {
            "\r\n" => "\r\n",
            "\r" => "\r",
            _ => "\n",
        };
        ops::Layout { eol, tab: self.tab_width(), edge: notepp_core::num::to_usize(self.settings.edge_column.unsigned_abs()) }
    }

    fn transform_lines(&mut self, id: usize) -> io::Result<()> {
        let Some((scope, transform)) = ops::line_transform(id, self.layout()) else {
            return Err(io::Error::other("This command is not a line transformation."));
        };
        self.apply_lines(scope, ops::needs_selection(id), &*transform)
    }

    /// Apply `transform` to the selected whole lines, or to the document or current line when nothing is selected.
    pub(super) fn apply_lines(&mut self, scope: Scope, selection_only: bool, transform: &dyn Fn(&str) -> String) -> io::Result<()> {
        let selected = !self.model.selection().is_empty();
        if selection_only && !selected {
            return Err(io::Error::other(NO_SELECTION));
        }
        let (first, last) = if selected {
            self.model.selected_lines()
        } else if scope == Scope::WholeDocument {
            (0, self.model.line_count() - 1)
        } else {
            let line = self.model.caret_position().line;
            (line, line)
        };
        let range = self.model.line_start(first)?..self.model.line_end(last)?;
        let old = self.model.text_in(range.clone())?;
        let new = transform(&old);
        if new == old {
            return Err(io::Error::other("Nothing to change."));
        }
        self.replace_selecting(range.clone(), &new)?;
        if !selected {
            self.model.select(range.start + new.len()..range.start + new.len())?;
        }
        Ok(())
    }

    fn change_case(&mut self, id: usize) -> io::Result<()> {
        let range = self.model.selection();
        if range.is_empty() {
            return Err(io::Error::other(NO_SELECTION));
        }
        let Some(transform) = ops::case_transform(id) else { return Err(io::Error::other("Unknown case command.")) };
        let old = self.model.text_in(range.clone())?;
        let new = transform(&old);
        if new == old {
            return Err(io::Error::other("Nothing to change."));
        }
        self.replace_selecting(range, &new)
    }

    fn duplicate(&mut self) -> io::Result<()> {
        let selection = self.model.selection();
        if !selection.is_empty() {
            let text = self.model.text_in(selection.clone())?;
            limits::check_replacement(&self.model, &(selection.end..selection.end), &text)?;
            self.model.replace_exact(selection.end..selection.end, &text)?;
            return self.model.select(selection.end..selection.end + text.len());
        }
        let line = self.model.caret_position().line;
        let text = self.model.lines()[line].clone();
        let separator = if self.model.separator(line).is_empty() { self.model.eol().to_owned() } else { self.model.separator(line).to_owned() };
        let (at, inserted) = if line + 1 == self.model.line_count() {
            (self.model.line_end(line)?, format!("{separator}{text}"))
        } else {
            (self.model.line_start(line)?, format!("{text}{separator}"))
        };
        limits::check_replacement(&self.model, &(at..at), &inserted)?;
        let cursor = self.model.cursor();
        self.model.replace_exact(at..at, &inserted)?;
        let caret = cursor + inserted.len();
        self.model.select(caret..caret)
    }

    fn line_block(&self) -> io::Result<std::ops::Range<usize>> {
        let (first, last) = self.model.selected_lines();
        Ok(self.model.line_start(first)?..self.model.line_after(last)?)
    }

    fn delete_lines(&mut self, cut: Option<&gpui_kit::Window>) -> io::Result<()> {
        if self.model.is_read_only() {
            return Err(io::Error::other("The document is read-only."));
        }
        let range = self.line_block()?;
        if let Some(window) = cut {
            let text = self.model.text_in(range.clone())?;
            crate::platform::clipboard::owner(window).and_then(|owner| crate::platform::clipboard::copy_text(owner, &text))?;
        }
        limits::check_replacement(&self.model, &range, "")?;
        self.model.replace_exact(range.clone(), "")?;
        self.model.select(range.start..range.start)
    }

    fn copy_lines(&mut self, window: &gpui_kit::Window) -> io::Result<()> {
        let range = if self.model.selection().is_empty() { self.line_block()? } else { self.model.selection() };
        let text = self.model.text_in(range)?;
        crate::platform::clipboard::owner(window).and_then(|owner| crate::platform::clipboard::copy_text(owner, &text))
    }

    /// Swap the selected lines with their upper or lower neighbour, keeping separators in place and bookmarks with their lines.
    pub(super) fn move_lines(&mut self, up: bool) -> io::Result<()> {
        let (first, last) = self.model.selected_lines();
        let (lo, hi) = if up { (first.checked_sub(1), last) } else { (Some(first), last + 1) };
        let Some(lo) = lo.filter(|_| hi < self.model.line_count()) else { return Err(io::Error::other("Nothing to change.")) };
        let lines: Vec<String> = self.model.lines()[lo..=hi].to_vec();
        let order: Vec<usize> =
            if up { (1..lines.len()).chain(std::iter::once(0)).collect() } else { std::iter::once(lines.len() - 1).chain(0..lines.len() - 1).collect() };
        let mut text = String::new();
        for (slot, source) in order.iter().enumerate() {
            text.push_str(&lines[*source]);
            text.push_str(self.model.separator(lo + slot));
        }
        let marks = self.model.bookmarks();
        let (anchor, head) = self.model.anchor_head();
        let range = self.model.line_start(lo)?..self.model.line_after(hi)?;
        limits::check_replacement(&self.model, &range, &text)?;
        self.model.replace_exact(range, &text)?;
        let shift = |line: usize| if up { line - 1 } else { line + 1 };
        let moved = |line: usize| match line {
            l if (first..=last).contains(&l) => shift(l),
            l if l == lo && up => last,
            l if l == hi && !up => first,
            l => l,
        };
        self.model.set_bookmarks(marks.into_iter().map(moved));
        self.model.select_positions(Position::new(shift(anchor.line), anchor.column), Position::new(shift(head.line), head.column))
    }

    fn transpose(&mut self) -> io::Result<()> {
        let line = self.model.caret_position().line;
        self.move_lines(line != 0)?;
        let next = (self.model.caret_position().line + 1).min(self.model.line_count() - 1);
        self.model.goto_position(Position::new(next, 0), false)
    }

    fn insert_blank(&mut self, above: bool) -> io::Result<()> {
        let line = self.model.caret_position().line;
        let eol = self.model.eol().to_owned();
        let at = if above { self.model.line_start(line)? } else { self.model.line_end(line)? };
        limits::check_replacement(&self.model, &(at..at), &eol)?;
        self.model.replace_exact(at..at, &eol)?;
        self.model.goto_position(Position::new(if above { line } else { line + 1 }, 0), false)
    }

    pub(super) fn indent(&mut self, increase: bool) -> io::Result<()> {
        let (first, last) = self.model.selected_lines();
        let (tab, spaces) = (self.tab_width(), self.settings.use_spaces);
        let multi = first != last;
        let mut edits = Vec::new();
        for line in first..=last {
            let old = &self.model.lines()[line];
            let new = ops::reindent(old, tab, spaces, increase, multi);
            if new != *old {
                edits.push((self.model.line_start(line)?..self.model.line_end(line)?, new));
            }
        }
        if edits.is_empty() {
            return Err(io::Error::other("Nothing to change."));
        }
        limits::check_batch(&self.model, &edits)?;
        let (before, caret) = (self.model.lines()[first].chars().count(), self.model.caret_position());
        self.model.replace_all(edits)?;
        if multi || !self.model.selection().is_empty() {
            let end = self.model.line_end(last)?;
            return self.model.select(self.model.line_start(first)?..end);
        }
        let after = self.model.lines()[first].chars().count();
        let column = (caret.column + after).saturating_sub(before);
        self.model.goto_position(Position::new(first, column), false)
    }
}
