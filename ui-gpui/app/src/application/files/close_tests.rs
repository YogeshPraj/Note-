use super::{Application, CloseKind, Closing, SaveEnd};
use gpui_kit::{AppContext as _, TestAppContext, base::Root};
use std::collections::HashSet;

fn replace(app: &gpui_kit::Entity<Application>, text: &str, window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    let editor = app.read(cx).document().unwrap().editor.clone();
    editor.update(cx, |editor, cx| {
        editor.model.replace(0..editor.model.len(), text).unwrap();
        editor.changed(window, cx);
    });
}

#[gpui_kit::test]
fn a_save_committed_before_a_newer_edit_never_closes_the_dirty_tab(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let dir = std::env::temp_dir().join(format!("notepp-close-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut application = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Application::with_profile(Vec::new(), dir.clone(), window, cx));
        application = Some(view.clone());
        Root::new(view, window, cx)
    });
    let app = application.unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        let id = app.read(cx).document().unwrap().id;
        replace(&app, "saved text", window, cx);
        let revision = app.read(cx).document().unwrap().editor.read(cx).model.revision();
        replace(&app, "typed while the save was running", window, cx);
        app.update(cx, |app, cx| {
            app.closing = Some(Closing { kind: CloseKind::Tabs, remaining: [id].into(), discard: HashSet::new() });
            let end = app.adopt_saved(id, revision, dir.join("a.txt"), b"saved text".to_vec(), window, cx);
            assert!(matches!(end, SaveEnd::Committed { current: false, .. }));
            assert!(app.closing.is_none());
            assert!(app.document_index(id).is_some());
            assert!(app.document().unwrap().editor.read(cx).model.is_dirty());
        });
    })
    .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}
