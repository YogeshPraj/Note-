//! Many insertions as one undoable edit in time linear in the touched lines, for the Column Editor over huge selections.
use super::{Model, Position, invalid};
use std::{io, ops::Range};

impl Model {
    /// Apply sorted, zero-width insertions as a single replacement of the lines they touch.
    ///
    /// Style Token ranges keep following their text. Undo restores the touched lines in one step.
    ///
    /// # Errors
    /// Rejects read-only documents, ranges that are not sorted empty ranges at valid boundaries, and offsets outside the text.
    pub fn insert_many(&mut self, inserts: &[(Range<usize>, String)]) -> io::Result<()> {
        self.writable()?;
        let (Some(first), Some(last)) = (inserts.first(), inserts.last()) else { return Ok(()) };
        if inserts.iter().any(|(range, _)| !range.is_empty()) || inserts.windows(2).any(|pair| pair[0].0.start > pair[1].0.start) {
            return Err(invalid("insertions must be sorted empty ranges"));
        }
        let (from, to) = (self.position_at(first.0.start)?, self.position_at(last.0.start)?);
        let start = self.byte_offset(Position::new(from.line, 0));
        let end = start + self.span_len(from.line, to.line);
        let text = self.merged_block(start, from.line, to.line, inserts)?;
        let batch: super::track::Batch = inserts.iter().map(|(range, text)| (range.start, text.len())).collect();
        let before = std::mem::take(&mut self.styles);
        match self.replace_recorded(start..end, &text, Some(batch.clone())) {
            Ok(()) => {
                self.styles = super::track::forward(&before, &batch);
                Ok(())
            }
            Err(error) => {
                self.styles = before;
                Err(error)
            }
        }
    }

    /// Bytes of lines `first..=last` without the last separator.
    fn span_len(&self, first: usize, last: usize) -> usize {
        (first..=last).map(|line| self.lines[line].len() + if line < last { self.separators[line].len() } else { 0 }).sum()
    }

    fn merged_block(&self, start: usize, first: usize, last: usize, inserts: &[(Range<usize>, String)]) -> io::Result<String> {
        let mut text = String::with_capacity(self.span_len(first, last) + inserts.iter().map(|insert| insert.1.len()).sum::<usize>());
        let (mut line_start, mut next) = (start, 0);
        for line in first..=last {
            let body = &self.lines[line];
            let mut done = 0;
            while let Some((range, piece)) = inserts.get(next).filter(|(range, _)| range.start <= line_start + body.len()) {
                let relative = range.start - line_start;
                if relative < done || !body.is_char_boundary(relative) {
                    return Err(invalid("insertion is not at a character boundary"));
                }
                text.push_str(&body[done..relative]);
                text.push_str(piece);
                (done, next) = (relative, next + 1);
            }
            text.push_str(&body[done..]);
            if line < last {
                text.push_str(&self.separators[line]);
            }
            line_start += body.len() + self.separators.get(line).map_or(0, String::len);
        }
        if next == inserts.len() { Ok(text) } else { Err(invalid("insertion is outside the touched lines")) }
    }
}
