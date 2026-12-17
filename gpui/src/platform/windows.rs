//! Windows development-profile setup and checked display-coordinate adaptation.
#[cfg(target_os = "windows")]
pub(crate) fn prepare() -> std::io::Result<()> {
    let profile = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("shell-profile");
    std::fs::create_dir_all(&profile)?;
    if std::env::var("GPUI_DISABLE_DIRECT_COMPOSITION").is_ok_and(|value| value == "true" || value == "1") {
        return Err(std::io::Error::other("GPUI Kit's native popup host requires DirectComposition. Unset GPUI_DISABLE_DIRECT_COMPOSITION."));
    }
    // Called before the application or any worker starts.
    unsafe { std::env::set_var("APPDATA", profile) };
    Ok(())
}

#[allow(clippy::cast_possible_truncation)]
pub(crate) fn pixel_integer(value: f32) -> i32 {
    value.round() as i32
}
