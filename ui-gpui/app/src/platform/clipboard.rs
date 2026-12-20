//! Checked clipboard publication; a failed copy must never delete source text.
//! Every format is staged in memory before the clipboard is opened, and ownership is validated afterwards.
#[path = "preview_export_clipboard.rs"]
pub(crate) mod rich;

#[path = "clipboard_codec.rs"]
mod codec;

use std::io;

/// Clipboard formats this application publishes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    UnicodeText,
    Html,
    Dib,
    /// The private "Note++ Binary Text" format. Its item bytes are the raw payload; publication frames them so embedded and
    /// trailing NUL bytes and the exact length survive.
    Binary,
}

/// One staged clipboard payload.
#[derive(Debug)]
pub(crate) struct Item {
    pub format: Format,
    pub bytes: Vec<u8>,
}

impl Item {
    /// UTF-16 text with its terminating NUL.
    ///
    /// # Errors
    /// Rejects embedded NUL bytes, which would truncate the text for other applications.
    pub(crate) fn text(text: &str) -> io::Result<Self> {
        if text.contains('\0') {
            return Err(io::Error::other("Unicode clipboard text cannot contain NUL bytes."));
        }
        Ok(Self { format: Format::UnicodeText, bytes: text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() })
    }
}

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod native {
    use super::{Format, Item, codec, io};
    use notepp_core::tables::BINARY_FORMAT;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use std::borrow::Cow;
    use windows_sys::Win32::{
        Foundation::{GetLastError, GlobalFree, HGLOBAL, SetLastError},
        System::{
            DataExchange::{
                CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardOwner, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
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

    impl Drop for Clipboard {
        fn drop(&mut self) {
            if unsafe { CloseClipboard() } == 0 {
                eprintln!("Cannot close the clipboard: {}", io::Error::last_os_error());
            }
        }
    }

    pub(crate) fn owner(window: &gpui_kit::Window) -> io::Result<isize> {
        let RawWindowHandle::Win32(handle) = HasWindowHandle::window_handle(window).map_err(io::Error::other)?.as_raw() else {
            return Err(io::Error::other("Clipboard publication requires a Windows owner."));
        };
        Ok(handle.hwnd.get())
    }

    fn format_id(format: Format) -> io::Result<u32> {
        match format {
            Format::UnicodeText => Ok(13),
            Format::Dib => Ok(8),
            Format::Html => registered("HTML Format"),
            Format::Binary => registered(BINARY_FORMAT),
        }
    }

    fn registered(name: &str) -> io::Result<u32> {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        match unsafe { RegisterClipboardFormatW(name.as_ptr()) } {
            0 => Err(io::Error::last_os_error()),
            id => Ok(id),
        }
    }

    /// The clipboard blocks one item publishes: the binary item goes out twice, as the raw bytes the older application
    /// reads and as the exact framed payload under the versioned format.
    fn blocks(item: &Item) -> io::Result<Vec<(u32, Cow<'_, [u8]>)>> {
        match item.format {
            Format::Binary => Ok(vec![
                (registered(BINARY_FORMAT)?, Cow::Borrowed(item.bytes.as_slice())),
                (registered(codec::FRAMED_FORMAT)?, Cow::Owned(codec::encode_binary(&item.bytes))),
            ]),
            other => Ok(vec![(format_id(other)?, Cow::Borrowed(item.bytes.as_slice()))]),
        }
    }
    fn owner_handle(owner: isize) -> *mut core::ffi::c_void {
        std::ptr::with_exposed_provenance_mut(usize::from_ne_bytes(owner.to_ne_bytes()))
    }

    /// Copy the memory behind a clipboard handle after checking its size against `limit`, so nothing oversized is allocated.
    fn copy_global(handle: HGLOBAL, limit: usize, cap: usize) -> io::Result<Vec<u8>> {
        unsafe { SetLastError(0) };
        let size = unsafe { GlobalSize(handle) };
        if size == 0 {
            return match unsafe { GetLastError() } {
                0 => Ok(Vec::new()),
                _ => Err(io::Error::last_os_error()),
            };
        }
        if size > limit {
            return Err(codec::CodecError::TooLarge { size, cap }.into());
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(size).map_err(io::Error::other)?;
        let address = unsafe { GlobalLock(handle) };
        if address.is_null() {
            return Err(io::Error::last_os_error());
        }
        bytes.extend_from_slice(unsafe { std::slice::from_raw_parts(address.cast::<u8>(), size) });
        unsafe { SetLastError(0) };
        if unsafe { GlobalUnlock(handle) } == 0 && unsafe { GetLastError() } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(bytes)
    }

    /// Read one format from the open clipboard; `None` when it is not there.
    fn read_open(name: &str, limit: usize, cap: usize) -> io::Result<Option<Vec<u8>>> {
        let id = registered(name)?;
        if unsafe { IsClipboardFormatAvailable(id) } == 0 {
            return Ok(None);
        }
        let handle = unsafe { GetClipboardData(id) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        copy_global(handle, limit, cap).map(Some)
    }

    /// Read one named format. `Ok(None)` when the clipboard holds none; the content is checked against `cap` before it is copied.
    /// The binary-text format prefers the versioned framed block, which must then be valid; only when that block is absent
    /// are the raw bytes of the older application returned, untouched.
    ///
    /// # Errors
    /// The clipboard cannot be opened or read, or the content is larger than `cap` or a framed block is malformed.
    pub(crate) fn read_format(owner: isize, name: &str, cap: usize) -> io::Result<Option<Vec<u8>>> {
        if unsafe { OpenClipboard(owner_handle(owner)) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let _clipboard = Clipboard;
        if name == BINARY_FORMAT
            && let Some(framed) = read_open(codec::FRAMED_FORMAT, codec::raw_limit(codec::FRAMED_FORMAT, cap), cap)?
        {
            return Ok(Some(codec::decode_framed(&framed, cap)?));
        }
        match read_open(name, cap, cap)? {
            Some(raw) => Ok(Some(codec::decode_plain(name, &raw, cap)?)),
            None => Ok(None),
        }
    }
    pub(crate) fn publish(owner: isize, items: &[Item]) -> io::Result<()> {
        if items.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "There is nothing to publish to the clipboard."));
        }
        let mut staged = Vec::new();
        for item in items {
            for (format, bytes) in blocks(item)? {
                staged.push((format, Allocation::new(&bytes)?));
            }
        }
        let owner = owner_handle(owner);
        if unsafe { OpenClipboard(owner) } == 0 {
            return Err(io::Error::last_os_error());
        }
        let _clipboard = Clipboard;
        if unsafe { EmptyClipboard() } == 0 {
            return Err(io::Error::last_os_error());
        }
        for (format, allocation) in staged {
            allocation.publish(format)?;
        }
        if unsafe { GetClipboardOwner() } != owner {
            return Err(io::Error::other("The clipboard is not owned by this window after publication."));
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
pub(crate) use native::{owner, publish, read_format};

/// The Unicode text staged in `items`, without its terminating NUL.
#[cfg_attr(target_os = "windows", allow(dead_code))]
fn staged_text(items: &[Item]) -> Option<String> {
    let item = items.iter().find(|i| i.format == Format::UnicodeText)?;
    let units: Vec<u16> = item.bytes.as_chunks::<2>().0.iter().map(|&b| u16::from_le_bytes(b)).take_while(|&u| u != 0).collect();
    String::from_utf16(&units).ok()
}

// macOS and Linux publish through GPUI's own clipboard, which needs the application context that most callers do
// not have: a publication is queued and written by the next render (every copy reports a message, which renders).
// shortcut: text only (HTML falls back to its plain text, pictures and named formats are refused), until GPUI's
// image entries are wired here.
#[cfg(not(target_os = "windows"))]
static PENDING: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

#[cfg(not(target_os = "windows"))]
pub(crate) fn owner(_: &gpui_kit::Window) -> io::Result<isize> {
    Ok(0)
}

#[cfg(not(target_os = "windows"))]
pub(crate) fn publish(_: isize, items: &[Item]) -> io::Result<()> {
    let text = staged_text(items).ok_or_else(unsupported)?;
    *PENDING.lock().map_err(|_| io::Error::other("The clipboard queue is unavailable."))? = Some(text);
    Ok(())
}

/// Write a queued publication to the system clipboard.
#[cfg(not(target_os = "windows"))]
pub(crate) fn flush(cx: &gpui_kit::App) {
    if let Some(text) = PENDING.lock().ok().and_then(|mut p| p.take()) {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
    }
}

/// Windows publishes directly; nothing is queued.
#[cfg(target_os = "windows")]
pub(crate) fn flush(_: &gpui_kit::App) {}

/// Read one named clipboard format.
///
/// # Errors
/// Never on this platform: named formats are not read here, so the format is reported absent.
#[cfg(not(target_os = "windows"))]
pub(crate) fn read_format(_: isize, _: &str, _: usize) -> io::Result<Option<Vec<u8>>> {
    Ok(None)
}

#[cfg(not(target_os = "windows"))]
fn unsupported() -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, "Only text can be copied on this platform.")
}

/// Publish Unicode text only.
///
/// # Errors
/// Staging, ownership or Win32 failures; the caller's source text is never modified here.
pub(crate) fn copy_text(owner: isize, text: &str) -> io::Result<()> {
    publish(owner, &[Item::text(text)?])
}

#[cfg(test)]
mod staged_text_tests {
    use super::{Format, Item, staged_text};

    #[test]
    fn staged_text_decodes_the_unicode_item_without_its_nul() {
        let html = Item { format: Format::Html, bytes: b"<b>x</b>\0".to_vec() };
        let items = [html, Item::text("caf\u{e9} \u{1f600}").unwrap()];
        assert_eq!(staged_text(&items).as_deref(), Some("caf\u{e9} \u{1f600}"));
        assert_eq!(staged_text(&[Item { format: Format::Dib, bytes: vec![1, 2] }]), None);
    }
}
