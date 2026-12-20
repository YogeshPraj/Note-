//! Folding and hidden lines: pure range discovery, and the fold commands, which the editing surface carries out (it
//! draws the fold markers and keeps the caret out of collapsed lines).
use super::Editor;
use gpui_kit::component::input::{EditorState, FoldRange};
use notepp_core::commands as c;
use std::{cell::RefCell, io, rc::Rc};

/// Hide Lines ranges `(header, last hidden line, line count when hidden)`, shared with the surface's highlighter, which
/// offers them as folds. One stops applying once the document's line count changes.
pub(super) type Hidden = Rc<RefCell<Vec<(usize, usize, usize)>>>;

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

/// What the surface can fold: the blocks, then the Hide Lines ranges still valid for `lines`.
pub(super) fn candidates(lines: &[String], lexer: &str, tab: usize, hidden: &Hidden) -> Vec<FoldRange> {
    let count = lines.len();
    let hidden = hidden.borrow();
    let shown = hidden.iter().filter(|(_, end, when)| *when == count && *end < count).map(|(start, end, _)| (*start, *end));
    let mut all: Vec<(usize, usize)> = shown.chain(ranges(lines, lexer, tab).into_iter().map(|fold| (fold.start, fold.end))).collect();
    all.sort_by_key(|(start, end)| (*start, std::cmp::Reverse(*end)));
    all.dedup_by_key(|(start, _)| *start);
    all.into_iter().map(|(start, end)| FoldRange::new(start, end)).collect()
}

impl Editor {
    fn fold_ranges(&self) -> Vec<Fold> {
        ranges(self.model.lines(), self.state.lexer, self.tab_width())
    }

    /// Fold (`folded`) or unfold the blocks starting on `headers`.
    fn set_folded(&self, headers: impl IntoIterator<Item = usize>, folded: bool, cx: &mut gpui_kit::Context<Self>) {
        self.bridge.state.update(cx, |state, cx| {
            for header in headers {
                state.set_folded(header, folded, cx);
            }
        });
    }

    pub(super) fn fold_command(&mut self, id: usize, cx: &mut gpui_kit::Context<Self>) -> io::Result<()> {
        let caret = self.model.caret_position().line;
        let around = |fold: &Fold| fold.start <= caret && caret <= fold.end;
        match id {
            c::ID_FOLD_ALL => self.bridge.state.update(cx, EditorState::fold_all),
            c::ID_UNFOLD_ALL => {
                self.bridge.hidden.borrow_mut().clear();
                self.bridge.state.update(cx, EditorState::unfold_all);
            }
            c::ID_FOLD_CUR => {
                let fold = self.fold_ranges().into_iter().filter(around).max_by_key(|fold| fold.start);
                let fold = fold.ok_or_else(|| io::Error::other("The caret is not inside a foldable block."))?;
                self.set_folded([fold.start], true, cx);
            }
            c::ID_UNFOLD_CUR => self.set_folded(self.fold_ranges().into_iter().filter(around).map(|fold| fold.start).collect::<Vec<_>>(), false, cx),
            c::ID_HIDE_LINES => return self.hide_selected_lines(cx),
            id => {
                let (fold, level) = level_of(id).ok_or_else(|| io::Error::other("Unknown fold command."))?;
                let headers: Vec<usize> = self.fold_ranges().into_iter().filter(|block| block.level == level).map(|block| block.start).collect();
                self.set_folded(headers, fold, cx);
            }
        }
        Ok(())
    }

    /// Hide the selected lines under the line above them, as a fold the surface shows collapsed.
    fn hide_selected_lines(&mut self, cx: &mut gpui_kit::Context<Self>) -> io::Result<()> {
        let (first, last) = self.model.selected_lines();
        if first == 0 || self.model.selection().is_empty() {
            return Err(io::Error::other("Select lines below the first line to hide them."));
        }
        self.bridge.hidden.borrow_mut().push((first - 1, last, self.model.line_count()));
        let label = self.state.label;
        self.bridge.state.update(cx, |state, cx| {
            // A new highlighter offers the new range; the request folds it once it is offered.
            state.set_highlighter(label, cx);
            state.set_initial_folded_lines([first - 1], cx);
        });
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
    fn hidden_ranges_fold_until_the_line_count_changes() {
        let text = lines("a\nb\nc\nd");
        let hidden = Hidden::default();
        hidden.borrow_mut().push((0, 2, 4));
        assert_eq!(candidates(&text, "null", 4, &hidden), [FoldRange::new(0, 2)]);
        assert_eq!(candidates(&lines("a\nb"), "null", 4, &hidden), []);
    }

    #[test]
    fn level_ids_round_trip() {
        assert_eq!(level_of(c::ID_UNFOLD_LEVEL_BASE + 2), Some((false, 2)));
        assert!(level_ids().all(handles));
    }
}
