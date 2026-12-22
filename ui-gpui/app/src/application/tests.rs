use super::{Application, Page};
use gpui_kit::{App, AppContext as _, Entity, TestAppContext, Window, WindowHandle, base::Root, test::TestWindowExt as _};
use notepp_core::commands as c;
use std::{
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!("notepp-application-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        std::fs::remove_dir_all(&self.0).unwrap();
    }
}

fn open(cx: &mut TestAppContext, profile: &Profile) -> (WindowHandle<Root>, Entity<Application>) {
    cx.update(gpui_kit::init);
    let mut application = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| Application::with_profile(Vec::new(), profile.0.clone(), window, cx));
        application = Some(view.clone());
        Root::new(view, window, cx)
    });
    cx.run_until_parked();
    (handle, application.unwrap())
}

fn ui<R>(cx: &mut TestAppContext, handle: WindowHandle<Root>, update: impl FnOnce(&mut Window, &mut App) -> R) -> R {
    cx.update_window(handle.into(), |_, window, cx| update(window, cx)).unwrap()
}

#[gpui_kit::test]
fn actual_native_input_undo_and_new_document_use_the_application(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| {
        assert_eq!(app.read(cx).pages.len(), 1);
        window.render_frame(cx);
        window.input("native editing", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        assert_eq!(app.read(cx).document().unwrap().editor.read(cx).model.text(), "native editing");
        window.press("ctrl-z", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        // The input arrived as one burst of typing, and one Undo takes it back, as editors group typing.
        assert_eq!(app.read(cx).document().unwrap().editor.read(cx).model.text(), "");
        window.press("ctrl-n", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |_, cx| assert_eq!(app.read(cx).pages.len(), 2));
}

#[gpui_kit::test]
fn save_completion_keeps_its_document_identity_after_a_tab_switch(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let path = profile.0.join("saved.txt");
    std::fs::write(&path, "original").unwrap();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| app.update(cx, |app, cx| app.open_paths(vec![path.clone()], window, cx)));
    cx.run_until_parked();
    let id = ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| {
            let id = app.document().unwrap().id;
            app.document().unwrap().editor.update(cx, |editor, cx| {
                editor.model.replace(0..editor.model.len(), "new text").unwrap();
                editor.changed(window, cx);
            });
            app.command(c::ID_NEW, window, cx);
            let other = app.active;
            let saved = app.document_index(id).unwrap();
            app.select(saved, window, cx);
            app.save_document(id, false, window, cx);
            app.select(other, window, cx);
            id
        })
    });
    cx.run_until_parked();
    ui(cx, window, |_, cx| {
        assert_eq!(app.read(cx).document().unwrap().editor.read(cx).model.text(), "");
        let Page::Document(saved) = &app.read(cx).pages[app.read(cx).document_index(id).unwrap()] else { panic!("document missing") };
        assert!(!saved.editor.read(cx).model.is_dirty());
        assert_eq!(std::fs::read_to_string(path).unwrap(), "new text");
    });
}

#[test]
fn recovered_savepoint_remains_dirty_until_a_real_save_even_after_undo() {
    let mut model = crate::rust_editor::model::Model::new("recovered");
    model.mark_unsaved();
    model.replace(model.len()..model.len(), "!").unwrap();
    model.undo().unwrap();
    assert!(model.is_dirty());
    model.mark_saved();
    assert!(!model.is_dirty());
}

#[gpui_kit::test]
fn cancelling_exit_keeps_the_dirty_document_and_the_window(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        window.input("keep this unsaved text", cx);
        app.update(cx, |app, cx| app.request_exit(window, cx));
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        assert!(!window.is_removed());
        assert!(app.read(cx).closing.is_none());
        let document = app.read(cx).document().unwrap().editor.read(cx);
        assert_eq!(document.model.text(), "keep this unsaved text");
        assert!(document.model.is_dirty());
    });
}

