//! Dragging out a region over the still copy of the screen.

/// The smallest region worth keeping, in pixels.
pub(crate) const LEAST: i32 = 3;

/// A chosen rectangle in picture pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// The drag so far.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Drag {
    start: Option<(i32, i32)>,
    now: (i32, i32),
}

impl Drag {
    pub fn begin(&mut self, at: (i32, i32)) {
        self.start = Some(at);
        self.now = at;
    }

    pub fn update(&mut self, at: (i32, i32)) {
        self.now = at;
    }

    pub fn active(&self) -> bool {
        self.start.is_some()
    }

    /// The rectangle dragged so far, kept inside a `width` x `height` picture.
    pub fn rect(&self, width: i32, height: i32) -> Option<Selection> {
        let (sx, sy) = self.start?;
        let clamp = |v: i32, max: i32| v.clamp(0, max);
        let (x0, x1) = (clamp(sx.min(self.now.0), width), clamp(sx.max(self.now.0), width));
        let (y0, y1) = (clamp(sy.min(self.now.1), height), clamp(sy.max(self.now.1), height));
        Some(Selection { x: x0, y: y0, width: x1 - x0, height: y1 - y0 })
    }

    /// The final choice, or `None` when it is too small to be deliberate.
    pub fn finish(&self, width: i32, height: i32) -> Option<Selection> {
        self.rect(width, height).filter(|s| s.width >= LEAST && s.height >= LEAST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dragging_in_any_direction_gives_the_same_clamped_rectangle() {
        let mut drag = Drag::default();
        assert!(drag.rect(100, 100).is_none());
        drag.begin((50, 40));
        drag.update((10, 90));
        assert_eq!(drag.rect(100, 100), Some(Selection { x: 10, y: 40, width: 40, height: 50 }));
        drag.update((500, -30));
        assert_eq!(drag.rect(100, 100), Some(Selection { x: 50, y: 0, width: 50, height: 40 }));
    }

    #[test]
    fn accidental_clicks_choose_nothing() {
        let mut drag = Drag::default();
        drag.begin((5, 5));
        drag.update((7, 30));
        assert!(drag.finish(100, 100).is_none());
        drag.update((8, 8));
        assert_eq!(drag.finish(100, 100), Some(Selection { x: 5, y: 5, width: 3, height: 3 }));
    }
}
