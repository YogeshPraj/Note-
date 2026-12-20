#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
extern crate gpui_kit as gpui;
mod support;

use gpui_kit::{TestAppContext, test::TestWindowExt};
use notepp_ui_gpui::{
    GpuiButton, GpuiContext,
    contract::{
        control::{Action, Control, Input, InputEvent, List, ListEvent, TextValue, Toggle},
        error::UiError,
    },
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};
use support::{open, ui};

#[gpui_kit::test]
fn button_bridge_can_reenter_ports_and_unavailable_controls_do_not_activate(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let failures = Rc::new(RefCell::new(Vec::new()));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        let input = ports.input.clone();
        let errors = failures.clone();
        let callback =
            ports.window.callback(&context, move |(), cx| input.write_text(cx, "Applied"), Rc::new(move |error| errors.borrow_mut().push(error))).unwrap();
        ports.button.on_activate(&mut context, callback).unwrap();
        context.window.render_frame(context.app);
        context.window.click("apply", context.app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        assert_eq!(ports.input.read_text(&mut context).unwrap(), "Applied");
        ports.input.write_text(&mut context, "Unchanged").unwrap();
        ports.button.set_enabled(&mut context, false).unwrap();
        assert!(matches!(ports.button.focus(&mut context), Err(UiError::InvalidInput(_))));
        context.window.render_frame(context.app);
        assert_eq!(context.window.find("apply").disabled(), Some(true));
        context.window.click("apply", context.app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        assert_eq!(ports.input.read_text(&mut context).unwrap(), "Unchanged");
        ports.button.set_visible(&mut context, false).unwrap();
        context.window.render_frame(context.app);
        assert!(context.window.try_find("apply").is_none());
    });
    assert!(failures.borrow().is_empty());
}

#[gpui_kit::test]
fn native_input_and_checkbox_events_update_the_shared_ports(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let events = Rc::new(RefCell::new(Vec::new()));
    let activated = Rc::new(Cell::new(0));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        let received = events.clone();
        ports.input.on_input(&mut context, Rc::new(move |event| received.borrow_mut().push(event))).unwrap();
        ports.input.set_accessible_name(&mut context, "Library query").unwrap();
        let received = activated.clone();
        ports.toggle.on_activate(&mut context, Rc::new(move |()| received.set(received.get() + 1))).unwrap();
        context.window.render_frame(context.app);
        assert_eq!(context.window.find("query").label(), Some("Library query"));
        context.window.click("query", context.app);
        context.window.input("caf\u{e9}", context.app);
        context.window.press("enter", context.app);
        context.window.click("toggle", context.app);
    });
    cx.run_until_parked();
    assert!(events.borrow().contains(&InputEvent::Submitted("caf\u{e9}".into())));
    assert!(events.borrow().contains(&InputEvent::Changed("caf\u{e9}".into())));
    assert_eq!(activated.get(), 1);
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        assert!(ports.toggle.checked(&mut context).unwrap());
        ports.toggle.set_checked(&mut context, false).unwrap();
        context.window.render_frame(context.app);
        assert_eq!(context.window.find("toggle").checked(), Some(false));
    });
}

#[gpui_kit::test]
fn list_selection_is_not_activation_and_replacing_rows_clears_selection(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let events = Rc::new(RefCell::new(Vec::new()));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        ports.list.set_rows(&mut context, Rc::new(vec!["Release notes".into(), "Meeting notes".into()])).unwrap();
        let received = events.clone();
        ports.list.on_list_event(&mut context, Rc::new(move |event| received.borrow_mut().push(event))).unwrap();
        context.window.render_frame(context.app);
        context.window.click(("row", 0usize), context.app);
    });
    assert!(events.borrow().contains(&Ok(ListEvent::Selected(Some(0)))));
    assert!(!events.borrow().iter().any(|event| matches!(event, Ok(ListEvent::Activated(_)))));
    ui(cx, handle, |window, app| {
        window.press("enter", app);
    });
    assert!(events.borrow().contains(&Ok(ListEvent::Activated(0))));
    ui(cx, handle, |window, app| {
        window.double_click(("row", 1usize), app);
    });
    assert!(events.borrow().contains(&Ok(ListEvent::Activated(1))));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        assert_eq!(ports.list.selection(&mut context).unwrap(), Some(1));
        ports.list.set_rows(&mut context, Rc::new(Vec::new())).unwrap();
        assert_eq!(ports.list.selection(&mut context).unwrap(), None);
        ports.list.set_enabled(&mut context, false).unwrap();
    });
}

