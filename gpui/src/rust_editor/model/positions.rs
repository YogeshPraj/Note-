//! Modified `RSCode` edit.rs position helpers: reject rather than clamp invalid
//! byte/UTF-16 boundaries, and count each retained original line separator.
//! Copyright (c) 2026 - present Artur Rok. Apache-2.0; upstream LICENSE/NOTICE apply.

use super::{Model, Position, invalid};
use std::io;

impl Model {
    /// Convert a UTF-8 offset into a scalar-column position.
    ///
    /// # Errors
    /// Returns `InvalidInput` for an invalid byte or CRLF-interior boundary.
    pub fn position_at(&self, mut offset: usize) -> io::Result<Position> {
        for (index, line) in self.lines.iter().enumerate() {
            if offset <= line.len() {
                if !line.is_char_boundary(offset) {
                    return Err(invalid("offset splits a UTF-8 character"));
                }
                return Ok(Position::new(index, line[..offset].chars().count()));
            }
            let separator = self.separators.get(index).map_or(0, String::len);
            if offset < line.len() + separator {
                return Err(invalid("offset splits a CRLF line ending"));
            }
            offset -= line.len() + separator;
        }
        Err(invalid("offset exceeds document length"))
    }

    /// Convert an exact scalar-column position into a UTF-8 offset.
    ///
    /// # Errors
    /// Returns `InvalidInput` if the line or column does not exist.
    pub fn offset_at(&self, position: Position) -> io::Result<usize> {
        self.validate_position(position)?;
        Ok(self.byte_offset(position))
    }

    /// `RSCode`'s UTF-16-column adapter, modified to reject surrogate interiors.
    ///
    /// # Errors
    /// Returns `InvalidInput` for an invalid line, column or surrogate boundary.
    pub fn position_from_utf16(&self, line: usize, column: usize) -> io::Result<Position> {
        let text = self.lines.get(line).ok_or_else(|| invalid("line exceeds document length"))?;
        let mut units = 0;
        for (index, c) in text.chars().enumerate() {
            if units == column {
                return Ok(Position::new(line, index));
            }
            units += c.len_utf16();
            if units > column {
                return Err(invalid("column splits a UTF-16 surrogate pair"));
            }
        }
        if units == column { Ok(Position::new(line, text.chars().count())) } else { Err(invalid("column exceeds line length")) }
    }

    /// `RSCode`'s `utf16_column`, with strict position validation.
    ///
    /// # Errors
    /// Returns `InvalidInput` if the position does not exist.
    pub fn utf16_column(&self, position: Position) -> io::Result<usize> {
        self.validate_position(position)?;
        Ok(self.lines[position.line].chars().take(position.column).map(char::len_utf16).sum())
    }

    /// Convert a global UTF-16 offset (including original EOL units) to bytes.
    ///
    /// # Errors
    /// Returns `InvalidInput` for out-of-range or surrogate/CRLF-interior offsets.
    pub fn offset_from_utf16(&self, mut units: usize) -> io::Result<usize> {
        for (index, line) in self.lines.iter().enumerate() {
            let length = line.encode_utf16().count();
            if units <= length {
                return self.offset_at(self.position_from_utf16(index, units)?);
            }
            let separator = self.separators.get(index).map_or(0, String::len);
            if units < length + separator {
                return Err(invalid("offset splits a CRLF line ending"));
            }
            units -= length + separator;
        }
        Err(invalid("UTF-16 offset exceeds document length"))
    }

    /// Convert an exact global UTF-8 offset to UTF-16 units.
    ///
    /// # Errors
    /// Returns `InvalidInput` for an invalid byte or CRLF-interior boundary.
    pub fn offset_to_utf16(&self, offset: usize) -> io::Result<usize> {
        let position = self.position_at(offset)?;
        let before = self.lines[..position.line].iter().map(|line| line.encode_utf16().count()).sum::<usize>()
            + self.separators[..position.line].iter().map(String::len).sum::<usize>();
        Ok(before + self.utf16_column(position)?)
    }

    pub(super) fn validate_position(&self, position: Position) -> io::Result<()> {
        let line = self.lines.get(position.line).ok_or_else(|| invalid("line exceeds document length"))?;
        if position.column > line.chars().count() {
            return Err(invalid("column exceeds line length"));
        }
        Ok(())
    }

    pub(super) fn byte_offset(&self, position: Position) -> usize {
        let before =
            self.lines[..position.line].iter().map(String::len).sum::<usize>() + self.separators[..position.line].iter().map(String::len).sum::<usize>();
        before + self.lines[position.line].chars().take(position.column).map(char::len_utf8).sum::<usize>()
    }

    /// Extracted `text_between`: join with retained EOL rather than upstream "\n".
    pub(super) fn text_between(&self, start: Position, end: Position) -> String {
        if start.line == end.line {
            return self.lines[start.line].chars().skip(start.column).take(end.column - start.column).collect();
        }
        let mut text: String = self.lines[start.line].chars().skip(start.column).collect();
        for line in start.line..end.line {
            text.push_str(&self.separators[line]);
            if line + 1 < end.line {
                text.push_str(&self.lines[line + 1]);
            }
        }
        text.extend(self.lines[end.line].chars().take(end.column));
        text
    }
}
