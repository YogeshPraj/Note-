//! Clipboard pictures: bounded extraction, conversion and RGBA preparation for the page overlay. Runs on a worker.
use gpui_kit::{ClipboardEntry, ClipboardItem};
use notepp_core::{image, textools};
use std::{fmt, path::Path};

const MAX_BYTES: usize = 64 * 1024 * 1024;
/// A pasted overlay travels as base64 RGBA, so it is bounded well below the page's own canvas limit.
const MAX_OVERLAY_PIXELS: u64 = 16_000_000;

#[derive(Debug)]
pub(crate) enum ClipError {
    NoPicture,
    TooLarge,
    Unreadable(String),
}

impl fmt::Display for ClipError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoPicture => f.write_str("The clipboard has no picture."),
            Self::TooLarge => f.write_str("The clipboard picture is too large to paste."),
            Self::Unreadable(why) => write!(f, "The clipboard picture cannot be read: {why}"),
        }
    }
}

impl std::error::Error for ClipError {}

#[derive(Debug)]
pub(crate) struct Overlay {
    pub width: u32,
    pub height: u32,
    pub rgba_b64: String,
}

/// The encoded bytes of the first clipboard picture, copied out so the clipboard item need not cross threads.
pub(crate) fn picture_bytes(item: &ClipboardItem) -> Option<Vec<u8>> {
    item.entries().iter().find_map(|entry| match entry {
        ClipboardEntry::Image(picture) => Some(picture.bytes.clone()),
        _ => None,
    })
}

/// A PNG for the picture: as-is when it already is one, else converted.
pub(crate) fn png(bytes: &[u8]) -> Result<Vec<u8>, ClipError> {
    if bytes.is_empty() {
        return Err(ClipError::NoPicture);
    }
    if bytes.len() > MAX_BYTES {
        return Err(ClipError::TooLarge);
    }
    image::encode_for(bytes, Path::new("clipboard.png")).map_err(ClipError::Unreadable)
}

/// Page-ready content (base64 of a picture the page can show) for a new picture tab.
pub(crate) fn tab_content(bytes: &[u8]) -> Result<String, ClipError> {
    Ok(image::to_content(&png(bytes)?))
}

/// Decoded RGBA pixels (`width`, `height`, bytes) for a checked native clipboard write.
pub(crate) fn rgba(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), ClipError> {
    image::decode_export_png(&png(bytes)?).map_err(|error| ClipError::Unreadable(error.to_string()))
}

/// RGBA pixels for the editor's paste overlay.
pub(crate) fn overlay(bytes: &[u8]) -> Result<Overlay, ClipError> {
    let (width, height, rgba) = image::decode_export_png(&png(bytes)?).map_err(|error| ClipError::Unreadable(error.to_string()))?;
    if u64::from(width) * u64::from(height) > MAX_OVERLAY_PIXELS {
        return Err(ClipError::TooLarge);
    }
    Ok(Overlay { width, height, rgba_b64: textools::base64_encode(&rgba) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_oversized_and_garbage_pictures_are_refused() {
        assert!(matches!(png(&[]), Err(ClipError::NoPicture)));
        assert!(matches!(png(&vec![0; MAX_BYTES + 1]), Err(ClipError::TooLarge)));
        assert!(matches!(overlay(b"not a picture"), Err(ClipError::Unreadable(_))));
    }
}
