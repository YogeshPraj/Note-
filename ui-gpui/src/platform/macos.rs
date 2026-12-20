use super::backend;
use crate::contract::{
    error::{Result, UiError},
    window::State,
};
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSView, NSWindow, NSWindowOrderingMode};
use objc2_foundation::NSString;
use raw_window_handle::RawWindowHandle;
use std::marker::PhantomData;

pub(super) struct NativeWindow<'a> {
    window: Retained<NSWindow>,
    _owner: PhantomData<&'a gpui::Window>,
}

impl<'a> NativeWindow<'a> {
    pub(super) fn new(handle: RawWindowHandle, _: &'a gpui::Window) -> Result<Self> {
        let RawWindowHandle::AppKit(handle) = handle else {
            return Err(UiError::Unsupported("AppKit window capabilities for this native handle"));
        };
        let Some(_) = MainThreadMarker::new() else {
            return Err(UiError::InvalidInput("AppKit window capabilities require the main thread"));
        };
        // SAFETY: raw-window-handle promises a live NSView; GPUI owns it for this borrow.
        let view = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let window = view.window().ok_or(UiError::Detached)?;
        Ok(Self { window, _owner: PhantomData })
    }

    #[allow(clippy::unnecessary_wraps)]
    pub(super) fn state(&self) -> Result<State> {
        Ok(State { visible: self.window.isVisible(), minimized: self.window.isMiniaturized(), maximized: self.window.isZoomed() })
    }

    #[allow(clippy::unnecessary_wraps)]
    pub(super) fn set_visible(&self, visible: bool) -> Result<()> {
        if visible {
            // Ordering without makeKey/orderFrontRegardless does not activate the app.
            self.window.orderWindow_relativeTo(NSWindowOrderingMode::Above, 0);
        } else {
            self.window.orderOut(None);
        }
        Ok(())
    }

    pub(super) fn set_enabled(&self, enabled: bool) -> Result<()> {
        self.window.setIgnoresMouseEvents(!enabled);
        if self.window.ignoresMouseEvents() == enabled {
            return Err(backend("Set AppKit window pointer input", "AppKit did not apply the requested state"));
        }
        Ok(())
    }

    #[allow(clippy::unnecessary_wraps)]
    pub(super) fn set_title(&self, title: &str) -> Result<()> {
        self.window.setTitle(&NSString::from_str(title));
        Ok(())
    }
}
