//! The application window on macOS, by its `NSView` (the handle GPUI gives): ordered out to the tray and brought back.
//! AppKit may only be used on the main thread; from any other thread these calls are refused, not attempted.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSView, NSWindow};

use super::NativeError;
use super::portable::{Activation, ScreenRect};

const OFF_MAIN: NativeError = NativeError::Unsupported("On macOS the window can only be hidden or shown from the main thread");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NativeWindow(isize);

impl NativeWindow {
    /// # Errors
    /// The handle is null.
    pub fn from_raw(raw: isize) -> Result<Self, NativeError> {
        if raw == 0 { Err(NativeError::InvalidWindow) } else { Ok(Self(raw)) }
    }

    #[cfg(test)]
    pub fn unchecked_for_tests(raw: isize) -> Self {
        Self(raw)
    }

    fn window(self) -> Result<(Retained<NSWindow>, MainThreadMarker), NativeError> {
        let main = MainThreadMarker::new().ok_or(OFF_MAIN)?;
        // SAFETY: the handle is the live NSView of GPUI's window (from `HasWindowHandle`), read on the main thread.
        let view = unsafe { &*(self.0 as *const NSView) };
        view.window().map(|window| (window, main)).ok_or(NativeError::InvalidWindow)
    }

    pub fn is_visible(self) -> bool {
        self.window().map_or(true, |(window, _)| window.isVisible())
    }

    pub fn is_foreground(self) -> bool {
        self.window().is_ok_and(|(window, main)| window.isKeyWindow() && NSApplication::sharedApplication(main).isActive())
    }

    /// # Errors
    /// Not on the main thread, or the view has no window.
    pub fn hide(self) -> Result<(), NativeError> {
        let (window, _) = self.window()?;
        window.orderOut(None);
        Ok(())
    }

    /// # Errors
    /// Not on the main thread, or the view has no window.
    pub fn restore(self, _how: Activation) -> Result<(), NativeError> {
        let (window, main) = self.window()?;
        #[allow(deprecated, reason = "activate() needs macOS 14; this works on every supported version")]
        NSApplication::sharedApplication(main).activateIgnoringOtherApps(true);
        window.makeKeyAndOrderFront(None);
        Ok(())
    }

    /// # Errors
    /// No screen could be measured.
    pub fn display_bounds(self) -> Result<ScreenRect, NativeError> {
        super::capture_unix::main_screen()
    }
}
