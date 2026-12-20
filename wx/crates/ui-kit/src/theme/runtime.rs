//! Per-window metrics during native callbacks and initial construction on another monitor.

use super::*;
use std::cell::Cell;

thread_local! {
    static BUILD_SCALE: Cell<f64> = const { Cell::new(0.0) };
}

pub fn current() -> Theme {
    let building = BUILD_SCALE.with(Cell::get);
    with_scale(if building > 0.0 { building } else { crate::native::event_scale() })
}

/// Theme metrics for this native window, independently of other top-level windows.
pub fn for_window(window: &impl WxWidget) -> Theme {
    with_scale(crate::native::window_scale(window))
}

/// Construct children using their new owner's metrics rather than the window that opened it.
pub fn in_window<R>(window: &impl WxWidget, build: impl FnOnce() -> R) -> R {
    struct Reset(f64);
    impl Drop for Reset {
        fn drop(&mut self) {
            BUILD_SCALE.with(|scale| scale.set(self.0));
        }
    }
    let _reset = Reset(BUILD_SCALE.with(|scale| scale.replace(crate::native::window_scale(window))));
    build()
}

fn with_scale(scale: f64) -> Theme {
    HUB.with(|hub| {
        let hub = hub.borrow();
        let mut theme = hub.current();
        if hub.scale.is_none() && scale > 0.0 {
            theme.scale = scale;
        }
        theme
    })
}

pub fn is_dark() -> bool {
    current().dark
}

/// Initialize the startup display scale. `NOTEPP_UI_SCALE` deliberately overrides all windows for layout testing.
pub fn init_display_scale() {
    let forced = std::env::var("NOTEPP_UI_SCALE").ok().and_then(|v| v.trim().parse::<f64>().ok());
    HUB.with(|hub| {
        let mut hub = hub.borrow_mut();
        hub.scale = forced.filter(|scale| scale.is_finite()).map(|scale| scale.clamp(1.0, 4.0));
        if hub.current.is_none() {
            hub.current = Some(Theme { scale: crate::native::current().display_scale(), ..Theme::default() });
        }
    });
}