#[gpui_kit::test]
fn real_find_replace_preserves_mixed_line_endings_and_undo(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let path = profile.0.join("mixed.md");
    std::fs::write(&path, "one\r\ntwo\none\r").unwrap();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| app.update(cx, |app, cx| app.open_paths(vec![path.clone()], window, cx)));
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_FIND, window, cx));
        window.render_frame(cx);
        assert!(window.try_find("search-replace").is_none(), "Find mode has no Replace box, as in the original");
        app.update(cx, |app, cx| app.command(c::ID_REPLACE, window, cx));
        window.render_frame(cx);
        window.click("search-find", cx);
        window.input("one", cx);
        window.click("search-replace", cx);
        window.input("ONE", cx);
        window.click(("search-action", 3usize), cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        let editor = app.read(cx).document().unwrap().editor.clone();
        assert_eq!(editor.read(cx).model.text(), "ONE\r\ntwo\nONE\r");
        editor.update(cx, |editor, cx| {
            editor.command(c::ID_UNDO, window, cx);
            assert_eq!(editor.model.text(), "one\r\ntwo\none\r");
        });
    });
}

#[gpui_kit::test]
fn hidden_chrome_preferences_preserve_documents_shortcuts_and_recovery_warnings(cx: &mut TestAppContext) {
    use notepp_ui_gpui::contract::settings::Value;
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        window.find(("tool", 0usize));
        window.find("new-tab");
        app.update(cx, |app, cx| {
            for key in ["show_toolbar", "show_tabbar", "show_statusbar"] {
                app.preference(key, &Value::Bool(false), window, cx).unwrap();
            }
            super::preferences::save(&profile.0, &app.configuration()).unwrap();
        });
        window.render_frame(cx);
        assert!(window.try_find(("tool", 0usize)).is_none());
        assert!(window.try_find("new-tab").is_none());
        window.find(("menu-heading", 0usize));
        window.input("still editable", cx);
        window.press("ctrl-n", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        assert_eq!(app.read(cx).pages.len(), 2);
        app.update(cx, |app, cx| {
            app.recovery.last_error = Some("Test recovery error".into());
            app.sync(cx);
            app.chrome.update(cx, |chrome, cx| {
                chrome.set_status("Recovery failed".into(), vec![notepp_ui_gpui::contract::chrome::Segment::button("Recovery details", 1)], cx);
            });
        });
        window.render_frame(cx);
        window.find(("status-segment", 0usize));
        app.update(cx, |app, cx| {
            app.recovery.last_error = None;
            app.preference("show_tabbar", &Value::Bool(true), window, cx).unwrap();
            app.chrome.update(cx, |chrome, cx| {
                chrome.set_status("Ready".into(), vec![notepp_ui_gpui::contract::chrome::Segment::button("Recovery details", 1)], cx);
            });
        });
        window.render_frame(cx);
        window.find("new-tab");
        assert!(window.try_find(("status-segment", 0usize)).is_none());
    });
    let saved = super::preferences::load(&profile.0).unwrap();
    assert!(!saved.settings.show_toolbar && !saved.settings.show_tabbar && !saved.settings.show_statusbar);
}

#[gpui_kit::test]
fn native_title_tracks_dirty_undo_and_auxiliary_tabs(cx: &mut TestAppContext) {
    use notepp_ui_gpui::{GpuiContext, contract::window::Window as _};
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    let title = |window: &mut Window, cx: &mut App| {
        let owner = app.read(cx).owner.clone().unwrap();
        owner.title(&mut GpuiContext { window, app: cx }).unwrap()
    };
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        assert_eq!(title(window, cx), "Untitled 1 - Note++");
        window.input("title", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        assert_eq!(title(window, cx), "*Untitled 1 - Note++");
        app.update(cx, |app, cx| {
            let editor = app.document().unwrap().editor.clone();
            editor.update(cx, |editor, cx| {
                while editor.model.can_undo() {
                    editor.command(c::ID_UNDO, window, cx);
                }
            });
        });
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        assert_eq!(title(window, cx), "Untitled 1 - Note++");
        app.update(cx, |app, cx| app.command(c::ID_PREFS, window, cx));
        window.render_frame(cx);
        assert_eq!(title(window, cx), "Preferences - Note++");
    });
}

