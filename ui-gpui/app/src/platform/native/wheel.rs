//! How many lines one mouse-wheel notch scrolls (Control Panel > Mouse > Wheel).

const SPI_GETWHEELSCROLLLINES: u32 = 0x0068;
/// "One screen at a time": the wheel then reports pages, not lines.
const WHEEL_PAGESCROLL: u32 = u32::MAX;

#[link(name = "user32")]
unsafe extern "system" {
    fn SystemParametersInfoW(action: u32, param: u32, value: *mut core::ffi::c_void, win_ini: u32) -> i32;
}

/// Lines per notch, at least one; Windows' default of three when it cannot say.
pub(crate) fn wheel_lines_per_notch() -> f32 {
    let mut lines: u32 = 3;
    // SAFETY: SPI_GETWHEELSCROLLLINES writes one UINT through the valid pointer to `lines`.
    let ok = unsafe { SystemParametersInfoW(SPI_GETWHEELSCROLLLINES, 0, (&raw mut lines).cast(), 0) };
    if ok == 0 || lines == 0 || lines == WHEEL_PAGESCROLL { 1.0 } else { u16::try_from(lines).map_or(1.0, f32::from) }
}
