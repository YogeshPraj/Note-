//! Modified from `RSCode`'s tab expansion, with a new GPUI viewport over the extracted model.
//! See LICENSE.txt and NOTICE.txt for the pinned source and retained attribution.
use super::{Editor, model::Position};
use gpui_kit::{
    Bounds, Context, ElementInputHandler, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _, Pixels, Point, ShapedLine, Styled as _,
    TextAlign, TextRun, canvas, component::ActiveTheme as _, div, fill, point, px, size,
};
use notepp_core::num::{to_u16, to_usize};

#[derive(Debug, Default)]
pub(super) struct Layout {
    pub bounds: Option<Bounds<Pixels>>,
    pub rows: Vec<Row>,
    pub height: Pixels,
}

#[derive(Debug)]
pub(super) struct Row {
    number: usize,
    origin: Point<Pixels>,
    line: ShapedLine,
    // The shaped string contains expanded tabs; map each displayed UTF-8 boundary back to source bytes.
    map: Vec<(usize, usize)>,
}

impl Row {
    fn displayed(&self, byte: usize) -> usize {
        self.map.iter().find(|(_, source)| *source >= byte).map_or(self.line.text.len(), |(drawn, _)| *drawn)
    }

    fn source(&self, drawn: usize) -> usize {
        self.map.iter().find(|(index, _)| *index >= drawn).map_or(0, |(_, source)| *source)
    }
}

