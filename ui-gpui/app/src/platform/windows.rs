//! Windows development-profile setup and checked display-coordinate adaptation.
#[allow(clippy::cast_possible_truncation)]
pub(crate) fn pixel_integer(value: f32) -> i32 {
    value.round() as i32
}

#[allow(clippy::cast_precision_loss)]
pub(crate) fn logical_point(x: i32, y: i32) -> gpui_kit::Point<gpui_kit::Pixels> {
    gpui_kit::point(gpui_kit::px(x as f32), gpui_kit::px(y as f32))
}
