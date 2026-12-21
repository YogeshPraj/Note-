//! Translate shared logical tokens once; GPUI, not the shared theme's scale, owns physical DPI.
use crate::contract::{
    error::{Result, UiError},
    geom::Rgb,
    theme::Theme as SharedTheme,
};
use gpui::component::{Theme, ThemeColor, ThemeMode};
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
    // `update`, not `global_mut`: buttons and check boxes paint from the Kit's second copy of the colours, which only it keeps in step.
    Theme::update(cx, |theme| {
        colours(source, &mut theme.colors);
        theme.radius = length(source.radius.sm);
        theme.radius_lg = length(source.radius.lg);
        // The Kit draws menus, tabs, buttons and labels at `text_sm`, 0.875 of this base: that text gets the asked-for size.
        theme.font_size = px((f64::from(source.font.ui_size) * 96.0 / 72.0 / 0.875) as f32);
        theme.mono_font_size = px((f64::from(source.font.editor_size) * 96.0 / 72.0) as f32);
        if !source.font.ui_family.is_empty() {
            theme.font_family = source.font.ui_family.into();
        }
        if !source.font.editor_family.is_empty() {
            theme.mono_font_family = source.font.editor_family.into();
        }
    });
    Ok(())
}

fn colours(source: &SharedTheme, to: &mut ThemeColor) {
    let from = source.colors;
    let (accent, on_accent, text) = (color(from.accent), color(from.accent_text), color(from.text));
    let shade = |amount| accent.blend(gpui::black().opacity(amount));
    to.background = color(from.bg);
    to.foreground = text;
    to.border = color(from.border);
    to.input = color(from.border);
    to.button = color(from.surface);
    to.button_foreground = text;
    to.button_active = color(from.bg_active);
    to.accent = color(from.bg_active);
    to.accent_foreground = text;
    (to.primary, to.primary_hover, to.primary_active, to.primary_foreground) = (accent, shade(0.1), shade(0.2), on_accent);
    (to.button_primary, to.button_primary_hover, to.button_primary_active, to.button_primary_foreground) = (accent, shade(0.1), shade(0.2), on_accent);
    // What Kit fills a chosen ghost button with: a pressed tool, the mode in use.
    to.secondary_active = accent.opacity(0.35);
    to.muted_foreground = color(from.text_muted);
    to.selection = color(from.selection);
    to.ring = accent;
    to.popover = color(from.bg_elevated);
    to.popover_foreground = text;
    to.tab_bar = to.background.blend(to.border.opacity(0.5));
    to.tab_foreground = color(from.text_muted);
    // The active tab merges into the page below it.
    to.tab_active = color(source.editor_bg);
    to.tab_active_foreground = text;
    to.status_bar = color(from.bg);
}
