//! Modified from `RSCode`'s tab expansion, with a new GPUI viewport over the extracted model.
//! See LICENSE.txt and NOTICE.txt for the pinned source and retained attribution.
use super::{
    Editor, EditorEvent,
    draw::{colour_runs, expand, syntax_colour, visible_rows},
    model::Position,
    wrap,
};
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
    pub gutter: Pixels,
    /// Advance of one character cell, for wrap width and indent guides.
    pub cell: Pixels,
}

/// One visual row: a whole logical line, or one wrapped segment of it.
#[derive(Debug)]
pub(super) struct Row {
    pub(super) number: usize,
    pub(super) origin: Point<Pixels>,
    line: ShapedLine,
    // The shaped string contains expanded tabs; map each displayed UTF-8 boundary back to source bytes.
    map: Vec<(usize, usize)>,
    number_label: Option<ShapedLine>,
    /// Last segment of its line: the caret at the segment end belongs here.
    last: bool,
    /// Leading indent in columns for guides; zero on continuation segments.
    indent: usize,
}

impl Row {
    fn displayed(&self, byte: usize) -> usize {
        self.map.iter().find(|(_, source)| *source >= byte).map_or(self.line.text.len(), |(drawn, _)| *drawn)
    }

    fn source(&self, drawn: usize) -> usize {
        self.map.iter().find(|(index, _)| *index >= drawn).or(self.map.last()).map_or(0, |(_, source)| *source)
    }

    /// Source byte range of the line this row shows.
    pub(super) fn span(&self) -> (usize, usize) {
        (self.map.first().map_or(0, |entry| entry.1), self.map.last().map_or(0, |entry| entry.1))
    }

    /// Horizontal position of a line-relative source byte, clamped to this row.
    pub(super) fn x_at(&self, relative: usize) -> Pixels {
        let (low, high) = self.span();
        self.origin.x + self.line.x_for_index(self.displayed(relative.clamp(low, high)))
    }

    pub(super) fn contains(&self, offset: usize) -> bool {
        let (low, high) = self.span();
        offset >= low && (offset < high || (offset == high && self.last))
    }
}

impl Editor {
    fn right_down(&mut self, event: &gpui_kit::MouseDownEvent, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        if let Some(offset) = self.point_offset(event.position).filter(|offset| !self.model.selection().contains(offset)) {
            self.finish_composition();
            if let Err(error) = self.model.select(offset..offset) {
                Self::error(error, cx);
            }
            window.notify_text_selection_changed(&self.focus);
        }
        cx.emit(EditorEvent::Context {
            x: crate::platform::pixel_integer(event.position.x.into()),
            y: crate::platform::pixel_integer(event.position.y.into()),
        });
    }

    fn left_down(&mut self, event: &gpui_kit::MouseDownEvent, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        self.focus.focus(window, cx);
        if event.modifiers.control && !self.busy {
            self.finish_composition();
            if let Some(offset) = self.point_offset(event.position)
                && let Err(error) = self.model.add_caret(offset)
            {
                Self::error(error, cx);
            }
            cx.notify();
            return;
        }
        self.selecting = true;
        if self.gutter_click(event.position, cx) {
            self.selecting = false;
            return;
        }
        self.state.column_anchor = (self.state.column_mode || event.modifiers.alt).then(|| self.point_offset(event.position)).flatten();
        self.point_select(event.position, event.modifiers.shift, window, cx);
    }

