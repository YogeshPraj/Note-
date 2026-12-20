#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]
extern crate gpui_kit as gpui;
mod support;

use gpui_kit::{TestAppContext, test::TestWindowExt};
use notepp_ui_gpui::{
    GpuiContext, GpuiWindow,
    contract::{
        control::{Action, Control, TextValue},
        error::UiError,
        window::Window,
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use support::{open, ui};

#[gpui_kit::test]
fn headless_windows_never_pass_a_fake_handle_to_native_apis(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(false)));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        assert!(matches!(ports.window.state(&mut context), Err(UiError::Unsupported(_))));
        for value in [false, true] {
            ports.window.set_enabled(&mut context, value).unwrap();
            assert_eq!(context.window.is_input_enabled(), value);
            assert!(matches!(ports.window.set_visible(&mut context, value), Err(UiError::Unsupported(_))));
        }
        assert_eq!(ports.window.title(&mut context).unwrap(), "Adapter tests");
        ports.window.set_title(&mut context, "Changed — 文書").unwrap();
        assert_eq!(ports.window.title(&mut context).unwrap(), "Changed — 文書");
    });
}

#[gpui_kit::test]
fn malformed_names_do_not_change_title_or_replace_the_close_guard(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(false)));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        assert!(matches!(ports.window.set_title(&mut context, "bad\0title"), Err(UiError::InvalidInput(_))));
        assert!(matches!(ports.window.set_accessible_name(&mut context, "bad\0name"), Err(UiError::InvalidInput(_))));
        assert!(matches!(GpuiWindow::new("bad\0owner", &mut context, |_, _| true), Err(UiError::InvalidInput(_))));
        assert_eq!(ports.window.title(&mut context).unwrap(), "Adapter tests");
        ports.window.request_close(&mut context).unwrap();
        assert!(ports.window.attached(&mut context));
        let viewport = ports.window.viewport(&mut context).unwrap();
        assert!(viewport.width > 0 && viewport.height > 0 && viewport.scale > 0.0);
    });
}

#[gpui_kit::test]
fn mismatched_and_closed_owners_fail_before_validation_or_native_dispatch(cx: &mut TestAppContext) {
    let (first, ports) = open(cx, Rc::new(Cell::new(true)));
    let (second, _) = open(cx, Rc::new(Cell::new(true)));
    ui(cx, second, |window, app| {
        let mut context = GpuiContext { window, app };
        assert!(!ports.window.attached(&mut context));
        assert_eq!(ports.window.state(&mut context), Err(UiError::Detached));
        assert_eq!(ports.window.set_visible(&mut context, true), Err(UiError::Detached));
        assert_eq!(ports.window.set_enabled(&mut context, true), Err(UiError::Detached));
        assert_eq!(ports.window.set_accessible_name(&mut context, "bad\0name"), Err(UiError::Detached));
        assert_eq!(ports.window.set_title(&mut context, "bad\0title"), Err(UiError::Detached));
        assert_eq!(ports.window.focus(&mut context), Err(UiError::Detached));
        assert_eq!(ports.window.request_close(&mut context), Err(UiError::Detached));
    });
    ui(cx, first, |window, app| {
        let mut context = GpuiContext { window, app };
        ports.window.request_close(&mut context).unwrap();
        assert!(!ports.window.attached(&mut context));
        assert_eq!(ports.window.viewport(&mut context), Err(UiError::Detached));
    });
}

#[gpui_kit::test]
fn close_guard_reentry_is_not_recursion_or_a_forced_close(cx: &mut TestAppContext) {
    let (handle, _) = open(cx, Rc::new(Cell::new(false)));
    let saved = Rc::new(RefCell::new(None::<GpuiWindow>));
    let calls = Rc::new(Cell::new(0));
    ui(cx, handle, |window, app| {
        let captured = saved.clone();
        let counted = calls.clone();
        let mut context = GpuiContext { window, app };
        let owner = GpuiWindow::new("Reentrant guard", &mut context, move |window, app| {
            counted.set(counted.get() + 1);
            let owner = captured.borrow().clone().unwrap();
            owner.request_close(&mut GpuiContext { window, app }).unwrap();
            false
        })
        .unwrap();
        *saved.borrow_mut() = Some(owner.clone());
        owner.request_close(&mut context).unwrap();
        owner.request_close(&mut context).unwrap();
        assert_eq!(calls.get(), 2);
        assert!(owner.attached(&mut context));
    });
    let _ = saved.borrow_mut().take();
}

#[gpui_kit::test]
fn external_destruction_detaches_saved_callbacks_without_scheduling_native_work(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let failures = Rc::new(RefCell::new(Vec::new()));
    let callback = ui(cx, handle, |window, app| {
        let received = failures.clone();
        ports
            .window
            .callback(
                &GpuiContext { window, app },
                |(), _| panic!("Detached callback must not execute"),
                Rc::new(move |error| received.borrow_mut().push(error)),
            )
            .unwrap()
    });
    ui(cx, handle, |window, app| {
        window.remove_window();
        assert_eq!(ports.window.title(&mut GpuiContext { window, app }), Err(UiError::Detached));
    });
    cx.run_until_parked();
    callback(());
    assert_eq!(failures.borrow().as_slice(), [UiError::Detached]);
}

