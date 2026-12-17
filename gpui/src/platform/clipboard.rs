//! Checked Unicode clipboard publication; a failed copy must never delete source text.
use std::io;

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod native {
    use super::io;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::{GetLastError, GlobalFree, HGLOBAL, SetLastError},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };

    struct Allocation(HGLOBAL);

    impl Allocation {
        fn new(bytes: &[u8]) -> io::Result<Self> {
            let allocation = Self(unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) });
            if allocation.0.is_null() {
                return Err(io::Error::last_os_error());
            }
            let address = unsafe { GlobalLock(allocation.0) };
            if address.is_null() {
                return Err(io::Error::last_os_error());
            }
            unsafe {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), address.cast(), bytes.len());
                SetLastError(0);
            }
            if unsafe { GlobalUnlock(allocation.0) } == 0 && unsafe { GetLastError() } != 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(allocation)
        }

        fn publish(mut self) -> io::Result<()> {
            if unsafe { SetClipboardData(13, self.0) }.is_null() {
                return Err(io::Error::last_os_error());
            }
            self.0 = std::ptr::null_mut();
            Ok(())
        }
    }

    impl Drop for Allocation {
        fn drop(&mut self) {
            if !self.0.is_null() && !unsafe { GlobalFree(self.0) }.is_null() {
                eprintln!("Cannot release clipboard memory: {}", io::Error::last_os_error());
            }
        }
    }

    struct Clipboard;

    impl Drop for Clipboard {
        fn drop(&mut self) {
            if unsafe { CloseClipboard() } == 0 {
                eprintln!("Cannot close the clipboard: {}", io::Error::last_os_error());
            }
        }
    }

    pub(crate) fn owner(window: &gpui_kit::Window) -> io::Result<isize> {
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).map_err(io::Error::other)?.as_raw() else {
            return Err(io::Error::other("Text clipboard publication requires a Windows owner."));
        };
        Ok(handle.hwnd.get())
    }

    pub(crate) fn copy_text(owner: isize, text: &str) -> io::Result<()> {
        if text.contains('\0') {
            return Err(io::Error::other("Unicode clipboard text cannot contain NUL bytes."));
        }
        let text = Allocation::new(&text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect::<Vec<_>>())?;
        let owner = std::ptr::with_exposed_provenance_mut(usize::from_ne_bytes(owner.to_ne_bytes()));
        if unsafe { OpenClipboard(owner) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let _clipboard = Clipboard;
        if unsafe { EmptyClipboard() } == 0 {
            return Err(io::Error::last_os_error());
        }
        text.publish()
    }
}

#[cfg(target_os = "windows")]
pub(crate) use native::{copy_text, owner};

#[cfg(not(target_os = "windows"))]
pub(crate) fn owner(_: &gpui_kit::Window) -> io::Result<isize> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Checked clipboard publication is not implemented on this platform."))
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn copy_text(_: isize, _: &str) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Checked clipboard publication is not implemented on this platform."))
}
