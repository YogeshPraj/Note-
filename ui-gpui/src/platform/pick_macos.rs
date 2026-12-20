//! The system's color and font panels, shown in a modal session until the user closes them. The panels have no OK or
//! Cancel: what they show when closed is the answer, and an unchanged one counts as cancelled.
use super::backend;
use crate::contract::{error::Result, geom::Rgb};
use gpui::BackgroundExecutor;
use objc2::{MainThreadMarker, rc::Retained};
use objc2_app_kit::{NSApplication, NSColor, NSColorPanel, NSColorSpace, NSFont, NSFontManager, NSFontPanel, NSWindow};
use objc2_foundation::NSString;
use std::time::Duration;

fn main_thread() -> Result<MainThreadMarker> {
    MainThreadMarker::new().ok_or_else(|| backend("Showing a system panel", "not on the main thread"))
}

/// Keep `panel` modal until it is closed, giving the application's own work a turn between event batches.
async fn until_closed(panel: &NSWindow, mtm: MainThreadMarker, executor: &BackgroundExecutor) {
    let app = NSApplication::sharedApplication(mtm);
    panel.makeKeyAndOrderFront(None);
    let session = app.beginModalSessionForWindow(panel);
    while panel.isVisible() {
        // SAFETY: `session` came from beginModalSessionForWindow and has not been ended.
        unsafe { app.runModalSession(session) };
        executor.timer(Duration::from_millis(16)).await;
    }
    // SAFETY: as above; ended exactly once.
    unsafe { app.endModalSession(session) };
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "a component clamped to 0..=1 scales into 0..=255")]
fn byte(component: f64) -> u8 {
    (component.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn rgb_of(colour: &NSColor) -> Option<Rgb> {
    let srgb = colour.colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())?;
    Some((byte(srgb.redComponent()), byte(srgb.greenComponent()), byte(srgb.blueComponent())))
}

pub(super) async fn colour(initial: Rgb, executor: BackgroundExecutor) -> Result<Option<Rgb>> {
    let mtm = main_thread()?;
    let panel = NSColorPanel::sharedColorPanel(mtm);
    let (red, green, blue) = initial;
    let start = NSColor::colorWithSRGBRed_green_blue_alpha(f64::from(red) / 255.0, f64::from(green) / 255.0, f64::from(blue) / 255.0, 1.0);
    panel.setShowsAlpha(false);
    panel.setColor(&start);
    until_closed(&panel, mtm, &executor).await;
    Ok(rgb_of(&panel.color()).filter(|chosen| *chosen != initial))
}

#[allow(clippy::cast_possible_truncation, reason = "a font size in points is far inside i32")]
fn whole_points(size: f64) -> i32 {
    size.round().clamp(1.0, 1000.0) as i32
}

pub(super) async fn font(face: String, points: i32, executor: BackgroundExecutor) -> Result<Option<(String, i32)>> {
    let mtm = main_thread()?;
    let start: Retained<NSFont> = NSFont::fontWithName_size(&NSString::from_str(&face), f64::from(points))
        .or_else(|| NSFont::userFixedPitchFontOfSize(f64::from(points)))
        .ok_or_else(|| backend("Choosing a font", "no font to start from"))?;
    NSFontManager::sharedFontManager(mtm).setSelectedFont_isMultiple(&start, false);
    let panel = NSFontPanel::sharedFontPanel(mtm);
    until_closed(&panel, mtm, &executor).await;
    let chosen = panel.panelConvertFont(&start);
    let name = chosen.familyName().map(|name| name.to_string()).unwrap_or(face.clone());
    let answer = (name, whole_points(chosen.pointSize()));
    Ok((answer != (face, points)).then_some(answer))
}
