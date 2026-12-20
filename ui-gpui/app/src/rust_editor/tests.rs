//! Editor behaviour inside a real GPUI window: completion popup, read-only limits, and the editing surface and model
//! staying equal (`bridge.rs`).
use super::Editor;
use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowHandle, base::Root};
use notepp_core::{commands as c, settings::Settings};

fn open(cx: &mut TestAppContext, text: &str) -> (WindowHandle<Root>, Entity<Editor>) {
    cx.update(gpui_kit::init);
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Editor::new(text, &Settings::default(), window, cx));
        editor = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.run_until_parked();
    (handle, editor.expect("the window builder ran"))
}

#[gpui_kit::test]
fn completion_popup_is_visible_until_escape_and_closes_on_edit(cx: &mut TestAppContext) {
    let (window, editor) = open(cx, "alpha alps al");
    cx.update_window(window.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            let end = editor.model.len();
            editor.model.select(end..end).unwrap();
            editor.command(c::ID_AC_WORD, window, cx);
            assert_eq!(editor.model.text(), "alpha alps alp");
            assert!(editor.completion_visible());
            assert!(editor.popup_key("down", window, cx));
            assert!(editor.popup_key("enter", window, cx));
            let text = editor.model.text();
            assert!(text == "alpha alps alpha" || text == "alpha alps alps", "{text}");
            assert!(!editor.completion_visible());
            editor.command(c::ID_AC_WORD, window, cx);
            editor.popup_key("escape", window, cx);
            assert!(!editor.completion_visible());
        });
    })
    .unwrap();
}

#[gpui_kit::test]
fn read_only_documents_reject_completion_without_changing_text_or_history(cx: &mut TestAppContext) {
    let (window, editor) = open(cx, "alpha alps al");
    cx.update_window(window.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| {
            let end = editor.model.len();
            editor.model.select(end..end).unwrap();
            editor.model.set_read_only(true);
            let revision = editor.model.revision();
            editor.command(c::ID_AC_WORD, window, cx);
            assert_eq!(editor.model.text(), "alpha alps al");
            assert_eq!(editor.model.revision(), revision);
            assert!(!editor.completion_visible());
            assert!(!editor.command_enabled(c::ID_L_DUP));
        });
    })
    .unwrap();
}

/// Type `text` over `range` on the surface, as the keyboard would, and let its change event arrive.
fn type_on_surface(cx: &mut TestAppContext, window: WindowHandle<Root>, editor: &Entity<Editor>, range: std::ops::Range<usize>, text: &str) {
    cx.update_window(window.into(), |_, window, cx| {
        let state = editor.read(cx).bridge.state.clone();
        state.update(cx, |state, cx| {
            state.set_selected_range(range, cx);
            state.replace(text.to_owned(), window, cx);
        });
    })
    .unwrap();
    cx.run_until_parked();
}

fn surface_text(cx: &mut TestAppContext, editor: &Entity<Editor>) -> String {
    cx.update(|cx| editor.read(cx).bridge.state.read(cx).text().to_string())
}

#[gpui_kit::test]
fn typing_reaches_the_model_with_the_documents_line_breaks(cx: &mut TestAppContext) {
    let (window, editor) = open(cx, "a\r\nb");
    type_on_surface(cx, window, &editor, 1..1, "x\ny");
    assert_eq!(cx.update(|cx| editor.read(cx).model.text()), "ax\r\ny\r\nb", "a typed break is the document's CRLF");
    assert_eq!(surface_text(cx, &editor), "ax\r\ny\r\nb", "the surface takes the model's text back");
    cx.update_window(window.into(), |_, window, cx| editor.update(cx, |editor, cx| editor.command(c::ID_UNDO, window, cx))).unwrap();
    cx.run_until_parked();
    assert_eq!(surface_text(cx, &editor), "a\r\nb", "the model's Undo shows on the surface");
}

#[gpui_kit::test]
fn overtype_replaces_the_next_character_but_not_the_line_break(cx: &mut TestAppContext) {
    let (window, editor) = open(cx, "ab\ncd");
    cx.update(|cx| editor.update(cx, |editor, _| editor.model.set_overtype(true)));
    type_on_surface(cx, window, &editor, 0..0, "X");
    type_on_surface(cx, window, &editor, 2..2, "Y");
    type_on_surface(cx, window, &editor, 4..4, "Z");
    assert_eq!(cx.update(|cx| editor.read(cx).model.text()), "XbY\nZd");
    assert_eq!(surface_text(cx, &editor), "XbY\nZd");
}
