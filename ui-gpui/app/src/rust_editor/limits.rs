//! Explicit first-checkpoint limits; larger documents need further development and testing.
use super::model::{Model, Position};
use std::{io, ops::Range};

pub(super) const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_LINE_BYTES: usize = 64 * 1024;

fn check_line(bytes: usize) -> io::Result<()> {
    if bytes > MAX_LINE_BYTES { Err(io::Error::other("This development checkpoint supports at most 64 KiB of UTF-8 text per line.")) } else { Ok(()) }
}

pub(crate) fn check_document(text: &str) -> io::Result<()> {
    check_size(text.len())?;
    for line in text.split(['\r', '\n']) {
        check_line(line.len())?;
    }
    Ok(())
}

pub(super) fn check_replacement(model: &Model, range: &Range<usize>, text: &str) -> io::Result<()> {
    let remaining = model
        .len()
        .checked_sub(range.len())
        .and_then(|remaining| remaining.checked_add(text.len()))
        .ok_or_else(|| io::Error::other("Document size overflow."))?;
    check_size(remaining)?;
    let first = model.position_at(range.start)?;
    let last = model.position_at(range.end)?;
    let prefix = range.start - model.offset_at(Position::new(first.line, 0))?;
    let suffix = model.lines()[last.line].len() - (range.end - model.offset_at(Position::new(last.line, 0))?);
    let mut lines = text.split(['\r', '\n']).peekable();
    let mut first_line = true;
    while let Some(line) = lines.next() {
        let prefix = if first_line { prefix } else { 0 };
        let suffix = if lines.peek().is_none() { suffix } else { 0 };
        check_line(prefix.saturating_add(line.len()).saturating_add(suffix))?;
        first_line = false;
    }

    Ok(())
}

/// Checks the resulting lines and size of a whole batch before any edit is applied, including edits that share a line.
pub(super) fn check_batch(model: &Model, edits: &[(Range<usize>, String)]) -> io::Result<()> {
    let mut sorted: Vec<&(Range<usize>, String)> = edits.iter().collect();
    sorted.sort_by_key(|edit| edit.0.start);
    let mut size = model.len();
    let document_len = size;
    let mut starts = Vec::with_capacity(model.lines().len() + 1);
    let mut at = 0;
    for (index, line) in model.lines().iter().enumerate() {
        starts.push(at);
        at += line.len() + model.separator(index).len();
    }
    starts.push(at);
    let line_of = |offset: usize| starts.partition_point(|start| *start <= offset).saturating_sub(1).min(model.lines().len().saturating_sub(1));
    let line_end = |line: usize| starts[line] + model.lines()[line].len();
    let mut open: Option<usize> = None;
    for (position, (range, text)) in sorted.iter().map(|edit| (&edit.0, &edit.1)).enumerate() {
        if range.end > document_len || range.start > range.end {
            return Err(io::Error::other("Edit range is outside the document."));
        }
        size = size.checked_sub(range.len()).and_then(|size| size.checked_add(text.len())).ok_or_else(|| io::Error::other("Document size overflow."))?;
        let (first, last) = (line_of(range.start), line_of(range.end));
        let mut current = open.take().unwrap_or(range.start - starts[first]);
        let mut pieces = text.split(['\r', '\n']).peekable();
        while let Some(piece) = pieces.next() {
            current = current.saturating_add(piece.len());
            if pieces.peek().is_some() {
                check_line(current)?;
                current = 0;
            }
        }
        let next = sorted.get(position + 1).map(|next| &next.0);
        match next.filter(|next| line_of(next.start) == last && next.start >= range.end) {
            Some(next) => open = Some(current.saturating_add(next.start.min(line_end(last)).saturating_sub(range.end.min(line_end(last))))),
            None => check_line(current.saturating_add(line_end(last).saturating_sub(range.end.min(line_end(last)))))?,
        }
    }
    check_size(size)
}

fn check_size(bytes: usize) -> io::Result<()> {
    if u64::try_from(bytes).map_err(io::Error::other)? > MAX_FILE_BYTES {
        Err(io::Error::other("The document exceeds the 8 MiB checkpoint limit."))
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_limit_counts_utf8_bytes_and_allows_the_exact_boundary() {
        let line = "é".repeat(MAX_LINE_BYTES / 2);
        assert!(check_document(&line).is_ok());
        assert!(check_document(&(line.clone() + "x")).is_err());
        let model = Model::new(&line);
        assert!(check_replacement(&model, &(model.len()..model.len()), "x").is_err());
        assert!(check_replacement(&model, &(model.len()..model.len()), "\r\nx").is_ok());
    }

    #[test]
    fn batch_checks_combined_insertions_on_one_line() {
        let model = Model::new(&"a".repeat(MAX_LINE_BYTES - 1));
        let one = vec![(0..0, "b".into())];
        let two = vec![(0..0, "b".into()), (5..5, "c".into())];
        assert!(check_batch(&model, &one).is_ok());
        assert!(check_batch(&model, &two).is_err());
        let split = vec![(0..0, "b\n".into()), (5..5, "c".into())];
        assert!(check_batch(&model, &split).is_ok());
    }

    #[test]
    fn deleting_newline_checks_the_joined_line_before_mutation() {
        let line = "a".repeat(MAX_LINE_BYTES);
        let model = Model::new(&(line + "\r\nb"));
        assert!(check_replacement(&model, &(MAX_LINE_BYTES..MAX_LINE_BYTES + 2), "").is_err());
        assert!(check_replacement(&model, &(0..MAX_LINE_BYTES + 2), "").is_ok());
    }

    #[test]
    fn document_growth_is_rejected_before_it_exceeds_the_recovery_budget() {
        let text = ("a".repeat(65535) + "\n").repeat(128);
        assert!(check_document(&text).is_ok());
        let model = Model::new(&text);
        assert!(check_replacement(&model, &(model.len()..model.len()), "x").is_err());
        assert!(check_replacement(&model, &(0..1), "x").is_ok());
        assert!(check_document(&(text + "x")).is_err());
    }
}
