#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::*;
use gpui_kit::{TestAppContext, WindowHandle, base::Root, test::TestWindowExt};
use notepp_core::{error::Error, library::Progress};
use notepp_ui_gpui::{contract::theme::Theme, theme};
use std::{
    cell::RefCell,
    fs,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::current_dir().unwrap().join(format!(".library-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        fs::create_dir_all(path.join("Work").join("Nested")).unwrap();
        fs::create_dir(path.join("Workshop")).unwrap();
        fs::write(path.join("Work").join("Nested").join("Café.MD"), "# Café release\nship today #work #rust").unwrap();
        fs::write(path.join("Workshop").join("other.md"), "# Café second\nship tomorrow #work #rust").unwrap();
        fs::write(path.join("root.md"), "# Root\nship #rusty").unwrap();
        Self(path)
    }

    fn note(&self) -> PathBuf {
        fs::canonicalize(&self.0).unwrap().join("Work").join("Nested").join("Café.MD")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn open(cx: &mut TestAppContext, root: Option<PathBuf>) -> (WindowHandle<Root>, Entity<LibraryView>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::apply(&Theme::light(), cx).unwrap();
    });
    let mut view = None;
    let handle = cx.add_window(|window, cx| {
        let owner = GpuiWindow::new("Library test", &mut GpuiContext { window, app: cx }, |_, _| true).unwrap();
        let library = LibraryView::mount(root, owner, window, cx).unwrap();
        view = Some(library.clone());
        Root::new(library, window, cx)
    });
    (handle, view.unwrap())
}

fn ui<R>(cx: &mut TestAppContext, handle: WindowHandle<Root>, action: impl FnOnce(&mut Window, &mut App) -> R) -> R {
    cx.update_window(handle.into(), |_, window, cx| action(window, cx)).unwrap()
}

#[test]
fn service_worker_uses_exact_tags_descendant_components_and_native_paths() {
    let folder = Folder::new();
    let filter = Filter { text: "Café ship".into(), tags: vec!["#work".into(), "#rust".into()], folder: Some(PathBuf::from("Work")) };
    let output = worker::run(Source::Scan(folder.0.clone()), &filter, &Progress::default()).unwrap();
    assert_eq!(output.rows.len(), 1);
    assert_eq!(output.rows[0].path, folder.note());
    assert!(output.snapshot.folders().contains(&PathBuf::from("Work").join("Nested")));
    let exact = Filter { tags: vec!["rust".into()], ..Filter::default() };
    let output = worker::run(Source::Search(output.snapshot), &exact, &Progress::default()).unwrap();
    assert_eq!(output.rows.len(), 2);
    fs::write(folder.0.join("bad.md"), [0xff]).unwrap();
    assert!(worker::run(Source::Scan(folder.0.clone()), &Filter::default(), &Progress::default()).is_err());
    let progress = Progress::default();
    progress.cancel.store(true, Ordering::Release);
    assert!(matches!(worker::run(Source::Scan(folder.0.clone()), &Filter::default(), &progress), Err(Error::Cancelled)));
}

#[gpui_kit::test]
fn kit_inputs_submit_all_words_and_exact_tags_and_note_enter_emits_native_path(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, view) = open(cx, Some(folder.0.clone()));
    let events = Rc::new(RefCell::new(Vec::new()));
    let received = events.clone();
    let _subscription = cx.update(|cx| cx.subscribe(&view, move |_, event, _| received.borrow_mut().push(event.clone())));
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        view.update(app, |view, cx| {
            assert_eq!(view.rows.len(), 3);
            view.controls.query.focus(&mut GpuiContext { window, app: cx }).unwrap();
        });
        window.render_frame(app);
        window.input("Café ship", app);
        window.click("library-tags", app);
        window.input("#work #rust", app);
        window.press("enter", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        view.update(app, |view, cx| {
            assert_eq!(view.rows.len(), 2);
            view.controls.notes.focus(&mut GpuiContext { window, app: cx }).unwrap();
        });
        window.render_frame(app);
        window.press("down", app);
    });
    cx.run_until_parked();
    assert!(events.borrow().is_empty(), "selection must not open a second editor");
    ui(cx, handle, |window, app| window.press("enter", app));
    cx.run_until_parked();
    assert!(matches!(events.borrow().as_slice(), [LibraryEvent::Open(path)] if path == &folder.note()));
}