impl Editor {
    pub(super) fn surface(cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .overflow_hidden()
            .cursor(gpui_kit::CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|editor, event: &gpui_kit::MouseDownEvent, window, cx| {
                    editor.focus.focus(window, cx);
                    editor.selecting = true;
                    editor.point_select(event.position, event.modifiers.shift, window, cx);
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(|editor, _, _, _| editor.selecting = false))
            .on_mouse_move(cx.listener(|editor, event: &gpui_kit::MouseMoveEvent, window, cx| {
                if editor.selecting && event.pressed_button == Some(MouseButton::Left) {
                    editor.point_select(event.position, true, window, cx);
                }
            }))
            .on_scroll(cx.listener(|editor, event: &gpui_kit::ScrollEvent, _, cx| {
                let delta = event.delta.pixel_delta(editor.layout.height);
                let height = crate::platform::pixel_integer(editor.layout.height.into()).max(1);
                let steps = crate::platform::pixel_integer(delta.y.into()) / height;
                editor.first_line = if steps < 0 {
                    editor.first_line.saturating_add(to_usize(steps.unsigned_abs()))
                } else {
                    editor.first_line.saturating_sub(to_usize(steps))
                };
                editor.first_line = editor.first_line.min(editor.model.lines().len().saturating_sub(1));
                editor.scroll.x = (editor.scroll.x - delta.x).max(px(0.));
                cx.notify();
            }))
            .child(Self::drawing(cx))
    }

    fn drawing(cx: &mut Context<Self>) -> impl IntoElement {
        let prepaint_entity = cx.entity();
        let paint_entity = prepaint_entity.clone();
        canvas(
            move |bounds, window, cx| {
                let editor = prepaint_entity.read(cx);
                editor.shape_rows(bounds, window)
            },
            move |bounds, layout, window, cx| {
                paint_entity.update(cx, |editor, cx| {
                    window.handle_input(&editor.focus, ElementInputHandler::new(bounds, cx.entity()), cx);
                    if let Err(error) = editor.paint_rows(&layout, window, cx) {
                        editor.error(error, cx);
                    }
                    editor.layout = layout;
                });
            },
        )
        .size_full()
    }

    fn shape_rows(&self, bounds: Bounds<Pixels>, window: &gpui_kit::Window) -> Layout {
        let style = window.text_style();
        let height = window.line_height().max(px(1.));
        let count = visible_rows(bounds.size.height, height);
        let rows = self
            .model
            .lines()
            .iter()
            .enumerate()
            .skip(self.first_line)
            .take(count)
            .enumerate()
            .map(|(visible, (number, text))| {
                let (drawn, map) = expand(text, to_usize(self.settings.tab_width.clamp(1, 32)));
                let run = TextRun { len: drawn.len(), font: style.font(), color: style.color, background_color: None, underline: None, strikethrough: None };
                let line = window.text_system().shape_line(drawn.into(), style.font_size.to_pixels(window.rem_size()), &[run], None);
                Row { number, origin: point(bounds.left() - self.scroll.x, bounds.top() + height * f32::from(to_u16(visible))), line, map }
            })
            .collect();
        Layout { bounds: Some(bounds), rows, height }
    }

    fn paint_rows(&self, layout: &Layout, window: &mut gpui_kit::Window, cx: &mut Context<Self>) -> std::io::Result<()> {
        let selection = self.model.selection();
        let marked = self.marked.as_ref();
        for row in &layout.rows {
            let start = self.model.offset_at(Position::new(row.number, 0))?;
            let end = start + self.model.lines()[row.number].len();
            let x = |offset| row.origin.x + row.line.x_for_index(row.displayed(offset));
            if !selection.is_empty() && selection.end > start && selection.start <= end {
                let left = x(selection.start.saturating_sub(start).min(end - start));
                let right = x(selection.end.saturating_sub(start).min(end - start));
                window.paint_quad(fill(Bounds::new(point(left, row.origin.y), size((right - left).max(px(2.)), layout.height)), cx.theme().selection));
            }
            row.line.paint(row.origin, layout.height, TextAlign::Left, None, window, cx).map_err(std::io::Error::other)?;
            if let Some(range) = marked.filter(|range| range.end > start && range.start <= end) {
                let left = x(range.start.saturating_sub(start).min(end - start));
                let right = x(range.end.saturating_sub(start).min(end - start));
                window.paint_quad(fill(
                    Bounds::new(point(left, row.origin.y + layout.height - px(1.)), size((right - left).max(px(1.)), px(1.))),
                    cx.theme().foreground,
                ));
            }
            if self.focus.is_focused(window) && self.model.cursor() >= start && self.model.cursor() <= end {
                window.paint_quad(fill(Bounds::new(point(x(self.model.cursor() - start), row.origin.y), size(px(1.), layout.height)), cx.theme().foreground));
            }
        }
        Ok(())
    }

    pub(super) fn point_offset(&self, position: Point<Pixels>) -> Option<usize> {
        let row = self.layout.rows.iter().find(|row| position.y < row.origin.y + self.layout.height).or_else(|| self.layout.rows.last())?;
        let byte = row.source(row.line.closest_index_for_x(position.x - row.origin.x));
        self.model.offset_at(Position::new(row.number, self.model.lines()[row.number][..byte].chars().count())).ok()
    }

    fn point_select(&mut self, position: Point<Pixels>, extend: bool, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.finish_composition();
        if let Some(head) = self.point_offset(position) {
            let selection = self.model.selection();
            let anchor = if extend { if self.model.selection_reversed() { selection.end } else { selection.start } } else { head };
            if let Err(error) = self.model.set_selection(anchor, head) {
                self.error(error, cx);
            }
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
        }
    }

    pub(super) fn range_bounds(&self, range: std::ops::Range<usize>) -> Option<Bounds<Pixels>> {
        let position = self.model.position_at(range.start).ok()?;
        let row = self.layout.rows.iter().find(|row| row.number == position.line)?;
        let start = self.model.offset_at(Position::new(position.line, 0)).ok()?;
        let left = row.origin.x + row.line.x_for_index(row.displayed(range.start - start));
        let right = row.origin.x + row.line.x_for_index(row.displayed(range.end.saturating_sub(start)));
        Some(Bounds::new(point(left, row.origin.y), size((right - left).max(px(1.)), self.layout.height)))
    }

    pub(super) fn reveal_cursor(&mut self) {
        if let Ok(position) = self.model.position_at(self.model.cursor()) {
            let rows = self.layout.rows.len().saturating_sub(1).max(1);
            if position.line < self.first_line {
                self.first_line = position.line;
            }
            if position.line >= self.first_line + rows {
                self.first_line = position.line.saturating_sub(rows - 1);
            }
            if let Some(bounds) = self.range_bounds(self.model.cursor()..self.model.cursor())
                && let Some(viewport) = self.layout.bounds
            {
                if bounds.left() < viewport.left() {
                    self.scroll.x = (self.scroll.x - (viewport.left() - bounds.left())).max(px(0.));
                }
                if bounds.right() > viewport.right() {
                    self.scroll.x += bounds.right() - viewport.right();
                }
            }
        }
    }
}

fn visible_rows(height: Pixels, line: Pixels) -> usize {
    let height = crate::platform::pixel_integer(height.into()).max(0);
    let line = crate::platform::pixel_integer(line.into()).max(1);
    to_usize(height / line).saturating_add(2)
}

// Modified from RSCode editor.rs expand_tabs/push_drawn_char: source-byte mapping replaces workbench columns.
fn expand(text: &str, tab: usize) -> (String, Vec<(usize, usize)>) {
    let mut drawn = String::new();
    let mut map = vec![(0, 0)];
    let mut column = 0;
    for (source, ch) in text.char_indices() {
        if ch == '\t' {
            let width = tab - column % tab;
            for index in 0..width {
                drawn.push(' ');
                map.push((drawn.len(), if index + 1 == width { source + 1 } else { source }));
            }
            column += width;
        } else {
            drawn.push(if ch.is_ascii_control() { ' ' } else { ch });
            map.push((drawn.len(), source + ch.len_utf8()));
            column += 1;
        }
    }
    (drawn, map)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_mapping_preserves_unicode_source_boundaries() {
        let (drawn, map) = expand("é\t🙂", 4);
        assert_eq!(drawn, "é   🙂");
        assert_eq!(map, vec![(0, 0), (2, 2), (3, 2), (4, 2), (5, 3), (9, 7)]);
    }

    #[test]
    fn viewport_work_is_bounded_by_height_not_document_length() {
        assert_eq!(visible_rows(px(400.), px(20.)), 22);
        assert_eq!(visible_rows(px(0.), px(20.)), 2);
    }
}
