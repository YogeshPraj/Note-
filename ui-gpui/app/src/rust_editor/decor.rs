//! The edge-column guide, and the word smart highlighting marks (drawn as surface decorations, `decorate.rs`).
use super::Editor;
use gpui_kit::{Context, Styled as _, Window, component::ActiveTheme as _, div, px};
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

    /// The vertical guide at the configured edge column, over the surface (not with word wrap, as before).
    pub(super) fn edge_guide(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<gpui_kit::Div> {
        let column = self.settings.edge_column.unsigned_abs();
        if column == 0 || self.state.flow.wrap {
            return None;
        }
        let state = self.bridge.state.read(cx);
        let (text, area) = (state.text_bounds()?, state.input_bounds());
        let style = window.text_style();
        let font_size = style.font_size.to_pixels(window.rem_size());
        let run = gpui_kit::TextRun { len: 1, font: style.font(), color: cx.theme().border, background_color: None, underline: None, strikethrough: None };
        let cell = window.text_system().shape_line("0".into(), font_size, &[run], None).width;
        let left = text.left() + state.line_number_width() + state.scroll_offset().x + cell * f32::from(to_u16(to_usize(column))) - area.left();
        (left > px(0.) && left < area.size.width).then(|| div().absolute().top_0().bottom_0().left(left).w(px(1.)).bg(cx.theme().border))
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
