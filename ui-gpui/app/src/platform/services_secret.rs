//! Clipboard publication of a secret: kept out of the Windows clipboard history and cloud sync, and removed later only
//! while the clipboard still holds this very copy (its sequence number is unchanged).
use std::io;

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod native {
    use super::io;
    use windows_sys::Win32::{
        Foundation::{GlobalFree, HGLOBAL},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    };

    const UNICODE_TEXT: u32 = 13;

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
                GlobalUnlock(allocation.0);
            }
            Ok(allocation)
        }

        fn publish(mut self, format: u32) -> io::Result<()> {
            if unsafe { SetClipboardData(format, self.0) }.is_null() {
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

    impl Clipboard {
        fn open(owner: isize) -> io::Result<Self> {
            let owner = std::ptr::with_exposed_provenance_mut(usize::from_ne_bytes(owner.to_ne_bytes()));
            if unsafe { OpenClipboard(owner) } == 0 { Err(io::Error::last_os_error()) } else { Ok(Self) }
        }
    }

    impl Drop for Clipboard {
        fn drop(&mut self) {
            if unsafe { CloseClipboard() } == 0 {
                eprintln!("Cannot close the clipboard: {}", io::Error::last_os_error());
            }
        }
    }

    fn named_format(name: &str) -> io::Result<u32> {
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        match unsafe { RegisterClipboardFormatW(wide.as_ptr()) } {
            0 => Err(io::Error::last_os_error()),
            format => Ok(format),
        }
    }

    fn publish_secret(text: &str) -> io::Result<()> {
        if unsafe { EmptyClipboard() } == 0 {
            return Err(io::Error::last_os_error());
        }
        let units: Vec<u8> = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
        Allocation::new(&units)?.publish(UNICODE_TEXT)?;
        for (name, value) in [("ExcludeClipboardContentFromMonitorProcessing", 1_u32), ("CanIncludeInClipboardHistory", 0), ("CanUploadToCloudClipboard", 0)] {
            Allocation::new(&value.to_le_bytes())?.publish(named_format(name)?)?;
        }
        Ok(())
    }

    pub(crate) fn copy_secret(owner: isize, text: &str) -> io::Result<u32> {
        if text.contains('\0') {
            return Err(io::Error::other("Clipboard text cannot contain NUL bytes."));
        }
        {
            let _clipboard = Clipboard::open(owner)?;
            publish_secret(text)?;
        }
        let sequence = unsafe { GetClipboardSequenceNumber() };
        if sequence == 0 {
            return Err(io::Error::other("The clipboard sequence number is unavailable, so the copy could not be cleared safely later."));
        }
        Ok(sequence)
    }

    /// The sequence number, or None when Windows will not give one (0): then ownership can not be proven.
    pub(crate) fn sequence() -> Option<u32> {
        Some(unsafe { GetClipboardSequenceNumber() }).filter(|&value| value != 0)
    }

    /// Whether the clipboard's owner asked for its content to stay out of monitors and history. Fails closed: an unknown answer counts as yes.
    pub(crate) fn excluded() -> bool {
        !named_format("ExcludeClipboardContentFromMonitorProcessing").is_ok_and(|format| unsafe { IsClipboardFormatAvailable(format) } == 0)
    }

    /// Milliseconds since the last keyboard or mouse input anywhere in this Windows session; None when Windows will not say.
    pub(crate) fn idle_millis() -> Option<u32> {
        #[repr(C)]
        struct LastInput {
            size: u32,
            time: u32,
        }
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetLastInputInfo(info: *mut LastInput) -> i32;
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetTickCount() -> u32;
        }
        let mut info = LastInput { size: u32::try_from(std::mem::size_of::<LastInput>()).ok()?, time: 0 };
        if unsafe { GetLastInputInfo(&raw mut info) } == 0 {
            return None;
        }
        Some(unsafe { GetTickCount() }.wrapping_sub(info.time))
    }

    /// Whether the foreground window belongs to this process (any of its windows: floating panels and dialogs included).
    pub(crate) fn foreground_is_ours() -> bool {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetForegroundWindow() -> *mut core::ffi::c_void;
            fn GetWindowThreadProcessId(window: *mut core::ffi::c_void, process: *mut u32) -> u32;
        }
        let window = unsafe { GetForegroundWindow() };
        if window.is_null() {
            return false;
        }
        let mut process = 0_u32;
        unsafe { GetWindowThreadProcessId(window, &raw mut process) };
        process != 0 && process == std::process::id()
    }

    pub(crate) fn clear_if_unchanged(owner: isize, sequence: u32) -> io::Result<bool> {
        if unsafe { GetClipboardSequenceNumber() } != sequence {
            return Ok(false);
        }
        let _clipboard = Clipboard::open(owner)?;
        if unsafe { GetClipboardSequenceNumber() } != sequence {
            return Ok(false);
        }
        if unsafe { EmptyClipboard() } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(true)
    }
}

#[cfg(target_os = "windows")]
pub(crate) use native::{clear_if_unchanged, copy_secret, excluded, foreground_is_ours, idle_millis, sequence};

/// Whether the foreground window is one of this process's own; unknown off Windows, where the GPUI window's own focus is used.
#[cfg(not(target_os = "windows"))]
pub(crate) fn foreground_is_ours() -> bool {
    false
}

/// Milliseconds since the last user input; None when it cannot be known (always, off Windows).
#[cfg(not(target_os = "windows"))]
pub(crate) fn idle_millis() -> Option<u32> {
    None
}

/// The clipboard's sequence number, which changes whenever its content does; None when it cannot be known (always, off Windows).
#[cfg(not(target_os = "windows"))]
pub(crate) fn sequence() -> Option<u32> {
    None
}

/// Whether the clipboard's owner asked to be left out of monitors and history. Off Windows no such mark exists, so false.
#[cfg(not(target_os = "windows"))]
pub(crate) fn excluded() -> bool {
    false
}

/// Copy `text` as a secret and return the clipboard's sequence number right after, for [`clear_if_unchanged`].
///
/// # Errors
/// The clipboard failure, or `Unsupported` off Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn copy_secret(_: isize, _: &str) -> io::Result<u32> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Secret clipboard publication is not implemented on this platform."))
}

/// Clear the clipboard only when it still holds the copy that had `sequence`; false when something else replaced it.
///
/// # Errors
/// The clipboard failure, or `Unsupported` off Windows.
#[cfg(not(target_os = "windows"))]
pub(crate) fn clear_if_unchanged(_: isize, _: u32) -> io::Result<bool> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "Secret clipboard publication is not implemented on this platform."))
}
