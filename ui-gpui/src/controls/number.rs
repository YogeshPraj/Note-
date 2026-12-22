//! The one number box used by Preferences and every dialog: Kit's stepper, which also steps with Up and Down.
use gpui::component::{
    Disableable,
    input::{InputState, NumberInput},
};
use gpui::{AnyElement, Entity, InteractiveElement, IntoElement, ParentElement, SharedString, Styled, TestSupportExt, div};

/// Kit's number input takes no element id, so the wrapper carries the control's own.
pub(crate) fn number_box(id: &SharedString, state: &Entity<InputState>, name: &str, disabled: bool) -> AnyElement {
    div()
        .id(id.clone())
        .test_support()
        .flex()
        .w_full()
        .child(NumberInput::new(state).accessibility_label(name.to_owned()).disabled(disabled))
        .into_any_element()
}
