//! Captured screen pixels as a picture file the editor can open. A 24-bit BMP needs no encoder dependency; `tab_content` converts it to PNG.
use super::clipboard::ClipError;

const MAX_PIXELS: usize = 64_000_000;
const MAX_BLANK_PIXELS: usize = 16_000_000;

/// A top-down 24-bit BMP for opaque RGBA8 pixels.
fn bmp(width: u32, height: u32, rgba: &[u8]) -> Result<Vec<u8>, ClipError> {
    let (w, h) = (usize::try_from(width).map_err(|_| ClipError::TooLarge)?, usize::try_from(height).map_err(|_| ClipError::TooLarge)?);
    let pixels = w.checked_mul(h).filter(|pixels| *pixels > 0 && *pixels <= MAX_PIXELS).ok_or(ClipError::TooLarge)?;
    if rgba.len() != pixels.checked_mul(4).ok_or(ClipError::TooLarge)? {
        return Err(ClipError::Unreadable("the captured pixel buffer does not match its size".into()));
    }
    let stride = (w * 3).div_ceil(4) * 4;
    let image_size = stride * h;
    let file_size = u32::try_from(54 + image_size).map_err(|_| ClipError::TooLarge)?;
    let mut out = Vec::with_capacity(54 + image_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&file_size.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&i32::try_from(width).map_err(|_| ClipError::TooLarge)?.to_le_bytes());
    out.extend_from_slice(&(-i32::try_from(height).map_err(|_| ClipError::TooLarge)?).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&u32::try_from(image_size).map_err(|_| ClipError::TooLarge)?.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for row in rgba.chunks_exact(w * 4) {
        for pixel in row.as_chunks::<4>().0 {
            out.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
        out.resize(out.len() + (stride - w * 3), 0);
    }
    Ok(out)
}

/// A solid-colour picture for the `new_picture` page tool, as a BMP the picture pipeline converts to PNG. Limited to 16 megapixels.
pub(crate) fn blank_bmp(width: u32, height: u32, rgb: [u8; 3]) -> Result<Vec<u8>, ClipError> {
    let pixels = usize::try_from(width).ok().zip(usize::try_from(height).ok()).and_then(|(w, h)| w.checked_mul(h)).filter(|p| *p <= MAX_BLANK_PIXELS);
    let pixels = pixels.ok_or(ClipError::TooLarge)?;
    let rgba: Vec<u8> = std::iter::repeat_n([rgb[0], rgb[1], rgb[2], 255], pixels).flatten().collect();
    bmp(width, height, &rgba)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_pictures_are_solid_and_bounded() {
        let png = super::super::clipboard::png(&blank_bmp(4, 2, [10, 20, 30]).unwrap_or_default()).unwrap_or_default();
        let decoded = notepp_core::image::decode_export_png(&png).ok();
        assert_eq!(decoded.as_ref().map(|(w, h, _)| (*w, *h)), Some((4, 2)));
        assert_eq!(decoded.map(|(_, _, pixels)| pixels[..4].to_vec()), Some(vec![10, 20, 30, 255]));
        assert!(blank_bmp(0, 4, [0; 3]).is_err() && blank_bmp(5000, 5000, [0; 3]).is_err());
    }

    #[test]
    fn captured_pixels_round_trip_through_the_picture_pipeline() {
        let rgba = [255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255];
        let bytes = bmp(3, 1, &rgba).unwrap_or_default();
        let png = super::super::clipboard::png(&bytes).unwrap_or_default();
        let decoded = notepp_core::image::decode_export_png(&png).ok();
        assert_eq!(decoded.as_ref().map(|(w, h, _)| (*w, *h)), Some((3, 1)));
        assert_eq!(decoded.map(|(_, _, pixels)| pixels[..4].to_vec()), Some(vec![255, 0, 0, 255]));
    }

    #[test]
    fn mismatched_or_empty_buffers_are_refused() {
        assert!(bmp(2, 2, &[0; 4]).is_err());
        assert!(bmp(0, 5, &[]).is_err());
    }
}
