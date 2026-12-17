//! Explicit first-checkpoint limits; larger documents need further development and testing.
use super::model::{Model, Position};
use std::{io, ops::Range};

pub(super) const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_LINE_BYTES: usize = 64 * 1024;

fn check_line(bytes: usize) -> io::Result<()> {
    if bytes > MAX_LINE_BYTES { Err(io::Error::other("This development checkpoint supports at most 64 KiB of UTF-8 text per line.")) } else { Ok(()) }
}

pub(super) fn check_document(text: &str) -> io::Result<()> {
    for line in text.split(['\r', '\n']) {
        check_line(line.len())?;
    }
    Ok(())
}

pub(super) fn check_replacement(model: &Model, range: &Range<usize>, text: &str) -> io::Result<()> {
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
    fn deleting_newline_checks_the_joined_line_before_mutation() {
        let line = "a".repeat(MAX_LINE_BYTES);
        let model = Model::new(&(line + "\r\nb"));
        assert!(check_replacement(&model, &(MAX_LINE_BYTES..MAX_LINE_BYTES + 2), "").is_err());
        assert!(check_replacement(&model, &(0..MAX_LINE_BYTES + 2), "").is_ok());
    }
}
