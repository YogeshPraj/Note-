//! Style Configurator roles the editor paints itself: default text, background, line numbers, functions and properties.
//! The other roles reach the editor through the Kit palette entries set by the application's look.
use super::Editor;
use gpui_kit::{Context, Hsla};
use notepp_core::{
    sci::Theme,
    settings::{self, Settings},
};

/// Resolved colours; `None` keeps the Kit theme colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Palette {
    pub fg: Option<Hsla>,
    pub bg: Option<Hsla>,
    pub line_fg: Option<Hsla>,
    pub line_bg: Option<Hsla>,
    pub func: Option<Hsla>,
    pub prop: Option<Hsla>,
}

impl Palette {
    /// The roles of the theme in use: the built-in colours with the user's overrides applied.
    pub(crate) fn resolve(settings: &Settings, dark: bool) -> Self {
        let theme = settings::themed(if dark { Theme::dark() } else { Theme::light() }, settings.colors(dark));
        let role = |key: &str| settings::color_of(&theme, key).map(notepp_ui_gpui::theme::color);
        Self { fg: role("fg"), bg: role("bg"), line_fg: role("line_no_fg"), line_bg: role("line_no_bg"), func: role("func"), prop: role("prop") }
    }
}

impl Editor {
    /// Use these style colours from the next paint on.
    pub(crate) fn set_palette(&mut self, palette: Palette, cx: &mut Context<Self>) {
        if self.palette != palette {
            self.palette = palette;
            self.layout = super::view::Layout::default();
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_resolve_from_the_theme_in_use_with_overrides() {
        let mut settings = Settings::default();
        settings.dark_colors.insert("func".into(), "#102030".into());
        settings.light_colors.insert("line_no_bg".into(), "#ABCDEF".into());
        let dark = Palette::resolve(&settings, true);
        assert_eq!(dark.func, Some(notepp_ui_gpui::theme::color((0x10, 0x20, 0x30))));
        assert_ne!(dark.line_bg, Some(notepp_ui_gpui::theme::color((0xAB, 0xCD, 0xEF))));
        let light = Palette::resolve(&settings, false);
        assert_eq!(light.line_bg, Some(notepp_ui_gpui::theme::color((0xAB, 0xCD, 0xEF))));
        assert!([dark.fg, dark.bg, dark.line_fg, dark.prop].iter().all(Option::is_some));
        assert_ne!(dark.fg, dark.bg);
    }
}