#[gpui_kit::test]
fn refresh_failure_and_late_cancel_never_publish_old_or_partial_rows(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, view) = open(cx, Some(folder.0.clone()));
    cx.run_until_parked();
    fs::write(folder.0.join("broken.md"), [0xff]).unwrap();
    ui(cx, handle, |window, app| {
        view.update(app, |view, cx| {
            view.command(ID_LIBRARY_REFRESH, window, cx);
            assert!(view.rows.is_empty());
            assert!(view.snapshot.is_none());
        });
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        view.update(app, |view, cx| {
            assert!(view.rows.is_empty());
            assert!(view.snapshot.is_none());
            assert!(view.status.contains("broken.md"));
            let progress = view.jobs.begin();
            let output = worker::run(Source::Scan(folder.0.join("Work")), &Filter::default(), &progress).unwrap();
            view.command(ID_LIBRARY_CANCEL, window, cx);
            view.finish(&progress, Ok(output), window, cx);
            assert!(view.rows.is_empty());
            assert!(view.status.starts_with("Cancelled"));
        });
        window.render_frame(app);
        assert_eq!(window.find(format!("library-command-{ID_LIBRARY_OPEN}")).disabled(), Some(true));
    });
}

#[gpui_kit::test]
fn kit_folder_selection_includes_descendants_and_all_folders_restores_root(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, view) = open(cx, Some(folder.0.clone()));
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        view.update(app, |view, cx| view.controls.folders.focus(&mut GpuiContext { window, app: cx }).unwrap());
        window.render_frame(app);
        window.press("down", app);
        window.press("down", app);
        window.press("enter", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        view.update(app, |view, cx| {
            assert_eq!(view.folder.as_deref(), Some(Path::new("Work")));
            assert_eq!(view.rows.len(), 1);
            view.controls.folders.focus(&mut GpuiContext { window, app: cx }).unwrap();
        });
        window.render_frame(app);
        window.press("up", app);
        window.press("enter", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |_, app| {
        view.update(app, |view, _| {
            assert!(view.folder.is_none());
            assert_eq!(view.rows.len(), 3);
        });
    });
}

#[gpui_kit::test]
fn kit_choose_folder_uses_shared_dialog_and_emits_the_unmodified_selection(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, view) = open(cx, None);
    let events = Rc::new(RefCell::new(Vec::new()));
    let received = events.clone();
    let _subscription = cx.update(|cx| cx.subscribe(&view, move |_, event, _| received.borrow_mut().push(event.clone())));
    ui(cx, handle, |window, app| {
        let keys = KeyMap::build(&[(ID_LIBRARY_FOLDER.to_string(), "Ctrl+Alt+Shift+PgDn".into())].into());
        assert_eq!(keys.problems(), []);
        view.update(app, |view, cx| view.set_keymap(&keys, window, cx).unwrap());
        window.render_frame(app);
        assert_eq!(window.find(format!("library-command-{ID_LIBRARY_FOLDER}")).label(), Some("Choose Folder... (Ctrl+Alt+Shift+PgDn)"));
        window.click(format!("library-command-{ID_LIBRARY_FOLDER}"), app);
    });
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        Some(vec![folder.0.clone()])
    });
    cx.run_until_parked();
    assert_eq!(*events.borrow(), vec![LibraryEvent::RootSelected(folder.0.clone())]);
    ui(cx, handle, |_, app| view.update(app, |view, _| assert_eq!(view.rows.len(), 3)));
}

#[gpui_kit::test]
fn library_gives_notes_more_space_and_stacks_folders_and_filters_when_narrow(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    let folder = Folder::new();
    let (handle, view) = open(cx, Some(folder.0.clone()));
    cx.run_until_parked();
    for (width, stacked) in [(1024., false), (640., false), (480., true), (320., true)] {
        cx.simulate_window_resize(handle.into(), size(px(width), px(700.)));
        ui(cx, handle, |window, app| {
            window.render_frame(app);
            let bounds = window.find("personal-library").bounds();
            let folders = window.find("library-folder-pane").bounds();
            let notes = window.find("library-note-pane").bounds();
            let query = window.find("library-query").bounds();
            let tags = window.find("library-tags").bounds();
            if stacked {
                assert_eq!(folders.origin.x, notes.origin.x);
                assert!(notes.origin.y >= folders.bottom() && notes.size.height > folders.size.height, "{folders:?} {notes:?}");
                assert!(tags.origin.y >= query.bottom());
            } else {
                assert_eq!(folders.origin.y, notes.origin.y);
                assert!(notes.origin.x >= folders.right() && notes.size.width > folders.size.width, "{folders:?} {notes:?}");
                assert_eq!(tags.origin.y, query.origin.y);
            }
            for child in [folders, notes, query, tags] {
                assert!(child.origin.x >= bounds.origin.x && child.right() <= bounds.right(), "{child:?} {bounds:?}");
                assert!(child.size.width > px(0.) && child.size.height > px(0.), "{child:?}");
                assert!(child.bottom() <= bounds.bottom(), "{child:?} {bounds:?}");
            }
            assert_eq!(view.read(app).rows.len(), 3);
        });
    }
}
