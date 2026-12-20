//! Search > Style Token: five colour slots over byte ranges that follow edits and undo (tracked by the model).
use super::{Editor, decor};
use gpui_kit::{Bounds, Context, Window, component::ActiveTheme as _, fill, point, px, size};
use notepp_core::{commands as c, search::next_range, tables::SLOT_NAMES};
use std::{io, ops::Range};

const SLOTS: usize = SLOT_NAMES.len();
/// A word under the caret longer than this is not treated as a token.
const MAX_WORD: usize = 200;

pub(super) fn handles(id: usize) -> bool {
    slot_of(id).is_some()
}

/// Every supported id of the five families, including the "all styles" variants.
pub(super) fn ids() -> impl Iterator<Item = usize> {
    (0..SLOTS)
        .flat_map(|slot| {
            [c::ID_STYLE_ALL_BASE, c::ID_STYLE_ONE_BASE, c::ID_CLEAR_STYLE_BASE, c::ID_JUMP_UP_BASE, c::ID_JUMP_DOWN_BASE, c::ID_COPY_STYLED_BASE]
                .map(|base| base + slot)
        })
        .chain([c::ID_CLEAR_STYLE_BASE + SLOTS, c::ID_COPY_STYLED_BASE + SLOTS])
}

/// The family base and slot (`SLOTS` meaning all) of a style command.
fn slot_of(id: usize) -> Option<(usize, usize)> {
    let all_ok = [c::ID_CLEAR_STYLE_BASE, c::ID_COPY_STYLED_BASE];
    [c::ID_STYLE_ALL_BASE, c::ID_STYLE_ONE_BASE, c::ID_CLEAR_STYLE_BASE, c::ID_JUMP_UP_BASE, c::ID_JUMP_DOWN_BASE, c::ID_COPY_STYLED_BASE]
        .into_iter()
        .find(|base| id >= *base && id <= *base + SLOTS - usize::from(!all_ok.contains(base)))
        .map(|base| (base, id - base))
}

/// Whole-word (when `token` is a word) occurrences of `token` in `text`.
fn find_all(text: &str, token: &str) -> Vec<Range<usize>> {
    if token.is_empty() {
        return Vec::new();
    }
    if token.chars().all(|ch| ch.is_alphanumeric() || ch == '_') {
        return decor::occurrences(text, token);
    }
    text.match_indices(token).map(|(at, found)| at..at + found.len()).collect()
}

fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.sort_by_key(|range| (range.start, range.end));
    let mut out: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match out.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}

impl Editor {
    pub(super) fn style_command(&mut self, id: usize, window: &Window) -> io::Result<()> {
        let (base, slot) = slot_of(id).ok_or_else(|| io::Error::other("Unknown style command."))?;
        let name = SLOT_NAMES.get(slot).copied().unwrap_or("all");
        match base {
            c::ID_STYLE_ALL_BASE => self.style_all(slot),
            c::ID_STYLE_ONE_BASE => self.style_selection(slot),
            c::ID_CLEAR_STYLE_BASE => {
                (0..SLOTS).filter(|each| slot == SLOTS || *each == slot).for_each(|each| self.model.set_style_ranges(each, Vec::new()));
                Ok(())
            }
            c::ID_COPY_STYLED_BASE => self.copy_styled(slot, name, window),
            _ => self.jump_style(slot, name, base == c::ID_JUMP_DOWN_BASE),
        }
    }

    /// The selection, or the word at the caret, as a token.
    fn token(&self) -> Option<String> {
        let selected = self.model.selected_text();
        if !selected.is_empty() {
            return Some(selected);
        }
        let caret = self.model.caret_position();
        let line = self.model.lines().get(caret.line)?;
        let byte = line.char_indices().nth(caret.column).map_or(line.len(), |(index, _)| index);
        decor::word_at(line, byte).filter(|word| word.chars().count() <= MAX_WORD).map(str::to_owned)
    }

    fn style_all(&mut self, slot: usize) -> io::Result<()> {
        let token = self.token().ok_or_else(|| io::Error::other("Select a word to style"))?;
        let found = find_all(&self.model.text(), &token);
        let count = found.len();
        let all = self.model.style_ranges(slot).iter().cloned().chain(found).collect();
        self.model.set_style_ranges(slot, merge(all));
        Err(io::Error::other(format!("{count} occurrence(s) styled")))
    }

    fn style_selection(&mut self, slot: usize) -> io::Result<()> {
        let range = self.model.selection();
        if range.is_empty() {
            return Err(io::Error::other("Select some text to style"));
        }
        let all = self.model.style_ranges(slot).iter().cloned().chain([range]).collect();
        self.model.set_style_ranges(slot, merge(all));
        Ok(())
    }

    fn jump_style(&mut self, slot: usize, name: &str, forward: bool) -> io::Result<()> {
        let ranges = self.model.style_ranges(slot).iter().map(|range| (range.start, range.end)).collect::<Vec<_>>();
        let selection = self.model.selection();
        let from = if forward { selection.end } else { selection.start };
        let (start, end) = next_range(&ranges, from, forward).ok_or_else(|| io::Error::other(format!("Nothing is styled with the {name} style")))?;
        self.model.select(start..end)
    }

    fn copy_styled(&mut self, slot: usize, name: &str, window: &Window) -> io::Result<()> {
        let ranges = merge((0..SLOTS).filter(|each| slot == SLOTS || *each == slot).flat_map(|each| self.model.style_ranges(each).to_vec()).collect());
        let pieces = ranges.into_iter().map(|range| self.model.text_in(range)).collect::<io::Result<Vec<_>>>()?;
        if pieces.is_empty() {
            return Err(io::Error::other(format!("Nothing is styled with the {name} style")));
        }
        crate::platform::clipboard::owner(window).and_then(|owner| crate::platform::clipboard::copy_text(owner, &pieces.join("\r\n")))
    }

    /// Paint the style colours behind the text of one row.
    pub(super) fn paint_styles(&self, layout: &super::view::Layout, row: &super::view::Row, line_start: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (low, high) = row.span();
        let theme = cx.theme();
        let colours = [theme.yellow, theme.green, theme.blue, theme.magenta, theme.red];
        for (slot, colour) in colours.into_iter().enumerate() {
            for range in self.model.style_ranges(slot) {
                let (start, end) = (range.start.saturating_sub(line_start), range.end.saturating_sub(line_start));
                if range.end <= line_start + low || range.start > line_start + high {
                    continue;
                }
                let (left, right) = (row.x_at(start.clamp(low, high)), row.x_at(end.clamp(low, high)));
                window.paint_quad(fill(Bounds::new(point(left, row.origin.y), size((right - left).max(px(2.)), layout.height)), colour.opacity(0.45)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_families_cover_exactly_the_original_ids() {
        assert!(handles(c::ID_STYLE_ALL_BASE + 4) && !handles(c::ID_STYLE_ALL_BASE + 5));
        assert!(handles(c::ID_CLEAR_STYLE_BASE + 5) && handles(c::ID_COPY_STYLED_BASE + 5));
        assert!(!handles(c::ID_JUMP_UP_BASE + 5) && !handles(c::ID_STYLE_ONE_BASE - 1));
        assert_eq!(ids().count(), 32);
    }

    #[test]
    fn tokens_match_whole_words_and_ranges_merge() {
        assert_eq!(find_all("ab abc ab", "ab"), vec![0..2, 7..9]);
        assert_eq!(find_all("a.b a.b", "a.b"), vec![0..3, 4..7]);
        assert_eq!(merge(vec![4..6, 0..3, 2..4, 9..10]), vec![0..6, 9..10]);
    }
}
