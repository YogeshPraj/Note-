//! Bounded picture decoding for worker jobs and clipboard transfers.

use std::io::Cursor;

use crate::error::Error;

fn decode(bytes: &[u8], path: Option<&std::path::Path>) -> Result<image::DynamicImage, Error> {
    if crate::num::to_u64(bytes.len()) > super::MAX_FILE_BYTES {
        return Err(Error::InvalidRequest("Picture exceeds 64 MiB.".into()));
    }
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| Error::Corrupt(e.to_string()))?;
    if reader.format().is_none()
        && let Some(path) = path
    {
        let hint = if super::extension_of(path).as_deref() == Some("icb") { Some(image::ImageFormat::Tga) } else { image::ImageFormat::from_path(path).ok() };
        if let Some(format) = hint {
            reader.set_format(format);
        }
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16000);
    limits.max_image_height = Some(16000);
    limits.max_alloc = Some(256_000_000);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|e| Error::Corrupt(format!("Cannot read picture: {e}")))?;
    validate_size(decoded.width(), decoded.height())?;
    Ok(decoded)
}

fn validate_size(width: u32, height: u32) -> Result<(), Error> {
    if width == 0 || height == 0 || width > 16000 || height > 16000 || u64::from(width) * u64::from(height) > 64_000_000 {
        return Err(Error::InvalidRequest("Picture exceeds the canvas limit (16000 pixels per side / 64 million pixels).".into()));
    }
    Ok(())
}

/// Validate a complete picture before handing it to the page, converting unsupported browser formats to PNG.
///
/// # Errors
/// The file is corrupt, unsupported, oversized, or cannot be converted.
pub fn for_page(bytes: &[u8]) -> Result<Vec<u8>, Error> {
    for_file(bytes, None)
}

/// Prepare a complete picture, using its filename when the format has no reliable signature.
///
/// # Errors
/// The file is corrupt, unsupported, oversized, or cannot be converted.
pub fn for_file(bytes: &[u8], path: Option<&std::path::Path>) -> Result<Vec<u8>, Error> {
    let decoded = decode(bytes, path)?;
    if super::sniff_mime(bytes).is_some() {
        return Ok(bytes.to_vec());
    }
    let mut out = Cursor::new(Vec::new());
    decoded.write_to(&mut out, image::ImageFormat::Png).map_err(|e| Error::Corrupt(format!("Cannot prepare picture: {e}")))?;
    Ok(out.into_inner())
}

/// Decode clipboard picture bytes as bounded RGBA pixels.
///
/// # Errors
/// The picture is corrupt, unsupported or exceeds the editor's canvas limits.
pub fn pixels(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), Error> {
    let rgba = decode(bytes, None)?.into_rgba8();
    Ok((rgba.width(), rgba.height(), rgba.into_raw()))
}

/// Encode validated clipboard RGBA pixels as PNG.
///
/// # Errors
/// Dimensions or pixel counts are invalid, or PNG encoding fails.
pub fn png(width: u32, height: u32, rgba: Vec<u8>) -> Result<Vec<u8>, Error> {
    validate_size(width, height)?;
    let picture = image::RgbaImage::from_raw(width, height, rgba).ok_or_else(|| Error::InvalidRequest("Invalid picture pixel data.".into()))?;
    let mut out = Cursor::new(Vec::new());
    picture.write_to(&mut out, image::ImageFormat::Png).map_err(|e| Error::Corrupt(format!("Cannot encode picture: {e}")))?;
    Ok(out.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signatures_alone_do_not_make_a_valid_picture() {
        assert!(for_page(b"\x89PNG\r\n\x1a\n").is_err());
        assert!(for_page(b"\xff\xd8\xff").is_err());
        let png = png(2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
        assert_eq!(for_page(&png).unwrap(), png);
        assert_eq!(pixels(&png).unwrap(), (2, 1, vec![1, 2, 3, 255, 4, 5, 6, 255]));
    }

    #[test]
    fn all_clipboard_entry_points_enforce_canvas_and_pixel_counts() {
        assert!(png(0, 1, vec![]).is_err());
        assert!(png(16001, 1, vec![]).is_err());
        assert!(png(8001, 8000, vec![]).is_err());
        assert!(png(2, 1, vec![0; 4]).is_err());
        let wide = image::RgbaImage::from_pixel(16001, 1, image::Rgba([1, 2, 3, 255]));
        let mut bytes = Cursor::new(Vec::new());
        wide.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        assert!(for_page(bytes.get_ref()).is_err());
        assert!(pixels(bytes.get_ref()).is_err());
    }
}
