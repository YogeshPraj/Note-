//! Editor decorations: caret-line background, edge-column guide and smart highlighting of the word at the caret.
use super::{
    Editor,
    view::{Layout, Row},
};
use gpui_kit::{Bounds, Context, Window, component::ActiveTheme as _, fill, point, px, size};
use notepp_core::num::{to_u16, to_usize};
use std::ops::Range;

fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Whole-word occurrences of `word` in `line`, as byte ranges.
pub(super) fn occurrences(line: &str, word: &str) -> Vec<Range<usize>> {
    if word.is_empty() {
        return Vec::new();
    }
    line.match_indices(word)
        .filter(|(at, _)| !line[..*at].chars().next_back().is_some_and(is_word) && !line[at + word.len()..].chars().next().is_some_and(is_word))
        .map(|(at, found)| at..at + found.len())
        .collect()
}

/// The word that contains or touches byte `at`.
pub(super) fn word_at(line: &str, at: usize) -> Option<&str> {
    let head = line.get(..at)?;
    let start = head.char_indices().rev().take_while(|(_, ch)| is_word(*ch)).last().map_or(at, |(index, _)| index);
    let tail = &line[at..];
    let end = at + tail.char_indices().find(|(_, ch)| !is_word(*ch)).map_or(tail.len(), |(index, _)| index);
    (end > start).then(|| &line[start..end])
}

impl Editor {
    /// The word to highlight elsewhere: the selected word, else the word at the caret.
    pub(super) fn smart_word(&self) -> Option<String> {
        if !self.settings.smart_highlight || self.model.has_extras() {
            return None;
        }
        let selected = self.model.selected_text();
        if !selected.is_empty() {
            return (selected.chars().count() >= 2 && selected.chars().all(is_word)).then_some(selected);
        }
        let caret = self.model.caret_position();
        let line = self.model.lines().get(caret.line)?;
        let byte = line.char_indices().nth(caret.column).map_or(line.len(), |(index, _)| index);
        word_at(line, byte).filter(|word| word.chars().count() >= 2).map(str::to_owned)
    }

    /// Paint what sits behind the text of one row: the caret line and smart-highlight matches.
    pub(super) fn paint_backdrop(&self, layout: &Layout, row: &Row, line_start: usize, smart: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(bounds) = layout.bounds else { return };
        let (low, high) = row.span();
        let caret = self.model.cursor().checked_sub(line_start);
        if self.settings.caret_line && self.model.selection().is_empty() && caret.is_some_and(|relative| row.contains(relative)) {
            let area = Bounds::new(point(bounds.left() + layout.gutter, row.origin.y), size(bounds.size.width - layout.gutter, layout.height));
            window.paint_quad(fill(area, cx.theme().list_active.opacity(0.35)));
        }
        let text = self.model.lines().get(row.number).map_or("", String::as_str);
        for found in smart.map(|word| occurrences(text, word)).unwrap_or_default().into_iter().filter(|found| found.end > low && found.start <= high) {
            let (left, right) = (row.x_at(found.start), row.x_at(found.end));
            window.paint_quad(fill(Bounds::new(point(left, row.origin.y), size((right - left).max(px(2.)), layout.height)), cx.theme().cyan.opacity(0.25)));
        }
        self.paint_styles(layout, row, line_start, window, cx);
    }

    /// Vertical guide at the configured edge column.
    pub(super) fn paint_edge(&self, layout: &Layout, window: &mut Window, cx: &mut Context<Self>) {
        let column = to_usize(self.settings.edge_column.unsigned_abs());
        let Some(bounds) = layout.bounds else { return };
        if column == 0 || self.state.flow.wrap {
            return;
        }
        let left = bounds.left() + layout.gutter - self.scroll.x + layout.cell * f32::from(to_u16(column));
        if left > bounds.left() + layout.gutter && left < bounds.right() {
            window.paint_quad(fill(Bounds::new(point(left, bounds.top()), size(px(1.), bounds.size.height)), cx.theme().border));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occurrences_are_whole_words_only() {
        assert_eq!(occurrences("foo foobar foo_ x.foo", "foo"), vec![0..3, 18..21]);
        assert_eq!(occurrences("abc", ""), Vec::<Range<usize>>::new());
    }

    #[test]
    fn word_at_finds_the_word_touching_the_caret() {
        assert_eq!(word_at("let some_name = 1;", 8), Some("some_name"));
        assert_eq!(word_at("let some_name = 1;", 3), Some("let"));
        assert_eq!(word_at("a + b", 2), None);
    }
}