#[gpui_kit::test]
fn disabled_list_preserves_selection_without_accepting_pointer_or_keyboard_events(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let events = Rc::new(RefCell::new(Vec::new()));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        ports.list.set_rows(&mut context, Rc::new(vec!["First".into(), "Second".into()])).unwrap();
        let received = events.clone();
        ports.list.on_list_event(&mut context, Rc::new(move |event| received.borrow_mut().push(event))).unwrap();
        context.window.render_frame(context.app);
        context.window.click(("row", 0usize), context.app);
    });
    events.borrow_mut().clear();
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        ports.list.set_enabled(&mut context, false).unwrap();
        context.window.render_frame(context.app);
        assert_eq!(context.window.find(("row", 1usize)).disabled(), Some(true));
        context.window.click(("row", 1usize), context.app);
        context.window.press("down", context.app);
        context.window.press("enter", context.app);
        assert_eq!(ports.list.selection(&mut context).unwrap(), Some(0));
        assert!(ports.list.focus(&mut context).is_err());
    });
    assert!(events.borrow().is_empty());
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        ports.button.focus(&mut context).unwrap();
        let first = context.window.focused(context.app);
        ports.toggle.focus(&mut context).unwrap();
        context.window.press("tab", context.app);
        assert_eq!(context.window.focused(context.app), first);
        ports.list.set_enabled(&mut context, true).unwrap();
        ports.list.focus(&mut context).unwrap();
        context.window.render_frame(context.app);
        context.window.press("down", context.app);
        context.window.press("enter", context.app);
        assert_eq!(ports.list.selection(&mut context).unwrap(), Some(1));
    });
    assert!(events.borrow().contains(&Ok(ListEvent::Activated(1))));
}

#[gpui_kit::test]
fn programmatic_toggle_focus_delegates_to_kit_keyboard_behavior_and_disabling_blurs_it(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        ports.toggle.focus(&mut context).unwrap();
        context.window.render_frame(context.app);
    });
    ui(cx, handle, |window, app| window.press("space", app));
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        assert!(ports.toggle.checked(&mut context).unwrap());
        ports.toggle.set_enabled(&mut context, false).unwrap();
        context.window.press("space", context.app);
        assert!(ports.toggle.checked(&mut context).unwrap());
        assert!(context.window.focused(context.app).is_none());
    });
}

#[gpui_kit::test]
fn weak_and_cross_window_handles_report_detached(cx: &mut TestAppContext) {
    let (first, ports) = open(cx, Rc::new(Cell::new(true)));
    let (second, _) = open(cx, Rc::new(Cell::new(true)));
    ui(cx, second, |window, app| {
        let mut context = GpuiContext { window, app };
        assert!(!ports.button.attached(&mut context));
        assert_eq!(ports.input.write_text(&mut context, "wrong window"), Err(UiError::Detached));
    });
    let temporary = ui(cx, first, |window, app| {
        let mut context = GpuiContext { window, app };
        assert!(ports.button.attached(&mut context));
        let (view, temporary) = GpuiButton::new("temporary", "Temporary", &mut context);
        drop(view);
        temporary
    });
    ui(cx, first, |window, app| {
        let mut context = GpuiContext { window, app };
        assert_eq!(temporary.write_text(&mut context, "detached"), Err(UiError::Detached));
    });
}
