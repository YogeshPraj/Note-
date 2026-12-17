//! Native services only; editing and drawing belong to the Rust model and GPUI.
pub(crate) mod clipboard;
#[allow(unsafe_code)]
mod windows;
pub(crate) use windows::pixel_integer;

#[cfg(target_os = "windows")]
pub(crate) use windows::prepare;

#[cfg(not(target_os = "windows"))]
pub(crate) fn prepare() -> std::io::Result<()> {
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "This development checkpoint is validated on Windows only."))
}
