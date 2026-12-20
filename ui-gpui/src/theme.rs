//! Translate shared logical tokens once; GPUI, not the shared theme's scale, owns physical DPI.
use crate::contract::{
    error::{Result, UiError},
    geom::Rgb,
    theme::Theme as SharedTheme,
};
use gpui::component::{Theme, ThemeMode};
use gpui::{App, Hsla, Pixels, px, rgb};

/// Convert an unscaled logical metric at the renderer boundary.
#[allow(clippy::cast_precision_loss)]
pub fn length(value: i32) -> Pixels {
    px(value as f32)
}

/// Convert an opaque shared RGB color at the renderer boundary.
pub fn color((r, g, b): Rgb) -> Hsla {
    rgb((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b)).into()
}

/// Round Kit's normalized channels rather than truncating an RGB/HSL round trip.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn shared_color(color: Hsla) -> Rgb {
    let color = color.to_rgb();
    let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
    (channel(color.r), channel(color.g), channel(color.b))
}

/// Apply the existing palette and logical typography to Kit components without multiplying physical DPI twice.
#[allow(clippy::cast_possible_truncation)]
pub fn apply(source: &SharedTheme, cx: &mut App) -> Result<()> {
    if source.font.ui_size <= 0 || source.font.editor_size <= 0 || source.radius.sm < 0 || source.radius.lg < 0 {
        return Err(UiError::InvalidInput("Theme fonts must be positive and radii nonnegative"));
    }
    Theme::change(if source.dark { ThemeMode::Dark } else { ThemeMode::Light }, None, cx);
    let theme = Theme::global_mut(cx);
    let colors = source.colors;
    theme.colors.background = color(colors.bg);
    theme.colors.foreground = color(colors.text);
    theme.colors.border = color(colors.border);
    theme.colors.button = color(colors.surface);
    theme.colors.button_foreground = color(colors.text);
    theme.colors.button_active = color(colors.bg_active);
    theme.colors.accent = color(colors.bg_active);
    theme.colors.accent_foreground = color(colors.text);
    theme.colors.primary = color(colors.accent);
    theme.colors.primary_foreground = color(colors.accent_text);
    theme.colors.muted_foreground = color(colors.text_muted);
    theme.colors.input = color(colors.border);
    theme.colors.selection = color(colors.selection);
    theme.colors.ring = color(colors.accent);
    theme.radius = length(source.radius.sm);
    theme.radius_lg = length(source.radius.lg);
    theme.font_size = px((f64::from(source.font.ui_size) * 96.0 / 72.0) as f32);
    theme.mono_font_size = px((f64::from(source.font.editor_size) * 96.0 / 72.0) as f32);
    if !source.font.ui_family.is_empty() {
        theme.font_family = source.font.ui_family.into();
    }
    if !source.font.editor_family.is_empty() {
        theme.mono_font_family = source.font.editor_family.into();
    }
    cx.refresh_windows();
    Ok(())
}
