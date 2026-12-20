#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]
extern crate gpui_kit as gpui;
mod support;

use gpui_kit::{AppContext, TestAppContext};
use notepp_ui_gpui::{
    GpuiContext, GpuiDialogs,
    contract::{
        control::Control,
        dialog::{Buttons, Dialogs, FileRequest, Icon, Message, Reply, Request, Response},
        error::UiError,
        window::Window,
    },
};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
    rc::Rc,
};
use support::{open, ui};

fn message() -> Request {
    Request::Message(Message {
        title: "Keep changes?".into(),
        text: "Choose an action".into(),
        icon: Icon::Question,
        buttons: Buttons::YesNo { safe_no: true },
    })
}

#[gpui_kit::test]
fn close_guard_refuses_without_destroying_the_owner(cx: &mut TestAppContext) {
    let allowed = Rc::new(Cell::new(false));
    let (handle, ports) = open(cx, allowed.clone());
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        ports.window.request_close(&mut context).unwrap();
        assert!(ports.window.attached(&mut context));
        assert_eq!(ports.window.set_title(&mut context, "bad\0title"), Err(UiError::InvalidInput("Window titles cannot contain NUL")));
    });
    allowed.set(true);
    ui(cx, handle, |window, app| {
        ports.window.request_close(&mut GpuiContext { window, app }).unwrap();
    });
    cx.update(|cx| assert!(!cx.windows().contains(&handle.into())));
}

#[gpui_kit::test]
fn message_and_folder_prompts_complete_once_and_block_reentry(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Rc::new(RefCell::new(Vec::new()));
    let dialogs = GpuiDialogs::new(&ports.window);
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        let received = answers.clone();
        dialogs.present(&mut context, message(), Box::new(move |answer| received.borrow_mut().push(answer)));
        let received = answers.clone();
        dialogs.present(&mut context, message(), Box::new(move |answer| received.borrow_mut().push(answer)));
        ports.window.request_close(&mut context).unwrap();
        assert!(ports.window.attached(&mut context));
    });
    assert!(cx.has_pending_prompt());
    assert!(matches!(answers.borrow().as_slice(), [Err(UiError::InvalidInput(_))]));
    cx.simulate_prompt_answer("No");
    cx.run_until_parked();
    assert_eq!(answers.borrow().last(), Some(&Ok(Response::Message(Reply::No))));
    ui(cx, handle, |window, app| {
        let received = answers.clone();
        dialogs.present(
            &mut GpuiContext { window, app },
            Request::Folder { title: "Library".into() },
            Box::new(move |answer| received.borrow_mut().push(answer)),
        );
    });
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        None
    });
    cx.run_until_parked();
    assert_eq!(answers.borrow().last(), Some(&Ok(Response::Folder(None))));
    assert_eq!(answers.borrow().len(), 3);
}

#[gpui_kit::test]
fn folder_selection_and_invalid_filters_are_not_silent_fallbacks(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Rc::new(RefCell::new(Vec::new()));
    let dialogs = GpuiDialogs::new(&ports.window);
    ui(cx, handle, |window, app| {
        let received = answers.clone();
        dialogs.present(
            &mut GpuiContext { window, app },
            Request::Folder { title: "Library".into() },
            Box::new(move |answer| received.borrow_mut().push(answer)),
        );
    });
    let folder = PathBuf::from(r"C:\Library");
    cx.simulate_path_prompt_response(|_| Some(vec![folder.clone()]));
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Ok(Response::Folder(Some(folder)))]);
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        let received = answers.clone();
        dialogs.present(&mut context, Request::Save(FileRequest::new("Save", Vec::new())), Box::new(move |answer| received.borrow_mut().push(answer)));
    });
    cx.run_until_parked();
    assert!(matches!(answers.borrow().as_slice(), [Ok(_), Err(UiError::InvalidInput(_))]));
}

#[gpui_kit::test]
fn destroying_a_prompt_owner_completes_detached_even_if_a_reply_arrives_late(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Rc::new(RefCell::new(Vec::new()));
    ui(cx, handle, |window, app| {
        let received = answers.clone();
        GpuiDialogs::new(&ports.window).present(&mut GpuiContext { window, app }, message(), Box::new(move |answer| received.borrow_mut().push(answer)));
    });
    ui(cx, handle, |window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Err(UiError::Detached)]);
    cx.simulate_prompt_answer("No");
    cx.run_until_parked();
    assert_eq!(answers.borrow().len(), 1);
}

#[gpui_kit::test]
fn a_second_window_cannot_replace_the_application_path_picker(cx: &mut TestAppContext) {
    let (first, ports) = open(cx, Rc::new(Cell::new(true)));
    let (second, other) = open(cx, Rc::new(Cell::new(true)));
    let answers = Rc::new(RefCell::new(Vec::new()));
    ui(cx, first, |window, app| {
        let received = answers.clone();
        GpuiDialogs::new(&ports.window).present(
            &mut GpuiContext { window, app },
            Request::Folder { title: "Library".into() },
            Box::new(move |answer| received.borrow_mut().push(answer)),
        );
    });
    ui(cx, second, |window, app| {
        let received = answers.clone();
        GpuiDialogs::new(&other.window).present(&mut GpuiContext { window, app }, message(), Box::new(move |answer| received.borrow_mut().push(answer)));
    });
    assert!(matches!(answers.borrow().as_slice(), [Err(UiError::InvalidInput(_))]));
    assert!(!cx.has_pending_prompt());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!(answers.borrow().last(), Some(&Ok(Response::Folder(None))));
}

#[gpui_kit::test]
fn stable_engine_guard_restores_an_entity_lease_during_unwinding(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let entity = cx.new(|_| 0u32);
        let unwound = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut lease = AppContext::as_mut(cx, &entity);
            *lease = 1;
            panic!("Injected unwind while a GPUI entity is leased");
        }));
        assert!(unwound.is_err());
        {
            let mut lease = AppContext::as_mut(cx, &entity);
            assert_eq!(*lease, 1);
            *lease = 2;
        }
        assert_eq!(*entity.read(cx), 2);
    });
}