    pub(super) fn surface(cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .overflow_hidden()
            .cursor(gpui_kit::CursorStyle::IBeam)
            .on_mouse_down(MouseButton::Right, cx.listener(Self::right_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::left_down))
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
                editor.shape_rows(bounds, window, cx)
            },
            move |bounds, layout, window, cx| {
                paint_entity.update(cx, |editor, cx| {
                    window.handle_input(&editor.focus, ElementInputHandler::new(bounds, cx.entity()), cx);
                    if let Err(error) = editor.paint_rows(&layout, window, cx) {
                        Self::error(error, cx);
                    }
                    editor.layout = layout;
                    editor.sync_popup_anchor(cx);
                });
            },
        )
        .size_full()
    }

    fn shape_rows(&self, bounds: Bounds<Pixels>, window: &gpui_kit::Window, cx: &gpui_kit::App) -> Layout {
        let style = window.text_style();
        let height = window.line_height().max(px(1.));
        let count = visible_rows(bounds.size.height, height);
        let label = |text: String| {
            let run = TextRun {
                len: text.len(),
                font: style.font(),
                color: self.palette.line_fg.unwrap_or(cx.theme().muted_foreground),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window.text_system().shape_line(text.into(), style.font_size.to_pixels(window.rem_size()), &[run], None)
        };
        let cell = label("0".to_owned()).width.max(px(1.));
        let margins = self.settings.line_numbers && self.state.margins;
        let gutter = if margins { label(format!(" {} ", self.model.lines().len())).width } else { px(0.) };
        let columns = self.wrap_columns(bounds.size.width, gutter, cell);
        let scroll = if self.state.flow.wrap { px(0.) } else { self.scroll.x };
        let rows = self
            .model
            .lines()
            .iter()
            .enumerate()
            .skip(self.first_line)
            .filter(|(number, _)| !self.is_hidden(*number))
            .flat_map(|(number, text)| self.line_rows(number, text, columns, window, cx))
            .take(count)
            .enumerate()
            .map(|(visible, mut row)| {
                row.origin = point(bounds.left() + gutter - scroll, bounds.top() + height * f32::from(to_u16(visible)));
                row.number_label = row.number_label.and(margins.then(|| label(format!("{}{} ", self.gutter_mark(row.number), row.number + 1))));
                row
            })
            .collect();
        Layout { bounds: Some(bounds), rows, height, gutter, cell }
    }

    /// Shape one logical line into one row, or several when soft wrap splits it.
    fn line_rows(&self, number: usize, text: &str, columns: usize, window: &gpui_kit::Window, cx: &gpui_kit::App) -> Vec<Row> {
        let style = window.text_style();
        let symbols = self.state.symbols;
        let tab = self.tab_width();
        let (drawn, map) = expand(text, tab, symbols);
        let spans = self.state.spans(self.model.lines(), self.model.revision(), number);
        let theme = cx.theme();
        let parts = if columns == usize::MAX { std::iter::once(0..drawn.len()).collect() } else { wrap::segments(&drawn, columns) };
        let count = parts.len();
        parts
            .into_iter()
            .enumerate()
            .map(|(index, part)| {
                let local = wrap::segment_map(&map, &part);
                let piece = &drawn[part];
                let mut runs =
                    colour_runs(piece, &local, &spans, &style.font(), self.palette.fg.unwrap_or(style.color), |kind| syntax_colour(kind, theme, &self.palette));
                let shown = if self.state.flow.marks && index + 1 < count {
                    runs.push(TextRun {
                        len: '↵'.len_utf8(),
                        font: style.font(),
                        color: theme.muted_foreground,
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    });
                    format!("{piece}↵")
                } else {
                    piece.to_owned()
                };
                let line = window.text_system().shape_line(shown.into(), style.font_size.to_pixels(window.rem_size()), &runs, None);
                let label = (index == 0).then(|| line.clone());
                Row {
                    number,
                    origin: Point::default(),
                    line,
                    map: local,
                    number_label: label,
                    last: index + 1 == count,
                    indent: if index == 0 && self.state.flow.guides { wrap::indent_columns(text, tab) } else { 0 },
                }
            })
            .collect()
    }

    fn paint_rows(&self, layout: &Layout, window: &mut gpui_kit::Window, cx: &mut Context<Self>) -> std::io::Result<()> {
        let selection = self.model.selection();
        let marked = self.marked.as_ref();
        let same_word = self.smart_word();
        if let (Some(background), Some(bounds)) = (self.palette.bg, layout.bounds) {
            window.paint_quad(fill(bounds, background));
        }
        for row in &layout.rows {
            let line_start = self.model.offset_at(Position::new(row.number, 0))?;
            let (low, high) = row.span();
            let (start, end) = (line_start + low, line_start + high);
            let x = |offset: usize| row.x_at(offset.clamp(start, end) - line_start);
            self.paint_backdrop(layout, row, line_start, same_word.as_deref(), window, cx);
            if row.indent > 0 {
                let tab = self.tab_width();
                for column in (tab..row.indent).step_by(tab) {
                    let left = row.origin.x + layout.cell * f32::from(to_u16(column));
                    window.paint_quad(fill(Bounds::new(point(left, row.origin.y), size(px(1.), layout.height)), cx.theme().muted_foreground.opacity(0.3)));
                }
            }
            for mark in self.search_marks().iter().filter(|mark| mark.end > start && mark.start <= end) {
                let (left, right) = (x(mark.start), x(mark.end));
                window.paint_quad(fill(
                    Bounds::new(point(left, row.origin.y), size((right - left).max(px(2.)), layout.height)),
                    cx.theme().warning.opacity(0.35),
                ));
            }
            if !selection.is_empty() && selection.end > start && selection.start <= end {
                let (left, right) = (x(selection.start), x(selection.end));
                window.paint_quad(fill(Bounds::new(point(left, row.origin.y), size((right - left).max(px(2.)), layout.height)), cx.theme().selection));
            }
            row.line.paint(row.origin, layout.height, TextAlign::Left, None, window, cx).map_err(std::io::Error::other)?;
            if let Some(range) = marked.filter(|range| range.end > start && range.start <= end) {
                let (left, right) = (x(range.start), x(range.end));
                window.paint_quad(fill(
                    Bounds::new(point(left, row.origin.y + layout.height - px(1.)), size((right - left).max(px(1.)), px(1.))),
                    self.palette.fg.unwrap_or(cx.theme().foreground),
                ));
            }
            if self.focus.is_focused(window) && self.model.cursor().checked_sub(line_start).is_some_and(|relative| row.contains(relative)) {
                window.paint_quad(fill(
                    Bounds::new(point(x(self.model.cursor()), row.origin.y), size(px(1.), layout.height)),
                    self.palette.fg.unwrap_or(cx.theme().foreground),
                ));
            }
        }
        self.paint_edge(layout, window, cx);
        self.paint_gutter(layout, window, cx)
    }

    fn paint_gutter(&self, layout: &Layout, window: &mut gpui_kit::Window, cx: &mut Context<Self>) -> std::io::Result<()> {
        if let Some(bounds) = layout.bounds {
            let fallback = self.palette.bg.unwrap_or(cx.theme().background);
            window.paint_quad(fill(Bounds::new(bounds.origin, size(layout.gutter, bounds.size.height)), self.palette.line_bg.unwrap_or(fallback)));
            for row in &layout.rows {
                if let Some(label) = &row.number_label {
                    let origin = point(bounds.left() + layout.gutter - label.width - px(8.), row.origin.y);
                    label.paint(origin, layout.height, TextAlign::Left, None, window, cx).map_err(std::io::Error::other)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn point_offset(&self, position: Point<Pixels>) -> Option<usize> {
        let row = self.layout.rows.iter().find(|row| position.y < row.origin.y + self.layout.height).or_else(|| self.layout.rows.last())?;
        let drawn = row.line.closest_index_for_x(position.x - row.origin.x);
        let byte = row.source(drawn).min(self.model.lines()[row.number].len());
        self.model.offset_at(Position::new(row.number, self.model.lines()[row.number][..byte].chars().count())).ok()
    }

    fn point_select(&mut self, position: Point<Pixels>, extend: bool, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.finish_composition();
        if let Some(anchor) = self.state.column_anchor {
            if let Some(head) = self.point_offset(position)
                && let Err(error) = self.select_columns(anchor, head)
            {
                Self::error(error, cx);
            }
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
            return;
        }
        if let Some(head) = self.point_offset(position) {
            let selection = self.model.selection();
            let anchor = if extend { if self.model.selection_reversed() { selection.end } else { selection.start } } else { head };
            if let Err(error) = self.model.set_selection(anchor, head) {
                Self::error(error, cx);
            }
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
        }
    }

    pub(super) fn range_bounds(&self, range: std::ops::Range<usize>) -> Option<Bounds<Pixels>> {
        let position = self.model.position_at(range.start).ok()?;
        let start = self.model.offset_at(Position::new(position.line, 0)).ok()?;
        let relative = range.start - start;
        let mut lines = self.layout.rows.iter().filter(|row| row.number == position.line);
        let row = lines.clone().find(|row| row.contains(relative)).or_else(|| lines.next_back())?;
        let (low, high) = row.span();
        let left = row.origin.x + row.line.x_for_index(row.displayed(relative.clamp(low, high)));
        let right = row.origin.x + row.line.x_for_index(row.displayed(range.end.saturating_sub(start).clamp(low, high)));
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
            if self.state.flow.wrap && position.line > self.first_line && !self.layout.rows.iter().any(|row| row.number == position.line) {
                self.first_line = position.line;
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
