//! Rich preview clipboard payloads: `CF_HTML` with plain text, and a bottom-up 24-bit DIB bitmap.
use super::{Format, Item, publish};
use std::io;

const MAX_PIXELS: u64 = 64_000_000;
const HEADER: usize = 40;

/// Wrap an HTML fragment in the Windows "HTML Format" envelope; offsets count UTF-8 bytes.
pub(crate) fn html_format(fragment: &str) -> String {
    let header =
        |start, end, fs, fe| format!("Version:1.0\r\nStartHTML:{start:010}\r\nEndHTML:{end:010}\r\nStartFragment:{fs:010}\r\nEndFragment:{fe:010}\r\n");
    let prefix = "<html><body><!--StartFragment-->";
    let suffix = "<!--EndFragment--></body></html>";
    let start = header(0, 0, 0, 0).len();
    let fs = start + prefix.len();
    let fe = fs + fragment.len();
    let end = fe + suffix.len();
    format!("{}{prefix}{fragment}{suffix}", header(start, end, fs, fe))
}

/// A packed DIB (`BITMAPINFOHEADER` plus pixels); transparency is composited over white.
///
/// # Errors
/// Dimensions are empty, over 64 million pixels, or do not match the RGBA length.
pub(crate) fn dib(width: u32, height: u32, rgba: &[u8]) -> io::Result<Vec<u8>> {
    let invalid = |reason: &str| io::Error::new(io::ErrorKind::InvalidInput, reason.to_owned());
    let pixels = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 || pixels > MAX_PIXELS {
        return Err(invalid("The image is empty or exceeds 64 million pixels."));
    }
    let columns = usize::try_from(width).map_err(io::Error::other)?;
    let rows = usize::try_from(height).map_err(io::Error::other)?;
    if rgba.len() != columns.checked_mul(rows).and_then(|count| count.checked_mul(4)).ok_or_else(|| invalid("The image size overflows."))? {
        return Err(invalid("The image pixel buffer does not match its dimensions."));
    }
    let stride = columns.checked_mul(3).and_then(|bytes| bytes.checked_add(3)).ok_or_else(|| invalid("The image size overflows."))? & !3;
    let size = stride.checked_mul(rows).ok_or_else(|| invalid("The image size overflows."))?;
    let mut out = Vec::with_capacity(HEADER + size);
    out.extend_from_slice(&40_u32.to_le_bytes());
    out.extend_from_slice(&i32::try_from(width).map_err(io::Error::other)?.to_le_bytes());
    out.extend_from_slice(&i32::try_from(height).map_err(io::Error::other)?.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&24_u16.to_le_bytes());
    out.extend_from_slice(&0_u32.to_le_bytes());
    out.extend_from_slice(&u32::try_from(size).map_err(io::Error::other)?.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for row in rgba.chunks_exact(columns * 4).rev() {
        let start = out.len();
        for pixel in row.as_chunks::<4>().0 {
            let alpha = u32::from(pixel[3]);
            let blend = |channel: u8| u8::try_from((u32::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255).unwrap_or(u8::MAX);
            out.extend_from_slice(&[blend(pixel[2]), blend(pixel[1]), blend(pixel[0])]);
        }
        out.resize(start + stride, 0);
    }
    Ok(out)
}

/// Publish an HTML fragment together with its plain-text alternative.
///
/// # Errors
/// Staging, clipboard or ownership failures; nothing is partially published after a staging error.
pub(crate) fn copy_html(owner: isize, fragment: &str, text: &str) -> io::Result<()> {
    if fragment.contains('\0') {
        return Err(io::Error::other("Clipboard HTML cannot contain NUL bytes."));
    }
    let mut html = html_format(fragment).into_bytes();
    html.push(0);
    publish(owner, &[Item::text(text)?, Item { format: Format::Html, bytes: html }])
}

/// Publish decoded RGBA pixels as a bitmap.
///
/// # Errors
/// Invalid dimensions, clipboard or ownership failures.
pub(crate) fn copy_image(owner: isize, width: u32, height: u32, rgba: &[u8]) -> io::Result<()> {
    publish(owner, &[Item { format: Format::Dib, bytes: dib(width, height, rgba)? }])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rich_clipboard_offsets_count_utf8_bytes() {
        let fragment = "<h1>caf\u{e9}</h1><p>text</p>";
        assert_eq!(notepp_core::textools::html_fragment(html_format(fragment).as_bytes()), fragment);
    }

    #[test]
    fn dib_is_bottom_up_bgr_padded_and_composited_over_white() {
        let rgba = [255, 0, 0, 255, 0, 255, 0, 0, 0, 0, 255, 255, 10, 20, 30, 255];
        let bitmap = dib(2, 2, &rgba).unwrap();
        assert_eq!(&bitmap[..4], &40_u32.to_le_bytes());
        assert_eq!(bitmap.len(), HEADER + 16);
        // Bottom row first: blue then opaque-ish (10,20,30) as BGR, padded to 8 bytes.
        assert_eq!(&bitmap[HEADER..HEADER + 8], &[255, 0, 0, 30, 20, 10, 0, 0]);
        assert_eq!(&bitmap[HEADER + 8..HEADER + 14], &[0, 0, 255, 255, 255, 255]);
    }

    #[test]
    fn dib_rejects_empty_oversized_and_mismatched_images() {
        assert!(dib(0, 1, &[]).is_err());
        assert!(dib(1, 1, &[0; 3]).is_err());
        assert!(dib(8001, 8001, &[]).is_err());
    }
}
