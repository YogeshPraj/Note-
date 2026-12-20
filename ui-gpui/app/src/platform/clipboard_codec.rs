//! Pure framing for the private binary-text clipboard formats, and terminator handling for HTML and RTF.
//!
//! The older application wrote raw bytes under `Note++ Binary Text`; that format is still published unchanged so both
//! applications can read each other's copies. Beside it the exact payload goes under [`FRAMED_FORMAT`] as `NPPB`, a version
//! byte, the payload length as u64 little-endian, then the payload, so embedded NUL bytes and the exact length survive
//! `GlobalAlloc` rounding. Reading prefers the frame, then falls back to the raw bytes, which are returned whole and never
//! trimmed because their exact length cannot be known.

use std::fmt;
use std::io;

use notepp_core::tables::BINARY_FORMAT;

const MAGIC: [u8; 4] = *b"NPPB";
const VERSION: u8 = 1;
/// The versioned private format that carries the exact payload; [`BINARY_FORMAT`] itself keeps the older raw bytes.
pub(crate) const FRAMED_FORMAT: &str = "Note++ Binary Text v1";
/// Bytes before the payload: magic, version and length.
pub(crate) const HEADER: usize = MAGIC.len() + 1 + 8;

/// Why a clipboard payload was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CodecError {
    /// The content is larger than the caller's limit; nothing was allocated or copied.
    TooLarge { size: usize, cap: usize },
    /// The block does not start with the frame marker.
    NotFramed,
    /// The frame announces more bytes than the clipboard holds.
    Truncated,
    /// The frame was written by a newer version of the application.
    UnsupportedVersion(u8),
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { size, cap } => write!(f, "The clipboard content is {size} bytes; at most {cap} are accepted."),
            Self::NotFramed => f.write_str("The clipboard content is not in the expected format."),
            Self::Truncated => f.write_str("The clipboard content is shorter than its header says."),
            Self::UnsupportedVersion(version) => write!(f, "The clipboard content uses format version {version}, which this version cannot read."),
        }
    }
}

impl std::error::Error for CodecError {}

impl From<CodecError> for io::Error {
    fn from(error: CodecError) -> Self {
        Self::new(io::ErrorKind::InvalidData, error)
    }
}

/// The framed bytes to publish under [`FRAMED_FORMAT`] for a binary payload.
pub(crate) fn encode_binary(payload: &[u8]) -> Vec<u8> {
    let mut framed = Vec::with_capacity(HEADER.saturating_add(payload.len()));
    framed.extend_from_slice(&MAGIC);
    framed.push(VERSION);
    framed.extend_from_slice(&u64::try_from(payload.len()).unwrap_or(u64::MAX).to_le_bytes());
    framed.extend_from_slice(payload);
    framed
}

/// The most raw bytes worth reading from the clipboard format `name` when the payload may be `cap` bytes.
pub(crate) fn raw_limit(name: &str, cap: usize) -> usize {
    if name == FRAMED_FORMAT { cap.saturating_add(HEADER) } else { cap }
}

/// The payload of `raw` read from the plain format `name`: HTML and RTF lose their terminator, while the legacy binary
/// format (raw bytes written by the older application) is returned whole.
///
/// # Errors
/// The payload exceeds `cap`.
pub(crate) fn decode_plain(name: &str, raw: &[u8], cap: usize) -> Result<Vec<u8>, CodecError> {
    within(if name == BINARY_FORMAT { raw } else { trim_terminator(raw) }, cap)
}

/// The payload of a [`FRAMED_FORMAT`] block.
///
/// # Errors
/// The frame is missing, truncated or of an unknown version, or the payload exceeds `cap`.
pub(crate) fn decode_framed(raw: &[u8], cap: usize) -> Result<Vec<u8>, CodecError> {
    let Some(rest) = raw.strip_prefix(&MAGIC) else { return Err(CodecError::NotFramed) };
    let (Some(&version), Some(length)) = (rest.first(), rest.get(1..9)) else { return Err(CodecError::Truncated) };
    if version != VERSION {
        return Err(CodecError::UnsupportedVersion(version));
    }
    let mut bytes = [0; 8];
    bytes.copy_from_slice(length);
    let size = usize::try_from(u64::from_le_bytes(bytes)).unwrap_or(usize::MAX);
    if size > cap {
        return Err(CodecError::TooLarge { size, cap });
    }
    rest.get(9..).and_then(|body| body.get(..size)).map(<[u8]>::to_vec).ok_or(CodecError::Truncated)
}

fn within(bytes: &[u8], cap: usize) -> Result<Vec<u8>, CodecError> {
    if bytes.len() > cap { Err(CodecError::TooLarge { size: bytes.len(), cap }) } else { Ok(bytes.to_vec()) }
}

/// HTML and RTF are NUL-terminated (and may be padded by the allocator); the terminator is not content.
fn trim_terminator(bytes: &[u8]) -> &[u8] {
    let end = bytes.iter().rposition(|&byte| byte != 0).map_or(0, |last| last + 1);
    &bytes[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn framed_binary_round_trips_embedded_and_trailing_nuls_exactly_despite_padding() {
        let payload = b"a\0b\0\0";
        let mut raw = encode_binary(payload);
        raw.extend_from_slice(&[0; 7]);
        assert_eq!(decode_framed(&raw, 64).unwrap(), payload);
        assert_eq!(decode_framed(&encode_binary(b""), 64).unwrap(), b"");
    }

    #[test]
    fn legacy_raw_binary_is_returned_whole_but_html_and_rtf_lose_terminators() {
        assert_eq!(decode_plain(BINARY_FORMAT, b"old\0", 64).unwrap(), b"old\0");
        // User bytes that happen to start with the frame marker are content, not a frame.
        assert_eq!(decode_plain(BINARY_FORMAT, b"NPPB\0\xff\xff", 64).unwrap(), b"NPPB\0\xff\xff");
        assert_eq!(decode_plain("HTML Format", b"<p>x</p>\0\0\0", 64).unwrap(), b"<p>x</p>");
        assert_eq!(decode_plain("Rich Text Format", b"{\\rtf1 a}\0", 64).unwrap(), b"{\\rtf1 a}");
        assert_eq!(decode_plain("Rich Text Format", b"\0\0", 64).unwrap(), b"");
    }

    #[test]
    fn bad_frames_and_oversize_payloads_are_typed_errors() {
        let framed = encode_binary(b"abcdef");
        assert_eq!(decode_framed(&framed[..framed.len() - 1], 64), Err(CodecError::Truncated));
        assert_eq!(decode_framed(&framed[..6], 64), Err(CodecError::Truncated));
        assert_eq!(decode_framed(b"raw bytes", 64), Err(CodecError::NotFramed));
        assert_eq!(decode_framed(&framed, 5), Err(CodecError::TooLarge { size: 6, cap: 5 }));
        let mut newer = framed;
        newer[4] = 9;
        assert_eq!(decode_framed(&newer, 64), Err(CodecError::UnsupportedVersion(9)));
        assert_eq!(decode_plain("HTML Format", b"0123456789", 4), Err(CodecError::TooLarge { size: 10, cap: 4 }));
    }

    #[test]
    fn the_raw_read_limit_leaves_room_for_the_frame_only_for_the_framed_format() {
        assert_eq!(raw_limit(FRAMED_FORMAT, 10), 10 + HEADER);
        assert_eq!(raw_limit(BINARY_FORMAT, 10), 10);
    }
}
