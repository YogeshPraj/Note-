use super::rows::Rows;
use crate::contract::error::{Result, UiError};
use crate::{
    GpuiContext,
    contract::control::{Callback, InputEvent, ListEvent},
};
use gpui::component::{
    input::{InputEvent as NativeInputEvent, InputState},
    list::{ListEvent as NativeListEvent, ListState},
};
use gpui::{AnyWindowHandle, App, AppContext, Context, Entity, FocusHandle, Focusable, SharedString, Subscription, WeakEntity, Window};
use std::fmt;

pub(super) enum Kind {
    Button,
    Input(Entity<InputState>),
    Toggle(bool),
    List(Entity<ListState<Rows>>),
}

/// A backend-owned view. Keep this entity in the parent; capability handles are weak.
pub struct ControlView {
    pub(super) id: SharedString,
    pub(super) label: SharedString,
    pub(super) name: SharedString,
    pub(super) enabled: bool,
    pub(super) visible: bool,
    pub(super) focus: FocusHandle,
    pub(super) kind: Kind,
    pub(super) actions: Vec<Callback<()>>,
    pub(super) inputs: Vec<Callback<InputEvent>>,
    pub(super) lists: Vec<Callback<Result<ListEvent>>>,
    _subscription: Option<Subscription>,
}

impl fmt::Debug for ControlView {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ControlView").field("id", &self.id).field("enabled", &self.enabled).field("visible", &self.visible).finish_non_exhaustive()
    }
}

#[derive(Debug, Clone)]
pub(super) struct Handle {
    owner: AnyWindowHandle,
    view: WeakEntity<ControlView>,
}

impl Handle {
    pub(super) fn mount(
        context: &mut GpuiContext<'_>,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        build: impl FnOnce(&mut Window, &mut Context<ControlView>) -> Kind,
    ) -> (Entity<ControlView>, Self) {
        let owner = context.window.window_handle();
        let view = context.app.new(|cx| {
            let kind = build(context.window, cx);
            let focus = match &kind {
                Kind::Input(state) => state.focus_handle(cx),
                Kind::List(state) => state.focus_handle(cx),
                _ => cx.focus_handle(),
            };
            let subscription = match &kind {
                Kind::Input(state) => Some(cx.subscribe(state, |view, input, event, cx| view.input_event(&input, event, cx))),
                Kind::List(state) => Some(cx.subscribe(state, |view, list, event, cx| view.list_event(&list, event, cx))),
                _ => None,
            };
            let label = label.into();
            ControlView {
                id: id.into(),
                name: label.clone(),
                label,
                enabled: true,
                visible: true,
                focus,
                kind,
                actions: Vec::new(),
                inputs: Vec::new(),
                lists: Vec::new(),
                _subscription: subscription,
            }
        });
        let handle = Self { owner, view: view.downgrade() };
        (view, handle)
    }

    pub(super) fn resolve(&self, context: &GpuiContext<'_>) -> Result<Entity<ControlView>> {
        if self.owner != context.window.window_handle() {
            return Err(UiError::Detached);
        }
        self.view.upgrade().ok_or(UiError::Detached)
    }

    pub(super) fn update<R>(
        &self,
        context: &mut GpuiContext<'_>,
        update: impl FnOnce(&mut ControlView, &mut Window, &mut Context<ControlView>) -> Result<R>,
    ) -> Result<R> {
        let view = self.resolve(context)?;
        view.update(context.app, |view, cx| {
            let result = update(view, context.window, cx);
            cx.notify();
            result
        })
    }
}

impl ControlView {
    pub(super) fn activate(&self, cx: &mut App) {
        if self.enabled && self.visible {
            for callback in &self.actions {
                let callback = callback.clone();
                App::defer(cx, move |_| callback(()));
            }
        }
    }

    fn input_event(&mut self, input: &Entity<InputState>, event: &NativeInputEvent, cx: &mut Context<Self>) {
        if !self.enabled || !self.visible {
            return;
        }
        let value = input.read(cx).value().to_string();
        let event = match event {
            NativeInputEvent::Change => InputEvent::Changed(value),
            NativeInputEvent::PressEnter { .. } => InputEvent::Submitted(value),
            NativeInputEvent::Focus | NativeInputEvent::Blur => return,
        };
        for callback in &self.inputs {
            let callback = callback.clone();
            let event = event.clone();
            App::defer(cx, move |_| callback(event));
        }
    }

    fn list_event(&mut self, list: &Entity<ListState<Rows>>, event: &NativeListEvent, cx: &mut Context<Self>) {
        if !self.enabled || !self.visible {
            return;
        }
        let event = match event {
            NativeListEvent::Select(index) => Self::row_event(index.section, index.row, list, cx, false),
            NativeListEvent::Confirm(index) => Self::row_event(index.section, index.row, list, cx, true),
            NativeListEvent::Cancel => Ok(ListEvent::Selected(None)),
        };
        for callback in &self.lists {
            let callback = callback.clone();
            let event = event.clone();
            App::defer(cx, move |_| callback(event));
        }
    }

    fn row_event(section: usize, row: usize, list: &Entity<ListState<Rows>>, cx: &App, activated: bool) -> Result<ListEvent> {
        if section != 0 || row >= list.read(cx).delegate().rows.len() {
            return Err(UiError::Backend { operation: "Reading a GPUI list event", detail: "The list reported a nonexistent row".into() });
        }
        Ok(if activated { ListEvent::Activated(row) } else { ListEvent::Selected(Some(row)) })
    }

    pub(super) fn text(&self, cx: &App) -> Result<String> {
        match &self.kind {
            Kind::Button => Ok(self.label.to_string()),
            Kind::Input(state) => Ok(state.read(cx).value().to_string()),
            _ => Err(UiError::Unsupported("This control has no text value")),
        }
    }

    pub(super) fn set_text(&mut self, value: &str, window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        match &self.kind {
            Kind::Button => self.label = value.to_owned().into(),
            Kind::Input(state) => state.update(cx, |state, cx| state.set_value(value.to_owned(), window, cx)),
            _ => return Err(UiError::Unsupported("This control has no text value")),
        }
        Ok(())
    }
}
