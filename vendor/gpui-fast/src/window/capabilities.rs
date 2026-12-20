//! Small, backend-independent window capabilities used by native adapters.
use super::*;

impl Window {
    /// Whether this window still accepts pointer, keyboard, IME and accessibility input.
    pub fn is_input_enabled(&self) -> bool {
        self.input_enabled
    }

    /// Reversibly gates client input without activating this window or the application.
    ///
    /// Native adapters should also apply their operating system's input/enablement
    /// policy. This does not disable window-manager-owned decorations or other
    /// processes' embedded native views.
    pub fn set_input_enabled(&mut self, enabled: bool, cx: &mut App) {
        if self.input_enabled == enabled {
            return;
        }
        if !enabled {
            self.suspended_focus = self.focused(cx);
            // The input entity may still be leased by the caller. End composition
            // after its lease is returned; the gate rejects intervening commits.
            self.defer(cx, |window, cx| {
                if let Some(mut handler) = window.platform_window.take_input_handler() {
                    handler.unmark_text_during_update(window, cx);
                    window.platform_window.set_input_handler(handler);
                }
            });
            self.blur(cx);
            self.captured_hitbox = None;
            if self.focused_text_input.take().is_some() {
                self.platform_window.text_input_state_changed(TextInputStateChange::FocusLost);
            }
            self.dismiss_virtual_keyboard();
        }
        self.input_enabled = enabled;
        self.a11y.input_enabled = enabled;
        if enabled && let Some(focus) = self.suspended_focus.take() {
            self.focus(&focus, cx);
        }
        self.refresh();
    }

    /// Overrides the accessibility root label independently of the native title.
    /// `None` restores the title-derived default; an empty label stays empty.
    pub fn set_window_accessible_name(&mut self, name: Option<SharedString>) {
        self.a11y.accessible_name = name;
        self.refresh();
    }

    /// Whether removal has been requested, including within the current UI update.
    pub fn is_removed(&self) -> bool {
        self.removed
    }
}

#[cfg(test)]
mod tests {
    use crate::window::a11y::{ROOT_NODE_ID, debug::FrameDebugInfo};
    use crate::{Context, IntoElement, Render, TestAppContext, Window, div};
    use std::{cell::Cell, rc::Rc};

    struct Screen;

    impl Render for Screen {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[gpui::test]
    fn disabled_window_rejects_stale_accessibility_actions(cx: &mut TestAppContext) {
        let handle = cx.add_window(|_, _| Screen);
        let calls = Rc::new(Cell::new(0));
        handle
            .update(cx, |_, window, cx| {
                let received = calls.clone();
                window.on_a11y_action(ROOT_NODE_ID, accesskit::Action::Click, move |_, _, _| received.set(received.get() + 1));
                let request = || accesskit::ActionRequest {
                    action: accesskit::Action::Click,
                    target_tree: accesskit::TreeId::ROOT,
                    target_node: ROOT_NODE_ID,
                    data: None,
                };
                window.set_input_enabled(false, cx);
                window.handle_a11y_action(request(), cx);
                assert_eq!(calls.get(), 0);
                window.set_input_enabled(true, cx);
                window.handle_a11y_action(request(), cx);
                assert_eq!(calls.get(), 1);
            })
            .unwrap();
    }

    #[gpui::test]
    fn disabled_tree_is_unavailable_without_changing_title_or_label(cx: &mut TestAppContext) {
        let handle = cx.add_window(|_, _| Screen);
        handle
            .update(cx, |_, window, cx| {
                window.set_window_title("Native title");
                window.set_window_accessible_name(Some("Separate label".into()));
                for enabled in [false, true] {
                    window.set_input_enabled(enabled, cx);
                    window.a11y.begin_frame();
                    let root = window.a11y.nodes.current_node_mut().unwrap();
                    assert_eq!(root.label(), Some("Separate label"));
                    root.add_action(accesskit::Action::Click);
                    let frame = FrameDebugInfo { viewport_size: window.viewport_size(), scale_factor: window.scale_factor() };
                    let update = window.a11y.end_frame(frame);
                    let (_, root) = update.nodes.iter().find(|(id, _)| *id == ROOT_NODE_ID).unwrap();
                    assert_eq!(root.is_disabled(), !enabled);
                    assert_eq!(root.supports_action(accesskit::Action::Click), enabled);
                }
                window.set_window_accessible_name(None);
                window.a11y.begin_frame();
                assert_eq!(window.a11y.nodes.current_node_mut().unwrap().label(), Some("Native title"));
            })
            .unwrap();
    }

    #[gpui::test]
    fn disabling_from_an_input_entity_update_defers_composition_cleanup(cx: &mut TestAppContext) {
        use crate::{AppContext as _, ElementInputHandler};
        let handle = cx.add_window(|_, _| Screen);
        handle
            .update(cx, |_, window, cx| {
                let input = cx.new(|_| Input);
                let handler = ElementInputHandler::new(crate::Bounds::default(), input.clone());
                let handler = crate::PlatformInputHandler::new(window.to_async(cx), Box::new(handler));
                window.platform_window.set_input_handler(handler);
                input.update(cx, |_, cx| window.set_input_enabled(false, cx));
            })
            .unwrap();
        cx.run_until_parked();
    }

    struct Input;

    impl crate::EntityInputHandler for Input {
        fn text_for_range(
            &mut self,
            _: std::ops::Range<usize>,
            _: &mut Option<std::ops::Range<usize>>,
            _: &mut Window,
            _: &mut Context<Self>,
        ) -> Option<String> {
            None
        }
        fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<crate::UTF16Selection> {
            None
        }
        fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<std::ops::Range<usize>> {
            None
        }
        fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}
        fn replace_text_in_range(&mut self, _: Option<std::ops::Range<usize>>, _: &str, _: &mut Window, _: &mut Context<Self>) {}
        fn replace_and_mark_text_in_range(
            &mut self,
            _: Option<std::ops::Range<usize>>,
            _: &str,
            _: Option<std::ops::Range<usize>>,
            _: &mut Window,
            _: &mut Context<Self>,
        ) {
        }
        fn bounds_for_range(
            &mut self,
            _: std::ops::Range<usize>,
            _: crate::Bounds<crate::Pixels>,
            _: &mut Window,
            _: &mut Context<Self>,
        ) -> Option<crate::Bounds<crate::Pixels>> {
            None
        }
        fn character_index_for_point(&mut self, _: crate::Point<crate::Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
            None
        }
    }
}
