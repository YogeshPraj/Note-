//! Colours of the syntax kinds (for the minimap) and which invisible characters are shown.
use super::{palette::Palette, syntax::Kind};

pub(super) fn syntax_colour(kind: Kind, theme: &gpui_kit::component::Theme, palette: &Palette) -> gpui_kit::Hsla {
    match kind {
        Kind::Keyword => theme.blue,
        Kind::Type => theme.cyan,
        Kind::Str | Kind::Added => theme.green,
        Kind::Comment => theme.muted_foreground,
        Kind::Number => theme.magenta,
        Kind::Tag => theme.yellow,
        Kind::Removed => theme.red,
        Kind::Function => palette.func.or(palette.fg).unwrap_or(theme.foreground),
        Kind::Property => palette.prop.or(palette.fg).unwrap_or(theme.foreground),
    }
}

/// Which invisible characters are drawn.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Symbols {
    pub whitespace: bool,
    pub control: bool,
    pub eol: bool,
}
