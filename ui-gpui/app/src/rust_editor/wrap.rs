//! Soft wrap: split a drawn line into visual segments, and the leading-indent width used by indent guides.
use super::draw::drawn_offset;
use std::ops::Range;

/// Segments of `drawn` (byte ranges on char boundaries) that fit `columns` characters, preferring to break after whitespace.
pub(super) fn segments(drawn: &str, columns: usize) -> Vec<Range<usize>> {
    let columns = columns.max(1);
    let mut out = Vec::new();
    let mut start = 0;
    while drawn[start..].chars().count() > columns {
        let mut hard = drawn.len();
        let mut soft = None;
        for (count, (at, ch)) in drawn[start..].char_indices().enumerate() {
            if count == columns {
                hard = start + at;
                break;
            }
            if ch == ' ' || ch == '\t' {
                soft = Some(start + at + ch.len_utf8());
            }
        }
        let end = soft.filter(|soft| *soft > start).unwrap_or(hard);
        out.push(start..end);
        start = end;
    }
    out.push(start..drawn.len());
    out
}

/// Byte map of one segment: drawn offsets rebased to the segment, source bytes still relative to the line.
pub(super) fn segment_map(map: &[(usize, usize)], part: &Range<usize>) -> Vec<(usize, usize)> {
    let base = map.iter().find(|(drawn, _)| *drawn == part.start).map_or(0, |entry| entry.1);
    std::iter::once((0, base))
        .chain(map.iter().filter(|(drawn, _)| *drawn > part.start && *drawn <= part.end).map(|(drawn, source)| (drawn - part.start, *source)))
        .collect()
}

/// Where a source byte sits in a wrapped line: its segment and its character column inside that segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Placed {
    pub segment: usize,
    pub column: usize,
}

pub(super) fn place(drawn: &str, map: &[(usize, usize)], parts: &[Range<usize>], byte: usize) -> Placed {
    let at = drawn_offset(map, byte);
    let segment = parts.iter().rposition(|part| part.start <= at).unwrap_or(0);
    let start = parts.get(segment).map_or(0, |part| part.start);
    Placed { segment, column: drawn.get(start..at).map_or(0, |text| text.chars().count()) }
}

/// Source byte at `column` of a segment; a segment that continues on the next row never lands on its end.
pub(super) fn land(drawn: &str, map: &[(usize, usize)], part: &Range<usize>, column: usize, last: bool) -> usize {
    let piece = drawn.get(part.clone()).unwrap_or_default();
    let limit = piece.chars().count().saturating_sub(usize::from(!last));
    let at = part.start + piece.char_indices().nth(column.min(limit)).map_or(piece.len(), |(index, _)| index);
    map.iter().find(|(drawn, _)| *drawn >= at).or(map.last()).map_or(0, |entry| entry.1)
}

/// Leading whitespace of a line in display columns, for indent guides.
pub(super) fn indent_columns(line: &str, tab: usize) -> usize {
    let tab = tab.max(1);
    line.chars().take_while(|ch| *ch == ' ' || *ch == '\t').fold(0, |column, ch| if ch == '\t' { column + tab - column % tab } else { column + 1 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_lines_stay_whole_and_empty_lines_have_one_segment() {
        assert_eq!(segments("abc", 5), vec![0..3]);
        assert_eq!(segments("", 5), vec![0..0]);
    }

    #[test]
    fn breaks_after_whitespace_then_hard_breaks_long_words() {
        assert_eq!(segments("hello world again", 8), vec![0..6, 6..12, 12..17]);
        assert_eq!(segments("abcdefgh", 3), vec![0..3, 3..6, 6..8]);
    }

    #[test]
    fn segments_respect_utf8_boundaries() {
        let text = "éé🙂éé";
        let parts = segments(text, 2);
        assert!(parts.iter().all(|part| text.is_char_boundary(part.start) && text.is_char_boundary(part.end)));
        assert_eq!(parts.last().map(|part| part.end), Some(text.len()));
    }

    #[test]
    fn segment_maps_are_rebased_and_cover_the_line() {
        let map = vec![(0, 0), (1, 1), (2, 2), (3, 3), (4, 4)];
        assert_eq!(segment_map(&map, &(2..4)), vec![(0, 2), (1, 3), (2, 4)]);
    }

    #[test]
    fn caret_moves_between_visual_rows_keeping_the_column() {
        let text = "hello world again";
        let (drawn, map) = super::super::draw::expand(text, 4, super::super::draw::Symbols::default());
        let parts = segments(&drawn, 8);
        let at = place(&drawn, &map, &parts, 8);
        assert_eq!(at, Placed { segment: 1, column: 2 });
        assert_eq!(land(&drawn, &map, &parts[0], at.column, false), 2);
        assert_eq!(land(&drawn, &map, &parts[2], 40, true), text.len());
        assert_eq!(place(&drawn, &map, &parts, 6), Placed { segment: 1, column: 0 });
        assert_eq!(land(&drawn, &map, &parts[1], 40, false), 11);
    }

    #[test]
    fn indent_counts_tab_stops() {
        assert_eq!(indent_columns("\t  x", 4), 6);
        assert_eq!(indent_columns("x", 4), 0);
    }
}
