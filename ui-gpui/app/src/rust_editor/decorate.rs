//! Note++'s marks on the code-editor surface, as its decorations: Style Token colours, Mark and Find results, smart
//! highlighting of the word at the caret, and bookmarks in the gutter. Rebuilt only when something they show changed.

use std::ops::Range;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::input::{EditorState, GutterDecoration, GutterDecorationCollection, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle};
use gpui_kit::{Context, Entity};

use super::Editor;
use super::decor::occurrences;

/// Smart highlighting stops after this many matches: a common word in a large file would cost every keystroke.
const SMART_LIMIT: usize = 5_000;

/// The surface's decoration collections, and what they were last built from.
pub(super) struct Marks {
    ranges: RangeDecorationCollection,
    gutter: GutterDecorationCollection,
    key: Option<u64>,
}

impl Marks {
    pub(super) fn new(state: &Entity<EditorState>, cx: &mut Context<Editor>) -> Self {
        let (ranges, gutter) = state
            .update(cx, |state, cx| (state.create_range_decorations_collection(Vec::new(), cx), state.create_gutter_decorations_collection(Vec::new(), cx)));
        Self { ranges, gutter, key: None }
    }
}

/// Each line's start offset in `text`.
fn line_starts(text: &str) -> Vec<usize> {
    std::iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect()
}

impl Editor {
    fn marks_key(&self) -> u64 {
        use std::hash::{Hash as _, Hasher as _};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        (self.model.revision(), self.model.selection(), self.settings.smart_highlight, self.search_marks(), self.model.bookmarks()).hash(&mut hasher);
        for slot in 0..5 {
            self.model.style_ranges(slot).hash(&mut hasher);
        }
        hasher.finish()
    }

    /// Every occurrence of the word to highlight (the selected word, else the one at the caret), as byte ranges.
    fn smart_ranges(&self, starts: &[usize]) -> Vec<Range<usize>> {
        let Some(word) = self.smart_word() else { return Vec::new() };
        let mut found = Vec::new();
        for (line, start) in self.model.lines().iter().zip(starts) {
            found.extend(occurrences(line, &word).into_iter().map(|r| start + r.start..start + r.end));
            if found.len() >= SMART_LIMIT {
                break;
            }
        }
        found
    }

    /// Bring the surface's decorations up to the model's marks.
    pub(super) fn decorate(&mut self, cx: &mut Context<Self>) {
        let key = self.marks_key();
        if self.marks.key == Some(key) {
            return;
        }
        self.marks.key = Some(key);
        let theme = cx.theme();
        let (styles, find, smart, bookmark) = ([theme.yellow, theme.green, theme.blue, theme.magenta, theme.red], theme.cyan, theme.cyan, theme.blue);
        let text = self.model.text();
        let starts = line_starts(&text);
        let mut ranges = Vec::new();
        for (slot, colour) in styles.into_iter().enumerate() {
            ranges.extend(
                self.model
                    .style_ranges(slot)
                    .iter()
                    .map(|r| RangeDecoration::new(r.clone()).with_style(RangeDecorationStyle::Fill).with_color(colour.opacity(0.45))),
            );
        }
        ranges.extend(self.search_marks().iter().map(|r| RangeDecoration::new(r.clone()).with_style(RangeDecorationStyle::Frame).with_color(find)));
        ranges.extend(
            self.smart_ranges(&starts).into_iter().map(|r| RangeDecoration::new(r).with_style(RangeDecorationStyle::Fill).with_color(smart.opacity(0.25))),
        );
        let gutter: Vec<GutterDecoration> =
            self.model.bookmarks().into_iter().filter_map(|line| starts.get(line)).map(|&at| GutterDecoration::new(at..at).with_color(bookmark)).collect();
        self.marks.ranges.set(ranges, cx);
        self.marks.gutter.set(gutter, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::line_starts;

    #[test]
    fn lines_start_after_each_break_whatever_its_kind() {
        assert_eq!(line_starts("a\r\nbc\nd"), [0, 3, 6]);
        assert_eq!(line_starts(""), [0]);
    }
}
