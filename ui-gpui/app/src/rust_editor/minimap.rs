//! Minimap: a shrunken overview of the shared document with its visible window; click or drag to scroll. It reads the one `Model`.
use super::{Editor, highlight::style_name};
use gpui_kit::{
    Bounds, Context, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Point, Styled as _, Window, canvas,
    component::ActiveTheme as _, div, fill, point, px, size,
};
use notepp_core::{
    commands as c,
    num::{to_u16, to_usize},
};

pub(super) const COMMANDS: &[usize] = &[c::ID_MINIMAP];
const WIDTH: f32 = 96.;
/// Pixel height of one overview row; long documents sample every `stride`-th line.
const ROW: f32 = 2.;
const COLUMN: f32 = 0.8;
const MAX_COLUMNS: usize = 110;
/// Larger documents are drawn in one muted colour so painting never tokenizes the whole file.
const COLOURED_LINES: usize = 3000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Minimap {
    #[default]
    Hidden,
    Shown,
}

impl Minimap {
    pub(super) fn toggled(self) -> Self {
        if self == Self::Shown { Self::Hidden } else { Self::Shown }
    }
}

fn columns(count: usize) -> Pixels {
    px(COLUMN) * f32::from(to_u16(count.min(MAX_COLUMNS)))
}

impl Editor {
    /// Overview rows that fit `height` and how many document lines each one stands for.
    fn minimap_scale(&self, height: Pixels) -> (usize, usize) {
        let rows = to_usize(crate::platform::pixel_integer(height.into()).max(2) / 2);
        (rows, self.model.lines().len().max(1).div_ceil(rows))
    }

    pub(super) fn minimap(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        (self.state.minimap == Minimap::Shown).then(|| {
            let entity = cx.entity();
            div()
                .w(px(WIDTH))
                .h_full()
                .flex_none()
                .border_l_1()
                .border_color(cx.theme().border)
                .on_mouse_down(MouseButton::Left, cx.listener(|editor, event: &gpui_kit::MouseDownEvent, _, cx| editor.minimap_seek(event.position, cx)))
                .on_mouse_move(cx.listener(|editor, event: &gpui_kit::MouseMoveEvent, _, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        editor.minimap_seek(event.position, cx);
                    }
                }))
                .child(
                    canvas(
                        |bounds, _, _| bounds,
                        move |bounds, _, window, cx| {
                            entity.update(cx, |editor, cx| {
                                editor.state.minimap_bounds = Some(bounds);
                                editor.paint_minimap(bounds, window, cx);
                            });
                        },
                    )
                    .size_full(),
                )
        })
    }

    /// Scroll so the clicked overview row is centred in the editor.
    fn minimap_seek(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(bounds) = self.state.minimap_bounds else { return };
        let offset: f32 = (position.y - bounds.top()).into();
        let (_, stride) = self.minimap_scale(bounds.size.height);
        let row = to_usize(crate::platform::pixel_integer(offset / ROW).max(0));
        let line = (row * stride).min(self.model.lines().len().saturating_sub(1));
        let (_, shown) = self.visible_lines(cx);
        self.scroll_to_line(line.saturating_sub(shown / 2), cx);
        cx.notify();
    }

    fn paint_minimap(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let theme = cx.theme();
        window.paint_quad(fill(bounds, theme.highlight_theme.style.editor_background.unwrap_or(theme.background)));
        let (rows, stride) = self.minimap_scale(bounds.size.height);
        let lines = self.model.lines();
        let left = bounds.left() + px(4.);
        for (row, text) in lines.iter().step_by(stride).enumerate().take(rows) {
            let trimmed = text.trim_start();
            if trimmed.is_empty() {
                continue;
            }
            let top = bounds.top() + px(ROW) * f32::from(to_u16(row));
            let indent = text.len() - trimmed.len();
            let mut bar = |from: usize, to: usize, colour| {
                let (from, to) = (from.min(MAX_COLUMNS), to.min(MAX_COLUMNS));
                if to > from {
                    window.paint_quad(fill(Bounds::new(point(left + columns(from), top), size(columns(to - from), px(1.))), colour));
                }
            };
            bar(indent, indent + trimmed.len(), theme.muted_foreground.opacity(0.35));
            if lines.len() <= COLOURED_LINES {
                for span in self.state.spans(lines, self.model.revision(), row * stride) {
                    let syntax = &theme.highlight_theme.style.syntax;
                    let colour = style_name(span.kind).iter().find_map(|name| syntax.style(name)?.color).unwrap_or(theme.foreground);
                    bar(span.range.start, span.range.end, colour.opacity(0.85));
                }
            }
        }
        let (top_line, shown) = self.visible_lines(cx);
        let first = (top_line / stride).min(rows);
        let last = (top_line + shown).div_ceil(stride).clamp(first + 1, rows.max(first + 1));
        let top = bounds.top() + px(ROW) * f32::from(to_u16(first));
        window.paint_quad(fill(
            Bounds::new(point(bounds.left(), top), size(bounds.size.width, px(ROW) * f32::from(to_u16(last - first)))),
            theme.list_active.opacity(0.3),
        ));
    }

    pub(super) fn toggle_minimap(&mut self) {
        self.state.minimap = self.state.minimap.toggled();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggling_shows_and_hides() {
        assert_eq!(Minimap::default().toggled(), Minimap::Shown);
        assert_eq!(Minimap::Shown.toggled(), Minimap::Hidden);
    }
}
