//! The system's Color and Font dialogs (comdlg32). They are modal to the owner window and run on a worker thread, as
//! GPUI's own file dialogs do, so the application keeps painting behind them.
use super::backend;
use crate::contract::{error::Result, geom::Rgb};
use windows::Win32::{
    Foundation::{COLORREF, HWND},
    Graphics::Gdi::{GetDC, GetDeviceCaps, LOGFONTW, LOGPIXELSY, ReleaseDC},
    UI::Controls::Dialogs::{
        CC_FULLOPEN, CC_RGBINIT, CF_FORCEFONTEXIST, CF_INITTOLOGFONTSTRUCT, CF_NOSCRIPTSEL, CF_NOVERTFONTS, CF_SCREENFONTS, CHOOSECOLORW, CHOOSEFONTW,
        ChooseColorW, ChooseFontW, CommDlgExtendedError,
    },
};

fn owner(hwnd: isize) -> HWND {
    HWND(hwnd as *mut std::ffi::c_void)
}

/// Cancel and failure both return FALSE; only failure leaves an extended error.
fn cancelled_or(operation: &'static str) -> Result<()> {
    // SAFETY: reads comdlg32's thread-local error of the call just made on this thread.
    let code = unsafe { CommDlgExtendedError() }.0;
    if code == 0 { Ok(()) } else { Err(backend(operation, format!("comdlg32 error {code:#x}"))) }
}

#[allow(clippy::cast_possible_truncation, reason = "COLORREF packs 0x00BBGGRR; each byte is masked")]
fn rgb_of(colour: COLORREF) -> Rgb {
    let value = colour.0;
    ((value & 0xff) as u8, ((value >> 8) & 0xff) as u8, ((value >> 16) & 0xff) as u8)
}

fn colorref((red, green, blue): Rgb) -> COLORREF {
    COLORREF(u32::from(red) | (u32::from(green) << 8) | (u32::from(blue) << 16))
}

/// Blocks until the dialog closes: call on a worker thread. `hwnd` is the owner window's handle.
pub(super) fn colour(hwnd: isize, initial: Rgb) -> Result<Option<Rgb>> {
    let mut custom = [COLORREF(0x00ff_ffff); 16];
    let mut request = CHOOSECOLORW {
        lStructSize: u32::try_from(size_of::<CHOOSECOLORW>()).unwrap_or(u32::MAX),
        hwndOwner: owner(hwnd),
        rgbResult: colorref(initial),
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    // SAFETY: `request` and the 16 custom colours it points at outlive the modal call.
    if unsafe { ChooseColorW(&raw mut request) }.as_bool() {
        return Ok(Some(rgb_of(request.rgbResult)));
    }
    cancelled_or("Choosing a color").map(|()| None)
}

/// Vertical screen resolution the dialog converts point sizes with.
fn pixels_per_inch() -> i32 {
    // SAFETY: the screen DC is borrowed and released here.
    unsafe {
        let screen = GetDC(None);
        let dpi = GetDeviceCaps(Some(screen), LOGPIXELSY);
        ReleaseDC(None, screen);
        if dpi > 0 { dpi } else { 96 }
    }
}

/// Blocks until the dialog closes: call on a worker thread. The answer is the face name and whole points.
pub(super) fn font(hwnd: isize, face: &str, points: i32) -> Result<Option<(String, i32)>> {
    let mut logical = LOGFONTW { lfHeight: -(points * pixels_per_inch()).div_euclid(72).max(1), ..Default::default() };
    for (slot, unit) in logical.lfFaceName.iter_mut().zip(face.encode_utf16().take(31)) {
        *slot = unit;
    }
    let mut request = CHOOSEFONTW {
        lStructSize: u32::try_from(size_of::<CHOOSEFONTW>()).unwrap_or(u32::MAX),
        hwndOwner: owner(hwnd),
        lpLogFont: &raw mut logical,
        Flags: CF_SCREENFONTS | CF_INITTOLOGFONTSTRUCT | CF_NOVERTFONTS | CF_FORCEFONTEXIST | CF_NOSCRIPTSEL,
        ..Default::default()
    };
    // SAFETY: `request` and the LOGFONTW it points at outlive the modal call.
    if unsafe { ChooseFontW(&raw mut request) }.as_bool() {
        let end = logical.lfFaceName.iter().position(|unit| *unit == 0).unwrap_or(logical.lfFaceName.len());
        let name = String::from_utf16_lossy(&logical.lfFaceName[..end]);
        // iPointSize is in tenths of a point.
        return Ok(Some((name, (request.iPointSize + 5) / 10)));
    }
    cancelled_or("Choosing a font").map(|()| None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_round_trip_through_colorref() {
        assert_eq!(colorref((0x12, 0x34, 0x56)), COLORREF(0x0056_3412));
        assert_eq!(rgb_of(colorref((1, 2, 3))), (1, 2, 3));
    }
}
