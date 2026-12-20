//! Folding and hidden lines: pure range discovery plus the editor commands that collapse and reveal them.
use super::{Editor, model::Position};
use notepp_core::commands as c;
use std::io;

/// A foldable block: the header stays visible and `start + 1..=end` is hidden when collapsed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fold {
    pub start: usize,
    pub end: usize,
    /// Nesting depth, 0 for outermost.
    pub level: usize,
}

pub(super) const COMMANDS: &[usize] = &[c::ID_HIDE_LINES, c::ID_FOLD_ALL, c::ID_UNFOLD_ALL, c::ID_FOLD_CUR, c::ID_UNFOLD_CUR];
pub(super) const LEVELS: usize = 8;

pub(super) fn handles(id: usize) -> bool {
    COMMANDS.contains(&id) || level_of(id).is_some()
}

/// `(fold, level)` for the Fold Level / Unfold Level families.
fn level_of(id: usize) -> Option<(bool, usize)> {
    (c::ID_FOLD_LEVEL_BASE..c::ID_FOLD_LEVEL_BASE + LEVELS)
        .contains(&id)
        .then(|| (true, id - c::ID_FOLD_LEVEL_BASE))
        .or_else(|| (c::ID_UNFOLD_LEVEL_BASE..c::ID_UNFOLD_LEVEL_BASE + LEVELS).contains(&id).then(|| (false, id - c::ID_UNFOLD_LEVEL_BASE)))
}

pub(super) fn level_ids() -> impl Iterator<Item = usize> {
    (0..LEVELS).flat_map(|level| [c::ID_FOLD_LEVEL_BASE + level, c::ID_UNFOLD_LEVEL_BASE + level])
}

const BRACE_LEXERS: &[&str] = &["cpp", "rust", "cs", "java", "javascript", "json", "css", "go", "php", "swift", "d", "perl", "zig", "dart"];

/// Foldable blocks for a document, by braces for C-like languages and by indentation otherwise.
pub(super) fn ranges(lines: &[String], lexer: &str, tab: usize) -> Vec<Fold> {
    let mut found = if BRACE_LEXERS.contains(&lexer) { by_braces(lines, lexer == "json") } else { by_indent(lines, tab.max(1)) };
    found.sort_by_key(|(start, end)| (*start, std::cmp::Reverse(*end)));
    found.dedup_by_key(|(start, _)| *start);
    let mut open: Vec<usize> = Vec::new();
    found
        .into_iter()
        .map(|(start, end)| {
            open.retain(|last| *last >= start);
            let level = open.len();
            open.push(end);
            Fold { start, end, level }
        })
        .collect()
}

fn by_braces(lines: &[String], brackets: bool) -> Vec<(usize, usize)> {
    let (mut stack, mut found) = (Vec::new(), Vec::new());
    for (number, line) in lines.iter().enumerate() {
        for ch in line.chars() {
            match ch {
                '{' => stack.push(number),
                '[' if brackets => stack.push(number),
                '}' | ']' if ch == '}' || brackets => {
                    if let Some(start) = stack.pop().filter(|start| *start < number) {
                        found.push((start, number));
                    }
                }
                _ => {}
            }
        }
    }
    found
}

fn indent_of(line: &str, tab: usize) -> Option<usize> {
    let body = line.trim_start_matches([' ', '\t']);
    (!body.is_empty()).then(|| line[..line.len() - body.len()].chars().fold(0, |column, c| if c == '\t' { column + tab - column % tab } else { column + 1 }))
}

fn by_indent(lines: &[String], tab: usize) -> Vec<(usize, usize)> {
    let indents: Vec<Option<usize>> = lines.iter().map(|line| indent_of(line, tab)).collect();
    let mut found = Vec::new();
    for (start, indent) in indents.iter().enumerate() {
        let Some(indent) = *indent else { continue };
        let mut end = None;
        for (line, other) in indents.iter().enumerate().skip(start + 1) {
            match other {
                Some(other) if *other <= indent => break,
                Some(_) => end = Some(line),
                None => {}
            }
        }
        if let Some(end) = end {
            found.push((start, end));
        }
    }
    found
}

impl Editor {
    fn fold_ranges(&self) -> Vec<Fold> {
        ranges(self.model.lines(), self.state.lexer, self.tab_width())
    }

    /// Whether the line is hidden by a collapsed fold or a Hide Lines range.
    pub(super) fn is_hidden(&self, line: usize) -> bool {
        self.state.folds.iter().chain(&self.state.hidden).any(|(start, end)| *start < line && line <= *end)
    }

