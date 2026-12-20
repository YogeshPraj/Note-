//! A captured picture as encoded PNG bytes, ready for a new picture tab. The core picture helper converts from any
//! format by file extension, so the capture is wrapped as an uncompressed 24-bit bitmap and converted on the way out.

use std::io;
use std::path::Path;

use super::Shot;

const FILE_HEADER: usize = 14;
const INFO_HEADER: usize = 40;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// The capture as a bottom-up 24-bit BMP (the screen has no transparency, so alpha is dropped).
pub(crate) fn bmp_bytes(shot: &Shot) -> io::Result<Vec<u8>> {
    let (width, height) = (usize::try_from(shot.width).map_err(io::Error::other)?, usize::try_from(shot.height).map_err(io::Error::other)?);
    let stride = width.checked_mul(3).and_then(|n| n.checked_add(3)).ok_or_else(|| invalid("capture too wide"))? & !3;
    let pixels = stride.checked_mul(height).ok_or_else(|| invalid("capture too large"))?;
    let total = pixels.checked_add(FILE_HEADER + INFO_HEADER).ok_or_else(|| invalid("capture too large"))?;
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&u32::try_from(total).map_err(|_| invalid("capture too large"))?.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&u32::try_from(FILE_HEADER + INFO_HEADER).map_err(io::Error::other)?.to_le_bytes());
    out.extend_from_slice(&u32::try_from(INFO_HEADER).map_err(io::Error::other)?.to_le_bytes());
    out.extend_from_slice(&i32::try_from(shot.width).map_err(io::Error::other)?.to_le_bytes());
    out.extend_from_slice(&i32::try_from(shot.height).map_err(io::Error::other)?.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&u32::try_from(pixels).map_err(|_| invalid("capture too large"))?.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for row in shot.rgba.chunks_exact(width.checked_mul(4).ok_or_else(|| invalid("capture too wide"))?.max(4)).rev() {
        let before = out.len();
        for px in row.chunks_exact(4) {
            out.extend_from_slice(&[px[2], px[1], px[0]]);
        }
        out.resize(before + stride, 0);
    }
    Ok(out)
}

/// The capture as PNG bytes. Run on a worker: large screens take a moment.
///
/// # Errors
/// The picture is empty or too large, or the encoder refuses it.
pub(crate) fn encode_png(shot: &Shot) -> io::Result<Vec<u8>> {
    if shot.width == 0 || shot.height == 0 {
        return Err(invalid("the capture is empty"));
    }
    notepp_core::image::encode_for(&bmp_bytes(shot)?, Path::new("capture.png")).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_capture_round_trips_through_png_with_odd_row_padding() {
        let rgba: Vec<u8> = (0..3u8 * 2).flat_map(|i| [i * 10 + 1, i * 10 + 2, i * 10 + 3, 255]).collect();
        let shot = Shot::new(0, 0, 3, 2, rgba.clone()).unwrap();
        let png = encode_png(&shot).unwrap();
        let (w, h, decoded) = notepp_core::image::decode_export_png(&png).unwrap();
        assert_eq!((w, h), (3, 2));
        assert_eq!(decoded, rgba);
    }
}
