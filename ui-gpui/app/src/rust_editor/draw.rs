//! Drawn-text helpers: tab/invisible expansion with a source-byte map, syntax colour runs and viewport sizing.
// Modified from RSCode editor.rs expand_tabs/push_drawn_char: source-byte mapping replaces workbench columns.
use super::{
    palette::Palette,
    syntax::{Kind, Span},
};
use gpui_kit::{Pixels, TextRun};
use notepp_core::num::to_usize;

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

pub(super) fn visible_rows(height: Pixels, line: Pixels) -> usize {
    let height = crate::platform::pixel_integer(height.into()).max(0);
    let line = crate::platform::pixel_integer(line.into()).max(1);
    to_usize(height / line).saturating_add(2)
}

pub(super) fn expand(text: &str, tab: usize, symbols: Symbols) -> (String, Vec<(usize, usize)>) {
    let mut drawn = String::new();
    let mut map = vec![(0, 0)];
    let mut column = 0;
    for (source, ch) in text.char_indices() {
        if ch == '\t' {
            let width = tab - column % tab;
            for index in 0..width {
                drawn.push(if symbols.whitespace && index == 0 { '→' } else { ' ' });
                map.push((drawn.len(), if index + 1 == width { source + 1 } else { source }));
            }
            column += width;
        } else {
            drawn.push(match ch {
                ' ' if symbols.whitespace => '·',
                ch if ch.is_ascii_control() && symbols.control => char::from_u32(0x2400 + u32::from(ch)).unwrap_or(' '),
                ch if ch.is_ascii_control() => ' ',
                ch => ch,
            });
            map.push((drawn.len(), source + ch.len_utf8()));
            column += 1;
        }
    }
    if symbols.eol {
        drawn.push('¶');
        map.push((drawn.len(), text.len()));
    }
    (drawn, map)
}

/// Which invisible characters are drawn.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Symbols {
    pub whitespace: bool,
    pub control: bool,
    pub eol: bool,
}

/// Drawn offset of a source byte, the same lookup `Row::displayed` uses.
pub(super) fn drawn_offset(map: &[(usize, usize)], byte: usize) -> usize {
    map.iter().find(|(_, source)| *source >= byte).map_or_else(|| map.last().map_or(0, |entry| entry.0), |(drawn, _)| *drawn)
}

/// Text runs for one line: `colour_of` gives each highlight span's colour; the rest uses the default colour.
pub(super) fn colour_runs(
    drawn: &str,
    map: &[(usize, usize)],
    spans: &[Span],
    font: &gpui_kit::Font,
    default: gpui_kit::Hsla,
    colour_of: impl Fn(Kind) -> gpui_kit::Hsla,
) -> Vec<TextRun> {
    let run = |len: usize, color| TextRun { len, font: font.clone(), color, background_color: None, underline: None, strikethrough: None };
    let mut runs = Vec::new();
    let mut at = 0;
    for span in spans {
        let (start, end) = (drawn_offset(map, span.range.start).max(at), drawn_offset(map, span.range.end).min(drawn.len()));
        if end <= start {
            continue;
        }
        if start > at {
            runs.push(run(start - at, default));
        }
        runs.push(run(end - start, colour_of(span.kind)));
        at = end;
    }
    if at < drawn.len() {
        runs.push(run(drawn.len() - at, default));
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::px;

    #[test]
    fn tab_mapping_preserves_unicode_source_boundaries() {
        let (drawn, map) = expand("é\t🙂", 4, Symbols::default());
        assert_eq!(drawn, "é   🙂");
        assert_eq!(map, vec![(0, 0), (2, 2), (3, 2), (4, 2), (5, 3), (9, 7)]);
    }

    #[test]
    fn invisible_symbols_keep_the_byte_map_aligned() {
        let (drawn, map) = expand("a \tb", 4, Symbols { whitespace: true, control: false, eol: true });
        assert_eq!(drawn, "a·→ b¶");
        assert_eq!(map.last(), Some(&(drawn.len(), 4)));
        assert_eq!(drawn_offset(&map, 4), drawn.len() - '¶'.len_utf8());
    }

    #[test]
    fn viewport_work_is_bounded_by_height_not_document_length() {
        assert_eq!(visible_rows(px(400.), px(20.)), 22);
        assert_eq!(visible_rows(px(0.), px(20.)), 2);
    }
}
