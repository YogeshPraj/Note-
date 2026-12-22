//! Notepad++'s editing keys and mouse gestures the GPUI Kit editor lacks: Ctrl+wheel zoom, Ctrl+click for another
//! caret, Ctrl+Up/Down to scroll a line, Ctrl+Shift+Backspace/Delete, Alt+Home/End and Alt+Shift+Up/Down.
use super::Editor;
use gpui_kit::base::input::{AddCursorAbove, AddCursorBelow, DeleteToBeginningOfLine, DeleteToEndOfLine, MoveToEndOfLine, MoveToStartOfLine};
use gpui_kit::{Action, App, Context, DispatchPhase, KeyBinding, MouseButton, MouseDownEvent, ScrollEvent, Window};
use notepp_core::commands as c;
use std::ops::Range;

/// Scroll the editor one line without moving the caret: `true` scrolls down.
#[derive(Action, Clone, Debug, PartialEq)]
#[action(no_json)]
pub(crate) struct ScrollLine(pub(crate) bool);

/// The editor's own keys, bound once; the surface (`Input`) sits inside the editor's `NoteppEditor` context.
pub(crate) const CONTEXT: &str = "NoteppEditor > Input";

struct Bound;
impl gpui_kit::Global for Bound {}

pub(super) fn bind_once(cx: &mut App) {
    if cx.has_global::<Bound>() {
        return;
    }
    cx.set_global(Bound);
    let context = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("ctrl-up", ScrollLine(false), context),
        KeyBinding::new("ctrl-down", ScrollLine(true), context),
        KeyBinding::new("ctrl-shift-backspace", DeleteToBeginningOfLine, context),
        KeyBinding::new("ctrl-shift-delete", DeleteToEndOfLine, context),
        KeyBinding::new("alt-home", MoveToStartOfLine, context),
        KeyBinding::new("alt-end", MoveToEndOfLine, context),
        KeyBinding::new("shift-alt-up", AddCursorAbove, context),
        KeyBinding::new("shift-alt-down", AddCursorBelow, context),
    ]);
}

/// Wheel notches in one event. A mouse reports lines (notches times the system's lines per notch); a touchpad reports
/// pixels, taken here as three lines a notch.
fn notches(delta: gpui_kit::ScrollDelta, line_height: gpui_kit::Pixels) -> f32 {
    match delta {
        gpui_kit::ScrollDelta::Lines(lines) => lines.y / crate::platform::native::wheel_lines_per_notch(),
        other => f32::from(other.pixel_delta(line_height).y) / (3.0 * f32::from(line_height).max(1.0)),
    }
}

impl Editor {
    pub(super) fn scroll_line(&mut self, down: bool, cx: &mut Context<Self>) {
        self.bridge.state.update(cx, |state, cx| {
            let height = f64::from(f32::from(state.line_height().unwrap_or_default()));
            let y = f64::from(f32::from(state.scroll_offset().y)) + if down { -height } else { height };
            state.set_scroll_y_f64(y.min(0.0), cx);
        });
    }

    /// Ctrl+wheel over the editor zooms instead of scrolling, before the surface sees the wheel.
    pub(super) fn listen_for_zoom(bounds: gpui_kit::Bounds<gpui_kit::Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let editor = cx.entity().downgrade();
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Capture && event.modifiers.control && bounds.contains(&event.position) {
                cx.stop_propagation();
                let notches = notches(event.delta, window.line_height());
                let _ = editor.update(cx, |editor, cx| editor.wheel_zoom(notches, window, cx));
            }
        });
    }

    /// One zoom step per wheel notch, as Notepad++ does; a touchpad or a free-spinning wheel sends parts of a notch.
    fn wheel_zoom(&mut self, notches: f32, window: &mut Window, cx: &mut Context<Self>) {
        self.state.wheel += notches;
        while self.state.wheel.abs() >= 1.0 {
            let up = self.state.wheel > 0.0;
            self.state.wheel -= 1.0f32.copysign(self.state.wheel);
            self.command(if up { c::ID_ZOOMIN } else { c::ID_ZOOMOUT }, window, cx);
        }
    }

    /// Ctrl+click, before the surface moves the caret: remember the carets so the click adds one.
    pub(super) fn ctrl_click_starts(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let plain_ctrl = event.modifiers.control && !event.modifiers.alt && !event.modifiers.shift && !event.modifiers.platform;
        self.state.ctrl_click = (plain_ctrl && event.button == MouseButton::Left && event.click_count == 1).then(|| self.bridge.state.read(cx).selections());
    }

    /// After the surface placed the caret: put the earlier carets back beside it.
    pub(super) fn ctrl_click_ends(&mut self, cx: &mut Context<Self>) {
        let Some(earlier) = self.state.ctrl_click.take() else { return };
        self.bridge.state.update(cx, |state, cx| state.set_selections(with_earlier(state.selections(), earlier), cx));
        self.pull_selection(cx);
    }
}

/// The new caret stays the active one; an earlier caret on the same spot is not doubled.
fn with_earlier(now: Vec<(Range<usize>, bool)>, earlier: Vec<(Range<usize>, bool)>) -> Vec<(Range<usize>, bool)> {
    let mut all = now;
    for selection in earlier {
        if !all.iter().any(|(range, _)| *range == selection.0) {
            all.push(selection);
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::with_earlier;

    #[test]
    fn a_ctrl_click_keeps_earlier_carets_behind_the_new_one() {
        assert_eq!(with_earlier(vec![(9..9, false)], vec![(2..2, false), (5..7, true)]), vec![(9..9, false), (2..2, false), (5..7, true)]);
        assert_eq!(with_earlier(vec![(2..2, false)], vec![(2..2, false)]), vec![(2..2, false)]);
    }
}
