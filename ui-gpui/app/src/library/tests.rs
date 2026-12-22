#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use super::*;
use gpui_kit::{TestAppContext, WindowHandle, base::Root, test::TestWindowExt};
use notepp_core::{error::Error, library::Progress};
use notepp_ui_gpui::{contract::theme::Theme, theme};
use std::{
    cell::RefCell,
    fs,
    path::Path,
    rc::Rc,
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
        self.0.join("Work").join("Nested").join("Café.MD")
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

type Events = Rc<RefCell<Vec<LibraryEvent>>>;

fn open(cx: &mut TestAppContext, root: Option<PathBuf>) -> (WindowHandle<Root>, Entity<LibraryView>, Events) {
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
    let view = view.unwrap();
    let events = Events::default();
    let received = events.clone();
    cx.update(|cx| cx.subscribe(&view, move |_, event, _| received.borrow_mut().push(event.clone())).detach());
    (handle, view, events)
}

fn ui<R>(cx: &mut TestAppContext, handle: WindowHandle<Root>, action: impl FnOnce(&mut Window, &mut App) -> R) -> R {
    cx.update_window(handle.into(), |_, window, cx| action(window, cx)).unwrap()
}

#[test]
fn service_worker_uses_exact_tags_and_native_paths() {
    let folder = Folder::new();
    let output = worker::run(Source::Scan(folder.0.clone()), &Filter::parse("Café ship #work #rust"), &Progress::default()).unwrap();
    assert_eq!(output.rows.len(), 2);
    assert!(output.rows.iter().any(|row| row.path == folder.note() && row.relative == Path::new("Work").join("Nested").join("Café.MD")));
    let output = worker::run(Source::Search(output.snapshot), &Filter::parse("#rust"), &Progress::default()).unwrap();
    assert_eq!(output.rows.len(), 2, "#rust must not match #rusty");
    fs::write(folder.0.join("bad.md"), [0xff]).unwrap();
    assert!(worker::run(Source::Scan(folder.0.clone()), &Filter::default(), &Progress::default()).is_err());
    let progress = Progress::default();
    progress.cancel.store(true, Ordering::Release);
    assert!(matches!(worker::run(Source::Scan(folder.0.clone()), &Filter::default(), &progress), Err(Error::Cancelled)));
}

#[gpui_kit::test]
fn one_search_box_filters_the_folder_tree_and_enter_opens_the_native_path(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, view, events) = open(cx, Some(folder.0.clone()));
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        assert_eq!(view.read(app).rows.len(), 3);
        view.update(app, |view, cx| view.command(ID_LIBRARY_SEARCH, window, cx));
        window.render_frame(app);
        window.input("Café ship #work #rust", app);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        assert_eq!(view.read(app).rows.len(), 2);
        view.update(app, |view, cx| view.panel.update(cx, |panel, cx| panel.focus(window, cx)));
        window.render_frame(app);
        // Work, then Nested, then its note: folders come first and show open.
        window.press("down", app);
        window.press("down", app);
        window.press("down", app);
    });
    assert!(events.borrow().is_empty(), "selection must not open a second editor");
    ui(cx, handle, |window, app| window.press("enter", app));
    cx.run_until_parked();
    assert!(matches!(events.borrow().as_slice(), [LibraryEvent::Open(path)] if path == &folder.note()));
}

#[gpui_kit::test]
fn refresh_failure_and_late_cancel_never_publish_old_or_partial_rows(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, view, events) = open(cx, Some(folder.0.clone()));
    cx.run_until_parked();
    fs::write(folder.0.join("broken.md"), [0xff]).unwrap();
    ui(cx, handle, |window, app| {
        view.update(app, |view, cx| {
            view.command(ID_LIBRARY_REFRESH, window, cx);
            assert!(view.rows.is_empty() && view.snapshot.is_none());
        });
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        view.update(app, |view, cx| {
            assert!(view.rows.is_empty() && view.snapshot.is_none());
            assert!(view.status.contains("broken.md"));
            let progress = view.jobs.begin();
            let output = worker::run(Source::Scan(folder.0.join("Work")), &Filter::default(), &progress).unwrap();
            view.command(ID_LIBRARY_CANCEL, window, cx);
            view.finish(&progress, Ok(output), window, cx);
            assert!(view.rows.is_empty());
            assert!(view.status.starts_with("Cancelled"));
            view.command(ID_LIBRARY_OPEN, window, cx);
        });
    });
    assert!(matches!(events.borrow().as_slice(), [LibraryEvent::Error(_)]));
}

#[gpui_kit::test]
fn the_empty_panel_offers_the_shared_folder_dialog_and_emits_the_unmodified_selection(cx: &mut TestAppContext) {
    let folder = Folder::new();
    let (handle, view, events) = open(cx, None);
    let offer = format!("personal-library-{ID_LIBRARY_FOLDER}-offer");
    ui(cx, handle, |window, app| {
        let keys = KeyMap::build(&[(ID_LIBRARY_FOLDER.to_string(), "Ctrl+Alt+Shift+PgDn".into())].into());
        assert_eq!(keys.problems(), []);
        view.update(app, |view, cx| view.set_keymap(&keys, cx));
        window.render_frame(app);
        assert_eq!(window.find(offer.clone()).label(), Some("Choose Folder... (Ctrl+Alt+Shift+PgDn)"));
        window.click(offer.clone(), app);
    });
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        Some(vec![folder.0.clone()])
    });
    cx.run_until_parked();
    assert_eq!(*events.borrow(), vec![LibraryEvent::RootSelected(folder.0.clone())]);
    ui(cx, handle, |_, app| assert_eq!(view.read(app).rows.len(), 3));
}