#[gpui_kit::test]
fn disablement_blocks_pointer_keyboard_and_focus_then_restores_the_prior_focus(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(false)));
    gpui_kit::VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    let activations = Rc::new(Cell::new(0));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        let received = activations.clone();
        ports.button.on_activate(&mut context, Rc::new(move |()| received.set(received.get() + 1))).unwrap();
        context.window.render_frame(context.app);
        ports.input.focus(&mut context).unwrap();
        context.window.render_frame(context.app);
        context.window.input("Before", context.app);
        let focused = context.window.focused(context.app);
        ports.window.set_enabled(&mut context, false).unwrap();
        assert!(context.window.focused(context.app).is_none());
        assert!(matches!(ports.window.focus(&mut context), Err(UiError::InvalidInput(_))));
        context.window.render_frame(context.app);
        assert!(!context.window.debug_a11y_tree_json().unwrap().contains("\"on_action\""));
        context.window.click("apply", context.app);
        context.window.press("enter", context.app);
        context.window.input("Ignored", context.app);
        assert_eq!(activations.get(), 0);
        assert_eq!(ports.input.read_text(&mut context).unwrap(), "Before");
        ports.window.set_enabled(&mut context, true).unwrap();
        context.window.render_frame(context.app);
        assert_eq!(context.window.focused(context.app), focused);
        context.window.input("After", context.app);
        assert_eq!(ports.input.read_text(&mut context).unwrap(), "BeforeAfter");
        assert!(context.window.debug_a11y_tree_json().unwrap().contains("\"on_action\""));
    });
}

#[gpui_kit::test]
fn accessible_root_name_is_not_the_native_title_and_survives_title_changes(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(false)));
    gpui_kit::VisualTestContext::from_window(handle.into(), cx).simulate_accessibility_activation();
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        ports.window.set_accessible_name(&mut context, "Library accessible window").unwrap();
        ports.window.set_title(&mut context, "Native title").unwrap();
        context.window.render_frame(context.app);
        assert_eq!(ports.window.title(&mut context).unwrap(), "Native title");
        assert!(context.window.debug_a11y_tree_json().unwrap().contains("Library accessible window"));
        ports.window.set_accessible_name(&mut context, "").unwrap();
        context.window.render_frame(context.app);
        assert!(!context.window.debug_a11y_tree_json().unwrap().contains("Library accessible window"));
    });
}

#[derive(Debug)]
struct InputProbe(Rc<Cell<usize>>);

impl gpui_kit::InputHandler for InputProbe {
    fn selected_text_range(&mut self, _: bool, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<gpui_kit::UTF16Selection> {
        None
    }
    fn marked_text_range(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<std::ops::Range<usize>> {
        None
    }
    fn text_for_range(
        &mut self,
        _: std::ops::Range<usize>,
        _: &mut Option<std::ops::Range<usize>>,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::App,
    ) -> Option<String> {
        None
    }
    fn replace_text_in_range(&mut self, _: Option<std::ops::Range<usize>>, _: &str, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        self.0.set(self.0.get() + 1);
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<std::ops::Range<usize>>,
        _: &str,
        _: Option<std::ops::Range<usize>>,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::App,
    ) {
        self.0.set(self.0.get() + 1);
    }
    fn unmark_text(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) {
        self.0.set(self.0.get() + 1);
    }
    fn bounds_for_range(&mut self, _: std::ops::Range<usize>, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<gpui_kit::Bounds<gpui_kit::Pixels>> {
        None
    }
    fn character_index_for_point(&mut self, _: gpui_kit::Point<gpui_kit::Pixels>, _: &mut gpui_kit::Window, _: &mut gpui_kit::App) -> Option<usize> {
        None
    }
}

#[gpui_kit::test]
fn a_stale_native_input_handler_cannot_commit_ime_or_paste_while_disabled(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(false)));
    let mutations = Rc::new(Cell::new(0));
    let mut handler = ui(cx, handle, |window, app| gpui_kit::PlatformInputHandler::new(window.to_async(app), Box::new(InputProbe(mutations.clone()))));
    handler.replace_text_in_range(None, "Before");
    assert_eq!(mutations.get(), 1);
    ui(cx, handle, |window, app| ports.window.set_enabled(&mut GpuiContext { window, app }, false).unwrap());
    handler.replace_text_in_range(None, "Late commit");
    handler.replace_and_mark_text_in_range(None, "Late composition", None);
    handler.paste(gpui_kit::ClipboardItem::new_string("Late paste".into()));
    handler.unmark_text();
    assert_eq!(mutations.get(), 1);
    ui(cx, handle, |window, app| ports.window.set_enabled(&mut GpuiContext { window, app }, true).unwrap());
    handler.replace_text_in_range(None, "After");
    assert_eq!(mutations.get(), 2);
}