    /// Collapsed headers, for the gutter.
    pub(super) fn is_folded_header(&self, line: usize) -> bool {
        self.state.folds.iter().any(|(start, _)| *start == line)
    }

    /// Drop any fold covering `line`, so the caret never sits on a hidden line.
    pub(super) fn reveal_line(&mut self, line: usize) {
        self.state.folds.retain(|(start, end)| !(*start < line && line <= *end));
        self.state.hidden.retain(|(start, end)| !(*start < line && line <= *end));
    }

    /// Folds belong to a line layout: any edit that changes the line count forgets them.
    pub(super) fn sync_folds(&mut self) {
        let count = self.model.line_count();
        if self.state.fold_lines != count {
            self.state.fold_lines = count;
            self.state.folds.clear();
            self.state.hidden.clear();
        }
    }

    /// Toggle the fold whose header is `line`; false when the line is not a header.
    pub(super) fn toggle_fold(&mut self, line: usize) -> bool {
        if let Some(index) = self.state.folds.iter().position(|(start, _)| *start == line) {
            self.state.folds.remove(index);
            return true;
        }
        match self.fold_ranges().into_iter().find(|fold| fold.start == line) {
            Some(fold) => {
                self.state.folds.push((fold.start, fold.end));
                true
            }
            None => false,
        }
    }

    pub(super) fn fold_command(&mut self, id: usize) -> io::Result<()> {
        self.sync_folds();
        let caret = self.model.caret_position().line;
        match id {
            c::ID_FOLD_ALL => self.state.folds = self.fold_ranges().into_iter().map(|fold| (fold.start, fold.end)).collect(),
            c::ID_UNFOLD_ALL => self.state.folds.clear(),
            c::ID_FOLD_CUR => {
                let fold = self.fold_ranges().into_iter().filter(|fold| fold.start <= caret && caret <= fold.end).max_by_key(|fold| fold.start);
                let fold = fold.ok_or_else(|| io::Error::other("The caret is not inside a foldable block."))?;
                self.state.folds.push((fold.start, fold.end));
            }
            c::ID_UNFOLD_CUR => self.state.folds.retain(|(start, end)| !(*start <= caret && caret <= *end)),
            c::ID_HIDE_LINES => return self.hide_selected_lines(),
            id => {
                let (fold, level) = level_of(id).ok_or_else(|| io::Error::other("Unknown fold command."))?;
                let at_level: Vec<Fold> = self.fold_ranges().into_iter().filter(|fold| fold.level == level).collect();
                if fold {
                    self.state.folds.extend(at_level.iter().map(|fold| (fold.start, fold.end)));
                } else {
                    self.state.folds.retain(|(start, _)| !at_level.iter().any(|fold| fold.start == *start));
                }
            }
        }
        self.state.folds.sort_unstable();
        self.state.folds.dedup();
        self.keep_caret_visible()
    }

    fn hide_selected_lines(&mut self) -> io::Result<()> {
        let (first, last) = self.model.selected_lines();
        if first == 0 || self.model.selection().is_empty() {
            return Err(io::Error::other("Select lines below the first line to hide them."));
        }
        self.state.hidden.push((first - 1, last));
        self.keep_caret_visible()
    }

    /// Moves a caret that ended up on a hidden line to its visible header.
    fn keep_caret_visible(&mut self) -> io::Result<()> {
        let line = self.model.caret_position().line;
        let header = self.state.folds.iter().chain(&self.state.hidden).filter(|(start, end)| *start < line && line <= *end).map(|(start, _)| *start).min();
        if let Some(header) = header {
            self.model.goto_position(Position::new(header, 0), false)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<String> {
        text.split('\n').map(str::to_owned).collect()
    }

    #[test]
    fn braces_fold_nested_blocks_with_levels() {
        let found = ranges(&lines("fn a() {\n if x {\n  y;\n }\n}\nz"), "rust", 4);
        assert_eq!(found, vec![Fold { start: 0, end: 4, level: 0 }, Fold { start: 1, end: 3, level: 1 }]);
    }

    #[test]
    fn indentation_folds_skip_trailing_blank_lines() {
        let found = ranges(&lines("a:\n  b\n\n  c\n\nd"), "yaml", 4);
        assert_eq!(found, vec![Fold { start: 0, end: 3, level: 0 }]);
    }

    #[test]
    fn single_line_braces_do_not_fold() {
        assert_eq!(ranges(&lines("let x = { 1 };"), "rust", 4), Vec::new());
    }

    #[test]
    fn level_ids_round_trip() {
        assert_eq!(level_of(c::ID_UNFOLD_LEVEL_BASE + 2), Some((false, 2)));
        assert!(level_ids().all(handles));
    }
}
