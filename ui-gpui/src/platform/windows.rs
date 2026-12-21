use super::backend;
use crate::contract::{
    error::{Result, UiError},
    window::State,
};
use raw_window_handle::RawWindowHandle;
use std::marker::PhantomData;
use windows::{
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
        UI::{
            Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled},
            WindowsAndMessaging::{
                GetForegroundWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed, SW_RESTORE, SW_SHOW, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow,
            },
        },
    },
    core::PCWSTR,
};

pub(super) struct NativeWindow<'a> {
    hwnd: HWND,
    _owner: PhantomData<&'a gpui::Window>,
}

impl<'a> NativeWindow<'a> {
    pub(super) fn new(handle: RawWindowHandle, _: &'a gpui::Window) -> Result<Self> {
        let RawWindowHandle::Win32(handle) = handle else {
            return Err(UiError::Unsupported("Win32 window capabilities for this native handle"));
        };
        let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
        // SAFETY: GPUI lends the live HWND on its UI thread; it is never retained.
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return Err(UiError::Detached);
        }
        Ok(Self { hwnd, _owner: PhantomData })
    }

    pub(super) fn state(&self) -> Result<State> {
        // SAFETY: construction validated this borrowed UI-thread window.
        Ok(unsafe {
            if !IsWindow(Some(self.hwnd)).as_bool() {
                return Err(UiError::Detached);
            }
            State { visible: IsWindowVisible(self.hwnd).as_bool(), minimized: IsIconic(self.hwnd).as_bool(), maximized: IsZoomed(self.hwnd).as_bool() }
        })
    }

    pub(super) fn set_visible(&self, visible: bool) -> Result<()> {
        let visibility = if visible { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
        // SWP_NOACTIVATE preserves the foreground window, keyboard focus and
        // minimized/maximized placement (unlike SW_RESTORE/SW_SHOW).
        // SAFETY: validated HWND; no pointer arguments or retained data.
        unsafe { SetWindowPos(self.hwnd, None, 0, 0, 0, 0, visibility | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER) }
            .map_err(|error| backend("Set window visibility", error))
    }

    pub(super) fn set_enabled(&self, enabled: bool) -> Result<()> {
        // EnableWindow returns the *previous disabled state*, not a success flag.
        // SAFETY: validated UI-thread HWND; querying afterwards detects failures.
        unsafe {
            let _previously_disabled = EnableWindow(self.hwnd, enabled);
            if IsWindowEnabled(self.hwnd).as_bool() != enabled {
                return Err(backend("Set window enablement", "Win32 did not apply the requested state"));
            }
        }
        Ok(())
    }

    pub(super) fn set_dark_title_bar(&self, dark: bool) -> Result<()> {
        let value = i32::from(dark);
        // SAFETY: validated HWND; the attribute is a BOOL read during the call, and its size is passed.
        unsafe { DwmSetWindowAttribute(self.hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const value).cast(), 4) }
            .map_err(|error| backend("Set the title bar colour", error))
    }

    pub(super) fn set_title(&self, title: &str) -> Result<()> {
        let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        // SAFETY: caller rejects NUL; the terminated buffer lives through the call.
        unsafe { SetWindowTextW(self.hwnd, PCWSTR(wide.as_ptr())) }.map_err(|error| backend("Set window title", error))
    }

    pub(super) fn focus(&self) -> Result<()> {
        // SAFETY: the live HWND is borrowed on its owning UI thread.
        unsafe {
            if !IsWindowEnabled(self.hwnd).as_bool() {
                return Err(UiError::InvalidInput("A disabled window cannot receive focus"));
            }
            if IsIconic(self.hwnd).as_bool() {
                let _previously_visible = ShowWindow(self.hwnd, SW_RESTORE);
            } else if !IsWindowVisible(self.hwnd).as_bool() {
                let _previously_visible = ShowWindow(self.hwnd, SW_SHOW);
            }
            if GetForegroundWindow() == self.hwnd || SetForegroundWindow(self.hwnd).as_bool() {
                return Ok(());
            }
        }
        Err(backend("Focus window", "Windows denied foreground activation"))
    }
}
