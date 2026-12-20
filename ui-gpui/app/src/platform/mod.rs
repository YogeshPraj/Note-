//! Native services; the application and its recovery files use a separate profile.
pub(crate) mod capture;
pub(crate) mod clipboard;
pub(crate) mod distribution;
pub(crate) mod launch;
#[allow(unsafe_code)]
pub(crate) mod layout;
pub(crate) mod native;
pub(crate) mod services;
#[allow(unsafe_code)]
pub(crate) mod services_secret;
pub(crate) mod webview;
#[allow(unsafe_code)]
mod windows;
pub(crate) use windows::{logical_point, pixel_integer};

pub(crate) fn profile() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("review-profile")
}

pub(crate) fn runtime_profile() -> std::io::Result<std::path::PathBuf> {
    let exe = std::env::current_exe()?;
    let folder = exe.parent().ok_or_else(|| std::io::Error::other("The executable has no parent folder."))?;
    match std::fs::metadata(folder.join(distribution::ASSET_DIR)) {
        Ok(metadata) if metadata.is_dir() => {
            distribution::asset_root(&exe, &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..").join("assets"))
                .map_err(std::io::Error::other)?;
            distribution::packaged_profile(std::env::var_os("LOCALAPPDATA"), std::env::var_os("XDG_DATA_HOME"), std::env::var_os("HOME"))
                .map_err(std::io::Error::other)
        }
        Ok(_) => Err(std::io::Error::other("The packaged assets path is not a folder.")),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(profile()),
        Err(error) => Err(error),
    }
}
