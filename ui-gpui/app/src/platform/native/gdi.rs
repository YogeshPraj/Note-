//! Device-context bitmaps (DIB sections): the screen grab, the overlay's pictures and the tray icon's pixels.

use super::NativeError;
use super::ffi::{Rect, os_error};
use super::window::ScreenRect;
use crate::platform::capture::Shot;

const SRCCOPY: u32 = 0x00CC_0020;
const CAPTUREBLT: u32 = 0x4000_0000;
const DIB_RGB_COLORS: u32 = 0;
/// A grab larger than this (width x height x 4 bytes) is refused rather than exhausting memory.
const MAX_BYTES: usize = 256 * 1024 * 1024;

#[repr(C)]
struct BitmapInfo {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_pels: i32,
    y_pels: i32,
    colors_used: u32,
    colors_important: u32,
    colors: [u32; 1],
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: isize) -> isize;
    fn DeleteDC(dc: isize) -> i32;
    fn CreateDIBSection(dc: isize, info: *const BitmapInfo, usage: u32, bits: *mut *mut u8, section: isize, offset: u32) -> isize;
    fn SelectObject(dc: isize, object: isize) -> isize;
    fn DeleteObject(object: isize) -> i32;
    pub(super) fn BitBlt(dst: isize, x: i32, y: i32, w: i32, h: i32, src: isize, sx: i32, sy: i32, rop: u32) -> i32;
    pub(super) fn GdiFlush() -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetDC(hwnd: isize) -> isize;
    fn ReleaseDC(hwnd: isize, dc: isize) -> i32;
}

/// A 32-bit top-down bitmap whose pixels are bytes in memory (BGRA order), plus a memory device context.
#[derive(Debug)]
pub(super) struct DibSection {
    dc: isize,
    bitmap: isize,
    old: isize,
    bits: *mut u8,
    len: usize,
    pub width: i32,
    pub height: i32,
}

impl DibSection {
    pub fn new(width: i32, height: i32) -> Result<Self, NativeError> {
        let len = pixel_bytes(width, height)?;
        let info = BitmapInfo {
            size: size_of::<BitmapInfo>() as u32 - 4,
            width,
            height: -height,
            planes: 1,
            bit_count: 32,
            compression: 0,
            size_image: 0,
            x_pels: 0,
            y_pels: 0,
            colors_used: 0,
            colors_important: 0,
            colors: [0],
        };
        let mut bits = std::ptr::null_mut();
        // SAFETY: `info` is valid; a null device context is allowed with DIB_RGB_COLORS and `bits` is a valid out pointer.
        let bitmap = unsafe { CreateDIBSection(0, &raw const info, DIB_RGB_COLORS, &raw mut bits, 0, 0) };
        if bitmap == 0 || bits.is_null() {
            return Err(os_error("CreateDIBSection"));
        }
        // SAFETY: a null device context makes a context compatible with the screen.
        let dc = unsafe { CreateCompatibleDC(0) };
        if dc == 0 {
            let error = os_error("CreateCompatibleDC");
            // SAFETY: the bitmap was just created and is not selected anywhere.
            unsafe { DeleteObject(bitmap) };
            return Err(error);
        }
        // SAFETY: both handles are valid and owned here.
        let old = unsafe { SelectObject(dc, bitmap) };
        Ok(Self { dc, bitmap, old, bits, len, width, height })
    }

    /// A bitmap holding `rgba` (converted to BGRA).
    pub fn from_rgba(width: i32, height: i32, rgba: &[u8]) -> Result<Self, NativeError> {
        let mut dib = Self::new(width, height)?;
        if rgba.len() != dib.len {
            return Err(NativeError::InvalidInput("pixel data does not match the size"));
        }
        for (to, from) in dib.pixels_mut().chunks_exact_mut(4).zip(rgba.chunks_exact(4)) {
            to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
        }
        Ok(dib)
    }

    pub fn dc(&self) -> isize {
        self.dc
    }

    pub fn pixels(&self) -> &[u8] {
        // SAFETY: `bits` points to `len` bytes owned by the bitmap for as long as `self` lives.
        unsafe { std::slice::from_raw_parts(self.bits, self.len) }
    }

    pub fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in `pixels`, and `&mut self` makes the access exclusive.
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.len) }
    }

    /// The bitmap handle, unselected from its device context (icons need that). The bitmap stays owned by `self`.
    pub fn bitmap_for_icon(&mut self) -> isize {
        if self.old != 0 {
            // SAFETY: restores the context's original bitmap.
            unsafe { SelectObject(self.dc, self.old) };
            self.old = 0;
        }
        self.bitmap
    }
}

impl Drop for DibSection {
    fn drop(&mut self) {
        // SAFETY: every handle is owned by this value; the bitmap is released from the context before deleting it.
        unsafe {
            if self.old != 0 {
                SelectObject(self.dc, self.old);
            }
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}

fn pixel_bytes(width: i32, height: i32) -> Result<usize, NativeError> {
    let (w, h) = (usize::try_from(width), usize::try_from(height));
    match (w, h) {
        (Ok(w), Ok(h)) if w > 0 && h > 0 => {
            w.checked_mul(h).and_then(|n| n.checked_mul(4)).filter(|&n| n <= MAX_BYTES).ok_or(NativeError::InvalidInput("the picture is too large"))
        }
        _ => Err(NativeError::InvalidInput("the picture has no size")),
    }
}

struct ScreenDc(isize);

impl Drop for ScreenDc {
    fn drop(&mut self) {
        // SAFETY: the context came from `GetDC(0)` and is released once.
        unsafe { ReleaseDC(0, self.0) };
    }
}

/// Copy `area` of the virtual screen (everything visible there, including layered windows) as an opaque RGBA picture.
///
/// This reads other programs' pixels; only call it for a capture the user asked for, and keep the result in memory.
///
/// # Errors
/// The area is empty or too large, or the system refused the copy (for example a locked desktop).
pub(crate) fn grab_screen(area: ScreenRect) -> Result<Shot, NativeError> {
    let dib = DibSection::new(area.width, area.height)?;
    // SAFETY: `GetDC(0)` returns the screen context or 0, which is checked.
    let screen = ScreenDc(unsafe { GetDC(0) });
    if screen.0 == 0 {
        return Err(os_error("GetDC"));
    }
    // SAFETY: both contexts are valid for the call.
    let copied = unsafe { BitBlt(dib.dc, 0, 0, area.width, area.height, screen.0, area.x, area.y, SRCCOPY | CAPTUREBLT) };
    if copied == 0 {
        return Err(os_error("BitBlt"));
    }
    // SAFETY: flushes batched drawing so that the pixels are final before reading them.
    unsafe { GdiFlush() };
    let rgba = dib.pixels().chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], 255]).collect();
    let (width, height) = (u32::try_from(area.width), u32::try_from(area.height));
    Shot::new(area.x, area.y, width.map_err(|_| NativeError::InvalidInput("width"))?, height.map_err(|_| NativeError::InvalidInput("height"))?, rgba)
}

/// A rectangle for drawing calls.
pub(super) fn rect(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect { left: x, top: y, right: x + w, bottom: y + h }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmaps_convert_pixels_and_refuse_bad_sizes() {
        let dib = DibSection::from_rgba(2, 1, &[1, 2, 3, 255, 4, 5, 6, 255]).unwrap();
        assert_eq!(dib.pixels(), [3, 2, 1, 255, 6, 5, 4, 255]);
        assert!(DibSection::from_rgba(2, 1, &[0; 4]).is_err());
        assert!(DibSection::new(0, 5).is_err());
        assert!(DibSection::new(60_000, 60_000).is_err());
    }
}
