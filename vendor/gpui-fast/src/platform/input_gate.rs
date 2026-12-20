//! Reject stale native IME callbacks as well as ordinary event dispatch.
use super::{App, Bounds, ClipboardItem, InputHandler, Pixels, Point, TextInputConfiguration, UTF16Selection, Window};
use std::ops::Range;

pub(super) struct InputGate(pub(super) Box<dyn InputHandler>);

impl InputHandler for InputGate {
    fn selected_text_range(&mut self, ignore_disabled: bool, window: &mut Window, cx: &mut App) -> Option<UTF16Selection> {
        window.is_input_enabled().then(|| self.0.selected_text_range(ignore_disabled, window, cx)).flatten()
    }

    fn marked_text_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        window.is_input_enabled().then(|| self.0.marked_text_range(window, cx)).flatten()
    }

    fn text_for_range(&mut self, range: Range<usize>, adjusted: &mut Option<Range<usize>>, window: &mut Window, cx: &mut App) -> Option<String> {
        window.is_input_enabled().then(|| self.0.text_for_range(range, adjusted, window, cx)).flatten()
    }

    fn replace_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, window: &mut Window, cx: &mut App) {
        if window.is_input_enabled() {
            self.0.replace_text_in_range(range, text, window, cx);
        }
    }

    fn replace_and_mark_text_in_range(&mut self, range: Option<Range<usize>>, text: &str, selected: Option<Range<usize>>, window: &mut Window, cx: &mut App) {
        if window.is_input_enabled() {
            self.0.replace_and_mark_text_in_range(range, text, selected, window, cx);
        }
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut App) {
        if window.is_input_enabled() {
            self.0.unmark_text(window, cx);
        }
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut App) {
        if window.is_input_enabled() {
            self.0.paste(item, window, cx);
        }
    }

    fn bounds_for_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        window.is_input_enabled().then(|| self.0.bounds_for_range(range, window, cx)).flatten()
    }

    fn selection_bounds_for_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) -> Vec<Bounds<Pixels>> {
        if window.is_input_enabled() { self.0.selection_bounds_for_range(range, window, cx) } else { Vec::new() }
    }

    fn character_index_for_point(&mut self, point: Point<Pixels>, window: &mut Window, cx: &mut App) -> Option<usize> {
        window.is_input_enabled().then(|| self.0.character_index_for_point(point, window, cx)).flatten()
    }

    fn set_selected_text_range(&mut self, range: Range<usize>, window: &mut Window, cx: &mut App) {
        if window.is_input_enabled() {
            self.0.set_selected_text_range(range, window, cx);
        }
    }

    fn element_bounds(&mut self, window: &mut Window, cx: &mut App) -> Option<Bounds<Pixels>> {
        window.is_input_enabled().then(|| self.0.element_bounds(window, cx)).flatten()
    }

    fn text_length_utf16(&mut self, window: &mut Window, cx: &mut App) -> Option<usize> {
        window.is_input_enabled().then(|| self.0.text_length_utf16(window, cx)).flatten()
    }

    fn apple_press_and_hold_enabled(&mut self) -> bool {
        self.0.apple_press_and_hold_enabled()
    }

    fn accepts_text_input(&mut self, window: &mut Window, cx: &mut App) -> bool {
        window.is_input_enabled() && self.0.accepts_text_input(window, cx)
    }

    fn prefers_ime_for_printable_keys(&mut self, window: &mut Window, cx: &mut App) -> bool {
        window.is_input_enabled() && self.0.prefers_ime_for_printable_keys(window, cx)
    }

    fn text_input_editable_range(&mut self, window: &mut Window, cx: &mut App) -> Option<Range<usize>> {
        if window.is_input_enabled() { self.0.text_input_editable_range(window, cx) } else { Some(0..0) }
    }

    fn text_input_configuration(&mut self, window: &mut Window, cx: &mut App) -> TextInputConfiguration {
        if window.is_input_enabled() { self.0.text_input_configuration(window, cx) } else { TextInputConfiguration::default() }
    }
}
