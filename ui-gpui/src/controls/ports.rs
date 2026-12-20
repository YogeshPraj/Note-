use super::{
    rows::Rows,
    view::{ControlView, Handle, Kind},
};
use crate::{
    GpuiContext,
    contract::{
        control::{Action, Callback, Control, Input, InputEvent, List, ListEvent, TextValue, Toggle},
        error::{Result, UiError},
    },
};
use gpui::component::{input::InputState, list::ListState};
use gpui::{AppContext, Entity, SharedString};
use std::rc::Rc;

macro_rules! port {
    ($name:ident) => {
        #[derive(Debug, Clone)]
        pub struct $name(Handle);

        impl Control<GpuiContext<'_>> for $name {
            fn attached(&self, context: &mut GpuiContext<'_>) -> bool {
                self.0.resolve(context).is_ok()
            }
            fn set_enabled(&self, context: &mut GpuiContext<'_>, enabled: bool) -> Result<()> {
                self.0.update(context, |view, window, cx| {
                    view.enabled = enabled;
                    if !enabled && view.focus.contains_focused(window, cx) {
                        window.blur(cx);
                    }
                    Ok(())
                })
            }
            fn set_visible(&self, context: &mut GpuiContext<'_>, visible: bool) -> Result<()> {
                self.0.update(context, |view, window, cx| {
                    view.visible = visible;
                    if !visible && view.focus.contains_focused(window, cx) {
                        window.blur(cx);
                    }
                    Ok(())
                })
            }
            fn focus(&self, context: &mut GpuiContext<'_>) -> Result<()> {
                self.0.update(context, |view, window, cx| {
                    if !view.enabled || !view.visible {
                        return Err(UiError::InvalidInput("Cannot focus an unavailable control"));
                    }
                    view.focus.focus(window, cx);
                    if matches!(view.kind, Kind::Toggle(_)) {
                        window.focus_next(cx);
                    }
                    Ok(())
                })
            }
            fn set_accessible_name(&self, context: &mut GpuiContext<'_>, name: &str) -> Result<()> {
                self.0.update(context, |view, _, _| {
                    view.name = name.to_owned().into();
                    Ok(())
                })
            }
        }
    };
}
port!(GpuiButton);
port!(GpuiInput);
port!(GpuiToggle);
port!(GpuiList);

impl GpuiButton {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, context: &mut GpuiContext<'_>) -> (Entity<ControlView>, Self) {
        let (view, handle) = Handle::mount(context, id, label, |_, _| Kind::Button);
        (view, Self(handle))
    }
}
impl GpuiInput {
    pub fn new(id: impl Into<SharedString>, context: &mut GpuiContext<'_>) -> (Entity<ControlView>, Self) {
        let (view, handle) = Handle::mount(context, id, "", |window, cx| Kind::Input(cx.new(|cx| InputState::new(window, cx))));
        (view, Self(handle))
    }
}
impl GpuiToggle {
    pub fn new(id: impl Into<SharedString>, label: impl Into<SharedString>, context: &mut GpuiContext<'_>) -> (Entity<ControlView>, Self) {
        let (view, handle) = Handle::mount(context, id, label, |_, _| Kind::Toggle(false));
        (view, Self(handle))
    }
}
impl GpuiList {
    pub fn new(id: impl Into<SharedString>, context: &mut GpuiContext<'_>) -> (Entity<ControlView>, Self) {
        let (view, handle) =
            Handle::mount(context, id, "", |window, cx| Kind::List(cx.new(|cx| ListState::new(Rows::default(), window, cx).searchable(false))));
        (view, Self(handle))
    }
}

macro_rules! text_port {
    ($name:ident) => {
        impl TextValue<GpuiContext<'_>> for $name {
            fn read_text(&self, context: &mut GpuiContext<'_>) -> Result<String> {
                let view = self.0.resolve(context)?;
                view.read(context.app).text(context.app)
            }
            fn write_text(&self, context: &mut GpuiContext<'_>, value: &str) -> Result<()> {
                self.0.update(context, |view, window, cx| view.set_text(value, window, cx))
            }
        }
    };
}
text_port!(GpuiButton);
text_port!(GpuiInput);

macro_rules! action_port {
    ($name:ident) => {
        impl Action<GpuiContext<'_>> for $name {
            fn on_activate(&self, context: &mut GpuiContext<'_>, callback: Callback<()>) -> Result<()> {
                self.0.update(context, |view, _, _| {
                    view.actions.push(callback);
                    Ok(())
                })
            }
        }
    };
}
action_port!(GpuiButton);
action_port!(GpuiToggle);

impl Input<GpuiContext<'_>> for GpuiInput {
    fn on_input(&self, context: &mut GpuiContext<'_>, callback: Callback<InputEvent>) -> Result<()> {
        self.0.update(context, |view, _, _| {
            view.inputs.push(callback);
            Ok(())
        })
    }
}
impl Toggle<GpuiContext<'_>> for GpuiToggle {
    fn checked(&self, context: &mut GpuiContext<'_>) -> Result<bool> {
        let view = self.0.resolve(context)?;
        match view.read(context.app).kind {
            Kind::Toggle(checked) => Ok(checked),
            _ => Err(UiError::Unsupported("This control is not a toggle")),
        }
    }
    fn set_checked(&self, context: &mut GpuiContext<'_>, checked: bool) -> Result<()> {
        self.0.update(context, |view, _, _| {
            view.kind = Kind::Toggle(checked);
            Ok(())
        })
    }
}
impl List<GpuiContext<'_>> for GpuiList {
    fn set_rows(&self, context: &mut GpuiContext<'_>, rows: Rc<Vec<String>>) -> Result<()> {
        self.0.update(context, |view, window, cx| {
            let Kind::List(list) = &view.kind else {
                return Err(UiError::Unsupported("This control is not a list"));
            };
            list.update(cx, |list, cx| {
                list.delegate_mut().rows = rows;
                list.set_selected_index(None, window, cx);
                cx.notify();
            });
            Ok(())
        })
    }
    fn selection(&self, context: &mut GpuiContext<'_>) -> Result<Option<usize>> {
        let view = self.0.resolve(context)?;
        let Kind::List(list) = &view.read(context.app).kind else {
            return Err(UiError::Unsupported("This control is not a list"));
        };
        Ok(list.read(context.app).selected_index().map(|index| index.row))
    }
    fn on_list_event(&self, context: &mut GpuiContext<'_>, callback: Callback<Result<ListEvent>>) -> Result<()> {
        self.0.update(context, |view, _, _| {
            view.lists.push(callback);
            Ok(())
        })
    }
}
