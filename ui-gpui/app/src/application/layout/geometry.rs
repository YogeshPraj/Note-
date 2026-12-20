//! Float window geometry: a saved rectangle is fitted to the display work area that exists now, so a window saved on a
//! screen that is gone, or larger than the screen, never comes back off-screen.
use gpui_kit::{Bounds, Pixels, point, px, size};
use notepp_core::session::FloatRect;
use std::io;

const INSET: f32 = 32.;
const MIN_EXTENT: (f32, f32) = (240., 160.);

fn bounds_of(rect: FloatRect) -> Bounds<Pixels> {
    let whole = |value: i32| px(f32::from(i16::try_from(value).unwrap_or(0)));
    Bounds::new(point(whole(rect.x), whole(rect.y)), size(whole(rect.w), whole(rect.h)))
}

fn rect_of(bounds: Bounds<Pixels>, maximized: bool) -> FloatRect {
    let whole = |pixels: Pixels| crate::platform::pixel_integer(f32::from(pixels));
    FloatRect { x: whole(bounds.origin.x), y: whole(bounds.origin.y), w: whole(bounds.size.width), h: whole(bounds.size.height), maximized }
}

/// The work area that holds most of the window's centre, else the first.
fn display_for(saved: Bounds<Pixels>, works: &[Bounds<Pixels>]) -> Option<Bounds<Pixels>> {
    works.iter().copied().find(|work| work.contains(&saved.center())).or_else(|| works.first().copied())
}

/// `rect` moved and shrunk to lie inside the chosen work area with the shared window inset.
///
/// # Errors
/// No work area, or one too small for a window (see `crate::review_bounds`).
pub(crate) fn fit(rect: FloatRect, works: &[Bounds<Pixels>]) -> io::Result<FloatRect> {
    let saved = bounds_of(rect);
    let work = display_for(saved, works).ok_or_else(|| io::Error::other("No display is available for the window."))?;
    // The shared bounds validate the work area and give the limit a window may use.
    let limit = crate::review_bounds(work)?;
    let room = work.size - size(px(INSET * 2.), px(INSET * 2.));
    let floor = size(px(MIN_EXTENT.0), px(MIN_EXTENT.1)).min(&limit.size);
    let extent = saved.size.min(&room).max(&floor);
    let inset = px(INSET);
    let x = saved.origin.x.max(work.left() + inset).min(work.right() - inset - extent.width);
    let y = saved.origin.y.max(work.top() + inset).min(work.bottom() - inset - extent.height);
    Ok(rect_of(Bounds::new(point(x, y), extent), rect.maximized))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(x: f32, y: f32, w: f32, h: f32) -> Bounds<Pixels> {
        Bounds::new(point(px(x), px(y)), size(px(w), px(h)))
    }

    fn rect(x: i32, y: i32, w: i32, h: i32) -> FloatRect {
        FloatRect { x, y, w, h, maximized: false }
    }

    fn inside(rect: FloatRect, work: Bounds<Pixels>) -> bool {
        let bounds = bounds_of(rect);
        bounds.left() >= work.left() + px(INSET)
            && bounds.top() >= work.top() + px(INSET)
            && bounds.right() <= work.right() - px(INSET)
            && bounds.bottom() <= work.bottom() - px(INSET)
    }

    #[test]
    fn a_window_saved_on_a_missing_or_larger_screen_returns_inside_the_visible_work_area() {
        let small = work(0., 0., 1024., 552.);
        for saved in [rect(3000, 200, 800, 600), rect(-4000, -900, 800, 600), rect(10, 10, 3000, 2000), rect(900, 500, 800, 600)] {
            let fitted = fit(saved, &[small]).unwrap();
            assert!(inside(fitted, small), "{saved:?} -> {fitted:?}");
        }
    }

    #[test]
    fn offset_screens_keep_a_window_that_already_fits_and_pick_the_screen_that_holds_it() {
        let (left, right) = (work(-1024., 24., 1024., 552.), work(1280., -200., 640., 440.));
        let kept = rect(-900, 100, 500, 300);
        assert_eq!(fit(kept, &[left, right]).unwrap(), kept);
        let on_right = fit(rect(1300, -100, 400, 300), &[left, right]).unwrap();
        assert!(inside(on_right, right));
    }

    #[test]
    fn nothing_to_fit_to_is_an_explicit_error() {
        assert!(fit(rect(0, 0, 400, 300), &[]).is_err());
        assert!(fit(rect(0, 0, 400, 300), &[work(0., 0., 60., 60.)]).is_err());
    }
}
