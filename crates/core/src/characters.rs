//! Character-table values shared by native shells.

const CONTROL_NAMES: [&str; 32] = [
    "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "TAB", "LF", "VT", "FF", "CR", "SO", "SI", "DLE", "DC1", "DC2", "DC3", "DC4", "NAK", "SYN",
    "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US",
];

/// Windows-1252 character represented by a byte value.
pub fn char_for(value: u8) -> char {
    if value < 128 { char::from(value) } else { encoding_rs::WINDOWS_1252.decode(&[value]).0.chars().next().unwrap_or('?') }
}

/// Display control names and suppress unmapped Windows-1252 controls.
pub fn label_for(value: u8) -> String {
    match value {
        0..=31 => CONTROL_NAMES[usize::from(value)].to_owned(),
        127 => "DEL".into(),
        128..=159 if char_for(value) == '\u{FFFD}' || char_for(value).is_control() => String::new(),
        _ => char_for(value).to_string(),
    }
}
