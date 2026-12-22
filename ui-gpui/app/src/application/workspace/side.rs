//! The data of the right-hand side panels (Documents, Functions, Characters) and the character table.
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Documents,
    Functions,
    Characters,
    Clipboard,
}

impl Kind {
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::Documents => "Document List",
            Self::Functions => "Function List",
            Self::Characters => "Character Panel",
            Self::Clipboard => "Clipboard History",
        }
    }

    /// What the panel says while it has no rows.
    pub(crate) fn empty(self) -> &'static str {
        match self {
            Self::Documents => "No open documents",
            Self::Functions => "No functions in this document",
            Self::Characters => "No characters",
            Self::Clipboard => "Nothing copied yet",
        }
    }
}

/// One row; `target` is what activating it means for its kind: a page index, a 1-based line or a byte value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SideRow {
    pub(crate) label: String,
    pub(crate) hint: String,
    pub(crate) target: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct SidePane {
    pub(crate) kind: Kind,
    pub(crate) rows: Rc<Vec<SideRow>>,
    /// The row to show as current, when there is one.
    pub(crate) current: Option<usize>,
}

const CONTROL_NAMES: [&str; 32] = [
    "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "TAB", "LF", "VT", "FF", "CR", "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN",
    "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US",
];

/// Windows-1252 for 0x80..=0x9F; the five undefined positions are NUL.
const WINDOWS_1252_HIGH: [char; 32] = [
    '\u{20AC}', '\0', '\u{201A}', '\u{0192}', '\u{201E}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{02C6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\0',
    '\u{017D}', '\0', '\0', '\u{2018}', '\u{2019}', '\u{201C}', '\u{201D}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{02DC}', '\u{2122}', '\u{0161}', '\u{203A}',
    '\u{0153}', '\0', '\u{017E}', '\u{0178}',
];

/// The character a table row stands for: ASCII, Windows-1252 for 0x80..=0x9F and Latin-1 above; None for unmapped bytes.
pub(crate) fn char_for(byte: u8) -> Option<char> {
    match byte {
        0x80..=0x9F => Some(WINDOWS_1252_HIGH[usize::from(byte - 0x80)]).filter(|c| *c != '\0'),
        _ => Some(char::from(byte)),
    }
}

/// What the Char column shows: a control code's name, DEL, nothing for unmapped bytes, else the character.
pub(crate) fn label_for(byte: u8) -> String {
    match byte {
        0..=31 => CONTROL_NAMES[usize::from(byte)].to_owned(),
        127 => "DEL".to_owned(),
        _ => char_for(byte).map(String::from).unwrap_or_default(),
    }
}

pub(crate) fn character_rows() -> Vec<SideRow> {
    (0..=255u8).map(|byte| SideRow { label: format!("{byte:>3}  {byte:02X}  {}", label_for(byte)), hint: String::new(), target: usize::from(byte) }).collect()
}

/// The text a Characters row inserts; control codes insert themselves, unmapped bytes insert nothing.
pub(crate) fn insertion(byte: usize) -> Option<String> {
    u8::try_from(byte).ok().and_then(char_for).map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_a_row_per_byte_with_names_and_windows_1252() {
        let rows = character_rows();
        assert_eq!(rows.len(), 256);
        assert!(rows[9].label.ends_with("TAB") && rows[127].label.ends_with("DEL"));
        assert_eq!(char_for(0x80), Some('\u{20AC}'));
        assert_eq!(char_for(0x81), None);
        assert_eq!(char_for(0xE9), Some('\u{E9}'));
    }

    #[test]
    fn activating_inserts_the_character_and_unmapped_or_out_of_range_rows_do_nothing() {
        assert_eq!(insertion(65).as_deref(), Some("A"));
        assert_eq!(insertion(0x8D), None);
        assert_eq!(insertion(300), None);
    }
}
