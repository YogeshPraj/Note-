//! Editor behaviour inside a real GPUI window: completion popup, read-only limits and wrapped Up/Down.
use super::Editor;
use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowHandle, base::Root, test::TestWindowExt as _};
use notepp_core::{commands as c, settings::Settings};

fn open(cx: &mut TestAppContext, text: &str) -> (WindowHandle<Root>, Entity<Editor>) {
    cx.update(gpui_kit::init);
    let mut editor = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Editor::new(text, &Settings::default(), cx));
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

#[gpui_kit::test]
fn wrapped_up_and_down_move_between_visual_rows_of_one_line(cx: &mut TestAppContext) {
    let (window, editor) = open(cx, &"word ".repeat(2000));
    cx.update_window(window.into(), |_, window, cx| {
        editor.update(cx, |editor, cx| editor.command(c::ID_WRAP, window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.update_window(window.into(), |_, _, cx| {
        editor.update(cx, |editor, _| {
            assert!(editor.visual_vertical(false, false).unwrap());
            let first = editor.model.cursor();
            assert!(first > 0 && editor.model.caret_position().line == 0);
            assert!(editor.visual_vertical(false, false).unwrap());
            assert!(editor.model.cursor() > first);
            assert!(editor.visual_vertical(true, false).unwrap());
            assert_eq!(editor.model.cursor(), first);
            assert!(editor.visual_vertical(true, true).unwrap());
            assert_eq!(editor.model.cursor(), 0);
            assert!(!editor.visual_vertical(true, false).unwrap());
        });
    })
    .unwrap();
}
