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

/// A headless test window has no native handle, so the system color and font pickers answer `Unsupported` there;
/// their dialogs themselves are native acceptance.
#[gpui_kit::test]
fn choice_acceptance_allows_a_reentrant_system_color_picker(cx: &mut TestAppContext) {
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
    assert!(matches!(answers.borrow().as_slice(), [Ok(Response::Choice(Some(0))), Err(UiError::Unsupported(_))]));
}

#[gpui_kit::test]
fn font_picker_rejects_a_non_positive_size_and_needs_a_native_window(cx: &mut TestAppContext) {
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Answers::default();
    for points in [0, 12] {
        ui(cx, handle, |window, app| {
            present(&GpuiDialogs::new(&ports.window), &mut GpuiContext { window, app }, Request::Font { face: "Missing".into(), points }, &answers);
        });
    }
    cx.run_until_parked();
    assert!(matches!(answers.borrow().as_slice(), [Err(UiError::InvalidInput(_)), Err(UiError::Unsupported(_))]));
}

#[gpui_kit::test]
fn open_uses_the_system_dialog_and_returns_its_files_or_none(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Answers::default();
    let mut chosen = request(&folder, "");
    chosen.multiple = true;
    ui(cx, handle, |window, app| present(&GpuiDialogs::new(&ports.window), &mut GpuiContext { window, app }, Request::Open(chosen), &answers));
    let files = vec![folder.0.join("a.md"), folder.0.join("b.md")];
    let picked = files.clone();
    cx.simulate_path_prompt_response(move |options| {
        assert!(options.files && options.multiple && !options.directories);
        Some(picked)
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| present(&GpuiDialogs::new(&ports.window), &mut GpuiContext { window, app }, Request::Open(request(&folder, "")), &answers));
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Ok(Response::Files(Some(files))), Ok(Response::Files(None))]);
}

#[gpui_kit::test]
fn save_uses_the_system_dialog_keeps_the_filter_and_adds_its_extension(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, ports) = open(cx, Rc::new(Cell::new(true)));
    let answers = Answers::default();
    ui(cx, handle, |window, app| {
        present(&GpuiDialogs::new(&ports.window), &mut GpuiContext { window, app }, Request::Save(request(&folder, "notes.md")), &answers);
    });
    let named = folder.0.join("notes");
    cx.simulate_new_path_selection(move |_| Some(named));
    cx.run_until_parked();
    assert_eq!(answers.borrow().as_slice(), [Ok(Response::Saved(Some(FileSelection { path: folder.0.join("notes.md"), filter: 1 })))]);
}