#[gpui_kit::test]
fn file_title_uses_its_full_path_and_clears_dirty_marker_after_save(cx: &mut TestAppContext) {
    use notepp_ui_gpui::{GpuiContext, contract::window::Window as _};
    let profile = Profile::new();
    let path = profile.0.join("named.txt");
    std::fs::write(&path, "original").unwrap();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| app.update(cx, |app, cx| app.open_paths(vec![path.clone()], window, cx)));
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        let owner = app.read(cx).owner.clone().unwrap();
        assert_eq!(owner.title(&mut GpuiContext { window, app: cx }).unwrap(), format!("{} - Note++", path.display()));
        window.input("edited", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        let owner = app.read(cx).owner.clone().unwrap();
        assert_eq!(owner.title(&mut GpuiContext { window, app: cx }).unwrap(), format!("*{} - Note++", path.display()));
        app.update(cx, |app, cx| app.command(c::ID_SAVE, window, cx));
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        let owner = app.read(cx).owner.clone().unwrap();
        assert_eq!(owner.title(&mut GpuiContext { window, app: cx }).unwrap(), format!("{} - Note++", path.display()));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), app.read(cx).document().unwrap().editor.read(cx).model.text());
    });
}

#[gpui_kit::test]
fn preview_edits_are_undoable_and_reject_late_document_messages(cx: &mut TestAppContext) {
    use crate::preview::Binding;
    let profile = Profile::new();
    let path = profile.0.join("source.json");
    std::fs::write(&path, "{\"a\":1}").unwrap();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| app.update(cx, |app, cx| app.open_paths(vec![path], window, cx)));
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| {
            app.preview.enabled = true;
            let doc = app.document().unwrap();
            let binding = Binding { document: doc.id, revision: doc.editor.read(cx).model.revision() };
            let editor = doc.editor.clone();
            app.preview_message(binding, "json:{\"a\":2}", window, cx);
            assert_eq!(editor.read(cx).model.text(), "{\"a\":2}");
            app.preview_message(binding, "json:{\"a\":999}", window, cx);
            assert_eq!(editor.read(cx).model.text(), "{\"a\":2}");
            editor.update(cx, |editor, cx| editor.command(c::ID_UNDO, window, cx));
            assert_eq!(editor.read(cx).model.text(), "{\"a\":1}");
            app.command(c::ID_NEW, window, cx);
            app.preview_message(binding, "json:{\"a\":999}", window, cx);
            assert!(app.document().unwrap().editor.read(cx).model.is_empty());
            assert_eq!(editor.read(cx).model.text(), "{\"a\":1}");
        });
    });
}

#[gpui_kit::test]
fn preview_cannot_edit_read_only_or_non_json_documents(cx: &mut TestAppContext) {
    use crate::preview::Binding;
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| {
            app.preview.enabled = true;
            let editor = app.document().unwrap().editor.clone();
            let id = app.document().unwrap().id;
            app.preview_message(Binding { document: id, revision: 0 }, "json:malicious", window, cx);
            assert!(editor.read(cx).model.is_empty());
            if let Page::Document(doc) = &mut app.pages[app.active] {
                doc.path = Some(profile.0.join("readonly.json"));
            }
            editor.update(cx, |editor, _| editor.model.set_read_only(true));
            app.preview_message(Binding { document: id, revision: 0 }, "json:{\"x\":1}", window, cx);
            assert!(editor.read(cx).model.is_empty());
            assert!(!editor.read(cx).model.can_undo());
        });
    });
}

