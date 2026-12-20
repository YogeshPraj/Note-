//! A copy of part of the screen, held only in memory.

use std::fmt;

/// An opaque RGBA picture and the screen position of its top-left corner.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Shot {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    /// `width * height * 4` bytes, row by row, top to bottom.
    pub rgba: Vec<u8>,
}

// Pixels are other programs' content: never print them.
impl fmt::Debug for Shot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Shot {{ x: {}, y: {}, {}x{} }}", self.x, self.y, self.width, self.height)
    }
}

impl Shot {
    /// # Errors
    /// `rgba` does not hold exactly `width * height` pixels.
    pub fn new(x: i32, y: i32, width: u32, height: u32, rgba: Vec<u8>) -> Result<Self, crate::platform::native::NativeError> {
        let expected = usize::try_from(width).ok().zip(usize::try_from(height).ok()).and_then(|(w, h)| w.checked_mul(h)?.checked_mul(4));
        if expected != Some(rgba.len()) {
            return Err(crate::platform::native::NativeError::InvalidInput("pixel data does not match the picture size"));
        }
        Ok(Self { x, y, width, height, rgba })
    }

    /// The part from (x, y), `w` by `h` pixels, cut down to what lies inside the picture; `None` when nothing is left.
    pub fn crop(&self, x: u32, y: u32, w: u32, h: u32) -> Option<Self> {
        let (x, y) = (x.min(self.width), y.min(self.height));
        let (w, h) = (w.min(self.width - x), h.min(self.height - y));
        if w == 0 || h == 0 {
            return None;
        }
        let to = |v: u32| usize::try_from(v).ok();
        let (stride, row_len) = (to(self.width)? * 4, to(w)? * 4);
        let mut rgba = Vec::with_capacity(row_len * to(h)?);
        for row in y..y + h {
            let from = to(row)? * stride + to(x)? * 4;
            rgba.extend_from_slice(self.rgba.get(from..from + row_len)?);
        }
        Some(Self { x: self.x + i32::try_from(x).ok()?, y: self.y + i32::try_from(y).ok()?, width: w, height: h, rgba })
    }

    /// The same picture darker (40%): what lies outside the chosen region.
    pub fn dimmed_rgba(&self) -> Vec<u8> {
        self.rgba.chunks_exact(4).flat_map(|p| [dim(p[0]), dim(p[1]), dim(p[2]), 255]).collect()
    }
}

fn dim(value: u8) -> u8 {
    u8::try_from(u16::from(value) * 2 / 5).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> Shot {
        let rgba = (0..12u8).flat_map(|i| [i, i, i, 255]).collect();
        Shot::new(100, 50, 4, 3, rgba).unwrap()
    }

    #[test]
    fn size_is_checked_and_pixels_are_not_printed() {
        assert!(Shot::new(0, 0, 2, 2, vec![0; 15]).is_err());
        assert_eq!(format!("{:?}", picture()), "Shot { x: 100, y: 50, 4x3 }");
    }

    #[test]
    fn crop_copies_the_right_pixels_clamps_and_offsets() {
        let part = picture().crop(1, 1, 2, 2).unwrap();
        assert_eq!((part.x, part.y, part.width, part.height), (101, 51, 2, 2));
        assert_eq!(part.rgba.chunks_exact(4).map(|p| p[0]).collect::<Vec<_>>(), [5, 6, 9, 10]);
        let edge = picture().crop(3, 2, 10, 10).unwrap();
        assert_eq!((edge.width, edge.height), (1, 1));
        assert!(picture().crop(4, 0, 1, 1).is_none());
        assert!(picture().crop(0, 0, 0, 5).is_none());
    }

    #[test]
    fn dimming_darkens_and_stays_opaque() {
        let dark = picture().dimmed_rgba();
        assert_eq!(&dark[0..4], [0, 0, 0, 255]);
        assert_eq!(dim(255), 102);
    }
}
