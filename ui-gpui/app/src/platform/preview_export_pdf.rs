//! Asynchronous `WebView2` `PrintToPdf` on the owning UI thread; no installed browser or print dialog is involved.
//!
//! wry 0.58.2 exposes only `print()` (a dialog), so this adapter uses the typed `ICoreWebView2_7` binding from the
//! `webview2-com` version wry already depends on. The completion closure runs on the UI thread and must only queue work.
use std::{io, path::Path};

/// Called exactly once on the UI thread with the print outcome, unless the web view is destroyed first.
pub(crate) type Done = Box<dyn FnOnce(io::Result<()>)>;

#[cfg(target_os = "windows")]
#[allow(unsafe_code)]
mod native {
    use super::{Done, Path, io};
    use std::os::windows::ffi::OsStrExt as _;
    use webview2_com::{
        Microsoft::Web::WebView2::Win32::{ICoreWebView2_7, ICoreWebView2PrintSettings},
        PrintToPdfCompletedHandler,
    };
    use windows_core::{Interface as _, PCWSTR};
    use wry::WebViewExtWindows as _;

    /// Print the web view's current page, with the page's print stylesheet and default paper settings, to `output`.
    ///
    /// # Errors
    /// The runtime lacks `ICoreWebView2_7`, the path is not printable, or printing could not start; `done` is then dropped
    /// without being called.
    pub(crate) fn print(view: &wry::WebView, output: &Path, done: Done) -> io::Result<()> {
        let wide: Vec<u16> = output.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        if wide[..wide.len() - 1].contains(&0) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "The PDF path contains a NUL character."));
        }
        let webview = view
            .webview()
            .cast::<ICoreWebView2_7>()
            .map_err(|error| io::Error::new(io::ErrorKind::Unsupported, format!("The installed WebView2 runtime cannot print to PDF: {error}")))?;
        let handler = PrintToPdfCompletedHandler::create(Box::new(move |status, succeeded| {
            let result = match status {
                Err(error) => Err(io::Error::other(error.to_string())),
                Ok(()) if !succeeded => Err(io::Error::other("WebView2 reported that PDF printing failed.")),
                Ok(()) => Ok(()),
            };
            done(result);
            Ok(())
        }));
        // SAFETY: `wide` is NUL terminated and outlives the call, which copies the path; the handler is a live COM object.
        unsafe { webview.PrintToPdf(PCWSTR(wide.as_ptr()), None::<&ICoreWebView2PrintSettings>, &handler) }
            .map_err(|error| io::Error::other(format!("Cannot start PDF printing: {error}")))
    }
}

#[cfg(target_os = "windows")]
pub(crate) use native::print;

/// Print the web view's current page, with the page's print stylesheet, to `output`.
///
/// # Errors
/// Native PDF printing is unavailable on this platform; `done` is dropped without being called.
#[cfg(not(target_os = "windows"))]
pub(crate) fn print(_: &wry::WebView, _: &Path, _: Done) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "Native PDF printing is only available through WebView2 on Windows; wry 0.58.2 has no PrintToPdf on this platform.",
    ))
}