#[gpui_kit::test]
fn preview_node_navigation_rejects_completions_after_switching_documents(cx: &mut TestAppContext) {
    use crate::preview::Binding;
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    let (binding, editor) = ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| {
            app.preview.enabled = true;
            let doc = app.document().unwrap();
            let editor = doc.editor.clone();
            let id = doc.id;
            editor.update(cx, |editor, cx| editor.replace_preview("{\n\"a\":1,\n\"b\":2\n}", window, cx).unwrap());
            let binding = Binding { document: id, revision: editor.read(cx).model.revision() };
            app.preview_message(binding, "jpath:[\"b\"]", window, cx);
            (binding, editor)
        })
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        assert_eq!(editor.read(cx).model.position_at(editor.read(cx).model.cursor()).unwrap().line, 2);
        app.update(cx, |app, cx| {
            editor.update(cx, |editor, _| editor.model.select(0..0).unwrap());
            app.preview_message(binding, "jpath:[\"b\"]", window, cx);
            app.command(c::ID_NEW, window, cx);
        });
    });
    cx.run_until_parked();
    ui(cx, window, |_, cx| {
        assert_eq!(editor.read(cx).model.cursor(), 0);
        assert_eq!(editor.read(cx).model.text(), "{\n\"a\":1,\n\"b\":2\n}");
        assert!(app.read(cx).document().unwrap().editor.read(cx).model.is_empty());
    });
}
mod chrome;
mod preview_actions;
mod search_features;
mod search_tabs;

#[gpui_kit::test]
fn notepad_plus_plus_second_keys_and_numbered_shortcuts_are_bound(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    let text = |cx: &mut TestAppContext| ui(cx, window, |_, cx| app.read(cx).document().unwrap().editor.read(cx).model.text());
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        window.input("typed", cx);
    });
    ui(cx, window, |window, cx| window.press("alt-backspace", cx));
    assert_eq!(text(cx), "", "Alt+Backspace undoes");
    ui(cx, window, |window, cx| window.press("ctrl-shift-z", cx));
    assert_eq!(text(cx), "typed", "Ctrl+Shift+Z redoes");
    ui(cx, window, |window, cx| app.update(cx, |app, cx| app.command(c::ID_ZOOMIN, window, cx)));
    cx.run_until_parked();
    ui(cx, window, |window, cx| window.press("ctrl-n", cx));
    cx.run_until_parked();
    assert_eq!(ui(cx, window, |_, cx| app.read(cx).document().unwrap().editor.read(cx).zoom()), 1, "a new document opens at the current zoom");
    ui(cx, window, |_, cx| super::preferences::save(&profile.0, &app.read(cx).configuration()).unwrap());
    let (_, again) = open(cx, &profile);
    assert_eq!(cx.update(|cx| again.read(cx).document().unwrap().editor.read(cx).zoom()), 1, "the zoom is kept after a restart");
    ui(cx, window, |window, cx| window.press("ctrl-pagedown", cx));
    cx.run_until_parked();
    assert_eq!(ui(cx, window, |_, cx| app.read(cx).active), 0, "Ctrl+PgDn wraps to the first tab");
    let keys = |cx: &mut TestAppContext, id: usize| {
        cx.update(|cx| {
            cx.key_bindings().borrow().bindings_for_action(&crate::commands::CoreCommand(id)).map(|b| format!("{:?}", b.keystrokes())).collect::<Vec<_>>()
        })
    };
    assert!(keys(cx, c::ID_PRINT).iter().any(|k| k.contains("\"p\"")), "Ctrl+P prints");
    assert!(keys(cx, c::ID_TAB_BASE).is_empty(), "Ctrl+Num 1 reads as Ctrl+1, which jumps to the first style");
    assert!(!keys(cx, c::ID_TAB_BASE + 5).is_empty() && !keys(cx, c::ID_JUMP_DOWN_BASE).is_empty() && !keys(cx, c::ID_FOLD_LEVEL_BASE).is_empty());
}
