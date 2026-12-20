#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, dead_code)]
extern crate gpui_kit as gpui;
mod support;

use gpui_kit::{TestAppContext, test::TestWindowExt};
use notepp_ui_gpui::{
    GpuiContext, GpuiDialogs,
    contract::{
        dialog::{Dialogs, FileFilter, FileRequest, FileSelection, Request, Response},
        error::{Result, UiError},
    },
};
use std::{
    cell::{Cell, RefCell},
    fs,
    path::PathBuf,
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};
use support::{open, ui};

type Answers = Rc<RefCell<Vec<Result<Response>>>>;

struct Folder(PathBuf);
impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!("notepp-picker-ui-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("Picker test cleanup failed: {error}");
        }
    }
}

fn request(folder: &Folder, name: &str) -> FileRequest {
    let mut request = FileRequest::new("Choose file", vec![FileFilter::new("All", &["*"]), FileFilter::new("Markdown", &["*.md"])]);
    request.directory = Some(folder.0.clone());
    request.name = name.into();
    request.filter = 1;
    request
}

fn present(dialogs: &GpuiDialogs, context: &mut GpuiContext<'_>, request: Request, answers: &Answers) {
    let answers = answers.clone();
    dialogs.present(context, request, Box::new(move |answer| answers.borrow_mut().push(answer)));
}

#[gpui_kit::test]
fn choice_acceptance_allows_reentrant_picker_and_color_round_trip_preserves_rgb(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Answers::default();
    ui(cx, handle, |window, app| {
        let dialogs = GpuiDialogs::new(&ports.window);
        let again = dialogs.clone();
        let answers = answers.clone();
        let callback_app = app.to_async();
        dialogs.present(
            &mut GpuiContext { window, app },
            Request::Choice { title: "Choose".into(), prompt: "Choose a format".into(), choices: vec!["Text".into(), "Markdown".into()] },
            Box::new(move |answer| {
                answers.borrow_mut().push(answer);
                callback_app.update(|cx| {
                    handle
                        .update(cx, |_, window, cx| {
                            present(&again, &mut GpuiContext { window, app: cx }, Request::Colour((12, 34, 56)), &answers);
                        })
                        .unwrap();
                });
            }),
        );
        window.render_frame(app);
        window.click("picker-ok", app);
    });
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Ok(Response::Choice(Some(0)))]);
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        window.click("picker-ok", app);
    });
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Ok(Response::Choice(Some(0))), Ok(Response::Colour(Some((12, 34, 56))))]);
}

#[gpui_kit::test]
fn filtered_open_supports_real_multiple_selection(cx: &mut TestAppContext) {
    let folder = Folder::new();
    for name in ["a.md", "b.md", "excluded.txt"] {
        fs::write(folder.0.join(name), "").unwrap();
    }
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Answers::default();
    let mut request = request(&folder, "");
    request.multiple = true;
    ui(cx, handle, |window, app| present(&GpuiDialogs::new(&ports.window), &mut GpuiContext { window, app }, Request::Open(request), &answers));
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        assert!(window.try_find(("file-row", 2usize)).is_none());
        window.click(("file-check", 0usize), app);
        window.click(("file-check", 1usize), app);
        window.click("picker-ok", app);
    });
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Ok(Response::Files(Some(vec![folder.0.join("a.md"), folder.0.join("b.md")])))]);
}

#[gpui_kit::test]
fn save_requires_overwrite_confirmation_and_keeps_selected_filter(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let path = folder.0.join("existing.md");
    fs::write(&path, "Preserved").unwrap();
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Answers::default();
    ui(cx, handle, |window, app| {
        present(&GpuiDialogs::new(&ports.window), &mut GpuiContext { window, app }, Request::Save(request(&folder, "existing.md")), &answers);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        window.click("picker-ok", app);
    });
    cx.run_until_parked();
    assert!(answers.borrow().is_empty());
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        assert_eq!(window.find("picker-replace").checked(), Some(false));
        window.click("picker-replace", app);
        window.click("picker-ok", app);
    });
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Ok(Response::Saved(Some(FileSelection { path: path.clone(), filter: 1 })))]);
    assert_eq!(fs::read_to_string(path).unwrap(), "Preserved");
}

#[gpui_kit::test]
fn missing_files_keep_picker_open_and_cancel_delivers_the_correct_response(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Answers::default();
    ui(cx, handle, |window, app| {
        present(&GpuiDialogs::new(&ports.window), &mut GpuiContext { window, app }, Request::Open(request(&folder, "missing.md")), &answers);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        window.click("picker-ok", app);
    });
    cx.run_until_parked();
    assert!(answers.borrow().is_empty());
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        window.within("gpui_component::dialog::footer::DialogFooter").click("close", app);
    });
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Ok(Response::Files(None))]);
}

#[gpui_kit::test]
fn custom_picker_owner_destruction_completes_once_and_invalid_font_is_reported(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Answers::default();
    ui(cx, handle, |window, app| {
        let mut context = GpuiContext { window, app };
        let dialogs = GpuiDialogs::new(&ports.window);
        present(&dialogs, &mut context, Request::Font { face: "Missing".into(), points: 0 }, &answers);
    });
    cx.run_until_parked();
    assert!(matches!(answers.borrow().as_slice(), [Err(UiError::InvalidInput(_))]));
    ui(cx, handle, |window, app| {
        present(&GpuiDialogs::new(&ports.window), &mut GpuiContext { window, app }, Request::Font { face: "Missing".into(), points: 12 }, &answers);
    });
    ui(cx, handle, |window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(answers.borrow().last(), Some(&Err(UiError::Detached)));
    assert_eq!(answers.borrow().len(), 2);
}

#[gpui_kit::test]
fn failed_folder_navigation_cannot_accept_a_stale_file_selection(cx: &mut TestAppContext) {
    let folder = Folder::new();
    fs::write(folder.0.join("a.md"), "Preserved").unwrap();
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Answers::default();
    ui(cx, handle, |window, app| {
        present(&GpuiDialogs::new(&ports.window), &mut GpuiContext { window, app }, Request::Open(request(&folder, "")), &answers);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        window.click(("file-row", 0usize), app);
        window.click("picker-path", app);
        window.press(if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" }, app);
        window.input(&folder.0.join("missing").to_string_lossy(), app);
        window.click("picker-go", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        window.click("picker-ok", app);
    });
    cx.run_until_parked();
    assert!(answers.borrow().is_empty());
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        window.within("gpui_component::dialog::footer::DialogFooter").click("close", app);
    });
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Ok(Response::Files(None))]);
}
