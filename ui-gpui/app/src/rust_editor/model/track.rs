//! Byte ranges (Style Token colours) that follow every edit, including undo and redo, because they are adjusted where edits are applied.
use super::Model;
use std::{io, ops::Range};

pub const SLOTS: usize = 5;

/// Keep `ranges` attached to their text when `edit` is replaced by `inserted` bytes; ranges swallowed by the edit are dropped.
pub(super) fn adjust(ranges: &mut Vec<Range<usize>>, edit: &Range<usize>, inserted: usize) {
    let removed = edit.end - edit.start;
    ranges.retain_mut(|range| {
        let map = |at: usize| {
            if at <= edit.start {
                at
            } else if at >= edit.end {
                at - removed + inserted
            } else {
                edit.start
            }
        };
        let inside = range.start < edit.start && edit.end < range.end;
        // Text typed exactly at the start of a range stays outside it.
        let start = if removed == 0 && range.start == edit.start { range.start + inserted } else { map(range.start) };
        let end = if inside { range.end - removed + inserted } else { map(range.end) };
        *range = start..end;
        start < end
    });
}

pub type Styles = [Vec<Range<usize>>; SLOTS];
/// Sorted `(offset in the text before the batch, inserted length)` pairs of one batch edit.
pub(super) type Batch = Vec<(usize, usize)>;

fn cumulative(batch: &[(usize, usize)]) -> Vec<usize> {
    let mut total = 0;
    batch
        .iter()
        .map(|(_, len)| {
            total += len;
            total
        })
        .collect()
}

/// Move style ranges across a batch of insertions: text inserted at a range's start or end stays outside it.
pub(super) fn forward(styles: &Styles, batch: &[(usize, usize)]) -> Styles {
    let cumulative = cumulative(batch);
    let shift = |at: usize, inclusive: bool| {
        let count = batch.partition_point(|(offset, _)| if inclusive { *offset <= at } else { *offset < at });
        count.checked_sub(1).map_or(0, |last| cumulative[last])
    };
    std::array::from_fn(|slot| styles[slot].iter().map(|range| range.start + shift(range.start, true)..range.end + shift(range.end, false)).collect())
}

/// Undo `forward`: ranges lose the inserted text they covered, and those lying wholly inside it vanish.
pub(super) fn inverse(styles: &Styles, batch: &[(usize, usize)]) -> Styles {
    let cumulative = cumulative(batch);
    let starts: Vec<usize> =
        batch.iter().enumerate().map(|(index, (offset, _))| offset + index.checked_sub(1).map_or(0, |before| cumulative[before])).collect();
    let ends: Vec<usize> = starts.iter().zip(batch).map(|(start, (_, len))| start + len).collect();
    let removed = |at: usize| {
        let done = ends.partition_point(|end| *end <= at);
        done.checked_sub(1).map_or(0, |last| cumulative[last]) + starts.get(done).map_or(0, |start| at.saturating_sub(*start))
    };
    std::array::from_fn(|slot| {
        styles[slot].iter().map(|range| range.start - removed(range.start)..range.end - removed(range.end)).filter(|range| range.start < range.end).collect()
    })
}

impl Model {
    /// Redo or undo a batch edit's text while its style ranges follow the batch mapping instead of being dropped with the span.
    pub(super) fn apply_batch(&mut self, range: Range<usize>, text: &str, batch: &[(usize, usize)], undo: bool) -> io::Result<()> {
        let held = std::mem::take(&mut self.styles);
        let result = self.apply_raw(range, text);
        self.styles = match (&result, undo) {
            (Err(_), _) => held,
            (Ok(()), true) => inverse(&held, batch),
            (Ok(()), false) => forward(&held, batch),
        };
        result
    }

    pub(super) fn track_edit(&mut self, edit: &Range<usize>, inserted: usize) {
        self.styles.iter_mut().for_each(|ranges| adjust(ranges, edit, inserted));
    }

    /// The ranges coloured with Style Token `slot` (0-4), in document order.
    pub fn style_ranges(&self, slot: usize) -> &[Range<usize>] {
        self.styles.get(slot).map_or(&[], Vec::as_slice)
    }

    /// Replace one slot's ranges; they must be sorted, non-empty and inside the document.
    pub fn set_style_ranges(&mut self, slot: usize, ranges: Vec<Range<usize>>) {
        let len = self.len();
        if let Some(target) = self.styles.get_mut(slot) {
            *target = ranges.into_iter().filter(|range| range.start < range.end && range.end <= len).collect();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::adjust;

    fn run(ranges: &[(usize, usize)], edit: (usize, usize), inserted: usize) -> Vec<(usize, usize)> {
        let mut list: Vec<_> = ranges.iter().map(|r| r.0..r.1).collect();
        adjust(&mut list, &(edit.0..edit.1), inserted);
        list.into_iter().map(|r| (r.start, r.end)).collect()
    }

    #[test]
    fn ranges_shift_grow_shrink_and_vanish_with_edits() {
        assert_eq!(run(&[(5, 8)], (0, 0), 3), [(8, 11)]);
        assert_eq!(run(&[(5, 8)], (8, 8), 2), [(5, 8)]);
        assert_eq!(run(&[(5, 8)], (6, 7), 4), [(5, 11)]);
        assert_eq!(run(&[(5, 8)], (3, 6), 0), [(3, 5)]);
        assert_eq!(run(&[(5, 8)], (4, 9), 0), Vec::<(usize, usize)>::new());
        assert_eq!(run(&[(5, 8)], (7, 12), 1), [(5, 7)]);
        assert_eq!(run(&[(5, 8)], (5, 5), 2), [(7, 10)]);
    }
}
