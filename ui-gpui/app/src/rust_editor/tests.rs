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

fn ctrl() -> gpui_kit::Modifiers {
    gpui_kit::Modifiers { control: true, ..Default::default() }
}

#[gpui_kit::test]
fn ctrl_wheel_zooms_and_editor_keys_follow_notepad_plus_plus(cx: &mut TestAppContext) {
    let (window, editor) = open(cx, "alpha beta\ngamma delta\n");
    cx.update_window(window.into(), |_, window, cx| editor.update(cx, |editor, cx| editor.focus(window, cx))).unwrap();
    let row = |cx: &mut TestAppContext| editor.read_with(cx, |editor, cx| f32::from(editor.bridge.state.read(cx).line_height().unwrap_or_default()));
    let before = row(cx);
    let mut visual = gpui_kit::VisualTestContext::from_window(window.into(), cx);
    let wheel = |cx: &mut gpui_kit::VisualTestContext, notches: f32| {
        let delta = gpui_kit::ScrollDelta::Lines(gpui_kit::point(0.0, notches * crate::platform::native::wheel_lines_per_notch()));
        cx.simulate_event(gpui_kit::ScrollEvent {
            position: gpui_kit::point(gpui_kit::px(200.0), gpui_kit::px(20.0)),
            delta,
            modifiers: ctrl(),
            ..Default::default()
        });
    };
    wheel(&mut visual, 1.0);
    wheel(&mut visual, 1.0);
    wheel(&mut visual, -1.0);
    assert_eq!(editor.read_with(cx, |editor, _| editor.state.zoom), 1, "two notches up, one down: one step a notch");
    cx.update_window(window.into(), |_, window, _| window.refresh()).unwrap();
    cx.run_until_parked();
    assert!(row(cx) > before, "the text is drawn larger: rows {before} -> {}", row(cx));
    cx.update_window(window.into(), |_, _, cx| editor.update(cx, |editor, _| editor.model.select(6..6).unwrap())).unwrap();
    cx.update_window(window.into(), |_, window, cx| editor.update(cx, |editor, cx| editor.push(window, cx))).unwrap();
    cx.simulate_keystrokes(window.into(), "ctrl-shift-delete");
    assert_eq!(editor.read_with(cx, |editor, _| editor.model.text()), "alpha \ngamma delta\n", "Ctrl+Shift+Delete deletes to the line end");
}

#[gpui_kit::test]
fn ctrl_click_adds_a_caret(cx: &mut TestAppContext) {
    let (window, editor) = open(cx, "alpha beta\ngamma delta\nepsilon\n");
    let mut visual = gpui_kit::VisualTestContext::from_window(window.into(), cx);
    let click = |cx: &mut gpui_kit::VisualTestContext, y: f32, modifiers: gpui_kit::Modifiers| {
        let position = gpui_kit::point(gpui_kit::px(400.0), gpui_kit::px(y));
        let button = gpui_kit::MouseButton::Left;
        cx.simulate_event(gpui_kit::MouseDownEvent { position, button, modifiers, click_count: 1, ..Default::default() });
        cx.simulate_event(gpui_kit::MouseUpEvent { position, button, modifiers, click_count: 1 });
    };
    click(&mut visual, 5.0, gpui_kit::Modifiers::default());
    click(&mut visual, 45.0, ctrl());
    let carets = editor.read_with(cx, |editor, cx| editor.bridge.state.read(cx).selections().len());
    assert_eq!(carets, 2, "the Ctrl+click kept the first caret");
}
