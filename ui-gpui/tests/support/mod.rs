#![allow(clippy::expect_used)]
use gpui_kit::{App, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext, Window, WindowHandle, base::Root, div};
use notepp_ui_gpui::{ControlView, GpuiButton, GpuiContext, GpuiInput, GpuiList, GpuiToggle, GpuiWindow, contract::theme::Theme, theme};
use std::{cell::Cell, rc::Rc};

#[derive(Debug)]
struct Screen {
    controls: Vec<Entity<ControlView>>,
    list: Entity<ControlView>,
}

impl Render for Screen {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let spacing = Theme::default().spacing;
        div()
            .size_full()
            .flex()
            .flex_col()
            .p(theme::length(spacing.xl))
            .gap(theme::length(spacing.md))
            .children(self.controls.iter().cloned())
            .child(div().flex_1().min_h_0().child(self.list.clone()))
    }
}

#[derive(Debug)]
pub struct Ports {
    pub button: GpuiButton,
    pub input: GpuiInput,
    pub toggle: GpuiToggle,
    pub list: GpuiList,
    pub window: GpuiWindow,
}

pub fn open(cx: &mut TestAppContext, allow_close: Rc<Cell<bool>>) -> (WindowHandle<Root>, Ports) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::apply(&Theme::light(), cx).expect("valid shared theme");
    });
    let mut ports = None;
    let handle = cx.add_window(|window, cx| {
        let mut context = GpuiContext { window: &mut *window, app: cx };
        let owner = GpuiWindow::new("Adapter tests", &mut context, move |_, _| allow_close.get()).expect("window owner");
        let (button, button_port) = GpuiButton::new("apply", "Apply", &mut context);
        let (input, input_port) = GpuiInput::new("query", &mut context);
        let (toggle, toggle_port) = GpuiToggle::new("toggle", "Include folders", &mut context);
        let (list, list_port) = GpuiList::new("notes", &mut context);
        ports = Some(Ports { button: button_port, input: input_port, toggle: toggle_port, list: list_port, window: owner });
        let screen = context.app.new(|_| Screen { controls: vec![button, input, toggle], list });
        Root::new(screen, window, cx)
    });
    (handle, ports.expect("test window built"))
}

pub fn ui<R>(cx: &mut TestAppContext, handle: WindowHandle<Root>, update: impl FnOnce(&mut Window, &mut App) -> R) -> R {
    cx.update_window(handle.into(), |_, window, cx| update(window, cx)).expect("live test window")
}
