use super::{Profile, open, ui};
use crate::preview::Binding;
use gpui_kit::TestAppContext;

#[gpui_kit::test]
fn preview_buttons_maximize_ignore_local_links_and_check_pictures(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| {
            app.preview.enabled = true;
            let doc = app.document().unwrap();
            let binding = Binding { document: doc.id, revision: doc.editor.read(cx).model.revision() };
            app.preview_message(binding, "max", window, cx);
            assert!(app.preview.maximized);
            app.preview_message(binding, "max", window, cx);
            assert!(!app.preview.maximized, "the same button puts the editor back");
            app.message.clear();
            // Only web and mail links leave the program; a file link from a document is ignored, not run.
            app.preview_message(binding, "open:file:///C:/Windows/System32/calc.exe", window, cx);
            assert!(app.message.is_empty(), "{}", app.message);
            app.preview_message(binding, "copy-image:2:1:AAAA", window, cx);
            assert!(app.message.contains("cannot be read"), "{}", app.message);
            app.preview_message(binding, "max", window, cx);
            app.disable_preview(cx);
            assert!(!app.preview.maximized, "closing the preview restores the editor");
        });
    });
}
