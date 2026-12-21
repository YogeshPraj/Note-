use super::{Profile, open, ui};
use gpui_kit::TestAppContext;
use gpui_kit::test::{TestQueryExt as _, TestWindowExt as _};
use notepp_ui_gpui::contract::{accessibility::Bar, settings::Value};

#[gpui_kit::test]
fn whiteboard_pointer_event_dismisses_the_menu_without_changing_the_scene(cx: &mut TestAppContext) {
    use crate::media::MediaEvent;
    use gpui_kit::{Bounds, Point, point, px, size};
    use notepp_core::commands as c;
    use notepp_ui_gpui::contract::menu::Entry;
    let profile = Profile::new();
    let (handle, app) = open(cx, &profile);
    ui(cx, handle, |window, cx| app.update(cx, |app, cx| app.command(c::ID_NEW_WB, window, cx)));
    cx.run_until_parked();
    let (media, content, dirty) = ui(cx, handle, |window, cx| {
        window.simulate_popup_room(Some(Bounds::new(Point::default(), size(px(1200.), px(900.)))));
        let media = app.read(cx).active_media().unwrap();
        let recovery = media.read(cx).recovery();
        app.read(cx).chrome.clone().update(cx, |chrome, cx| {
            chrome.open_popup(vec![Entry::item(c::ID_NEW, "Dismiss on board input", true, None)], point(px(12.), px(28.)), window, cx).unwrap();
        });
        window.render_frame(cx);
        window.find_by_label("Dismiss on board input");
        assert!(!app.read(cx).preview.overlay);
        (media, recovery.content, recovery.dirty)
    });
    ui(cx, handle, |_, cx| media.update(cx, |_, cx| cx.emit(MediaEvent::Focused)));
    cx.run_until_parked();
    ui(cx, handle, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find_by_label("Dismiss on board input").is_none());
        assert!(!app.read(cx).preview.overlay);
        assert_eq!(app.read(cx).active_media(), Some(media.clone()));
        assert_eq!(media.read(cx).recovery().content, content);
        assert_eq!(media.read(cx).dirty(), dirty);
        assert_eq!(app.read(cx).pages.len(), 2, "outside input must not activate the menu's New command");
    });
}

#[gpui_kit::test]
fn related_search_fields_share_wide_rows_and_stack_when_narrow(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    use notepp_core::commands as c;
    let profile = Profile::new();
    let (handle, app) = open(cx, &profile);
    for (width, stacked) in [(320., true), (480., true), (640., false), (1024., false)] {
        cx.simulate_window_resize(handle.into(), size(px(width), px(900.)));
        for (command, first, second) in [(c::ID_REPLACE, "search-find", "search-replace"), (c::ID_FIF, "search-directory", "search-filters")] {
            ui(cx, handle, |window, cx| {
                app.update(cx, |app, cx| app.command(command, window, cx));
                window.render_frame(cx);
                let a = window.find(first).bounds();
                let b = window.find(second).bounds();
                if stacked {
                    assert!(b.origin.y >= a.bottom(), "{a:?} {b:?}");
                    assert_eq!(a.origin.x, b.origin.x);
                } else {
                    assert_eq!(a.origin.y, b.origin.y);
                    assert!(b.origin.x >= a.right());
                }
            });
        }
    }
}

#[gpui_kit::test]
fn search_disclosure_keeps_active_options_and_reports_them_when_collapsed(cx: &mut TestAppContext) {
    use notepp_core::commands as c;
    let profile = Profile::new();
    let (handle, app) = open(cx, &profile);
    ui(cx, handle, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_FIND, window, cx));
        window.render_frame(cx);
        assert!(window.try_find("opt-dot").is_none());
        window.click("search-advanced", cx);
        window.render_frame(cx);
        window.click("opt-dot", cx);
        window.click("opt-back", cx);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, cx| {
        window.click("search-advanced", cx);
        window.render_frame(cx);
        assert!(window.try_find("opt-dot").is_none());
        assert_eq!(window.find("search-advanced").label(), Some("Advanced options (2 active)"));
        window.click("search-advanced", cx);
        window.render_frame(cx);
        assert_eq!(window.find("opt-dot").checked(), Some(true));
        assert_eq!(window.find("opt-back").checked(), Some(true));
    });
}

#[gpui_kit::test]
fn search_modes_fit_narrow_windows_and_preserve_the_query(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    use notepp_core::commands as c;
    let profile = Profile::new();
    let (handle, app) = open(cx, &profile);
    ui(cx, handle, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_FIND, window, cx));
        window.render_frame(cx);
        window.click("search-find", cx);
        window.input("draft", cx);
    });
    cx.run_until_parked();
    for width in [320., 480., 1024.] {
        cx.simulate_window_resize(handle.into(), size(px(width), px(640.)));
        for (command, actions) in [(c::ID_FIND, 4), (c::ID_REPLACE, 5), (c::ID_FIF, 2), (c::ID_MARK, 3), (c::ID_INCR, 4)] {
            ui(cx, handle, |window, cx| {
                app.update(cx, |app, cx| app.command(command, window, cx));
                window.render_frame(cx);
                let panel = window.find("search-panel").bounds();
                assert_eq!(panel.size.width, px(width));
                assert!(panel.size.height <= px(320.));
                assert_eq!(window.find("search-find").value(), Some("draft"));
                for index in 0usize..5 {
                    assert!(window.find(("search-mode", index)).bounds().right() <= panel.right());
                }
                for index in 0usize..actions {
                    assert!(window.find(("search-action", index)).bounds().right() <= panel.right());
                }
                for id in ["search-find", "search-replace", "search-directory", "search-filters"] {
                    if let Some(input) = window.try_find(id) {
                        assert!(input.bounds().right() <= panel.right());
                    }
                }
            });
        }
    }
    ui(cx, handle, |window, cx| window.press("escape", cx));
    cx.run_until_parked();
    ui(cx, handle, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("search-panel").is_none(), "Escape must close the focused search panel");
    });
}

#[gpui_kit::test]
fn palette_and_side_panel_leave_room_in_a_narrow_workbench(cx: &mut TestAppContext) {
    use gpui_kit::{px, size};
    use notepp_core::commands as c;
    let profile = Profile::new();
    let (handle, app) = open(cx, &profile);
    cx.simulate_window_resize(handle.into(), size(px(320.), px(480.)));
    ui(cx, handle, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_NEW, window, cx));
        app.update(cx, |app, cx| app.command(c::ID_WINDOWS, window, cx));
        window.render_frame(cx);
        let picker = window.find("quick-pick").bounds();
        assert!(picker.origin.x >= px(8.) && picker.right() <= px(312.), "{picker:?}");
        assert!(picker.origin.y >= px(8.) && picker.bottom() <= px(472.), "{picker:?}");
        let input = window.find("quick-pick-filter");
        assert_eq!(input.focused(), Some(true), "opening the palette must focus its filter");
        let filter = input.bounds();
        assert!(filter.right() <= picker.right() && filter.bottom() <= picker.bottom());
        window.press("down", cx);
        window.press("enter", cx);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, cx| {
        assert_eq!(app.read(cx).active, 1, "palette navigation must activate its selected document");
        app.update(cx, |app, cx| app.command(c::ID_WINDOWS, window, cx));
        window.render_frame(cx);
        window.press("escape", cx);
    });
    cx.run_until_parked();
    ui(cx, handle, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_DOC_LIST, window, cx));
        window.render_frame(cx);
        assert!(window.try_find("quick-pick").is_none(), "{}", app.read(cx).message);
        assert!(window.find("side-pane").bounds().size.width <= px(96.));
        assert!(window.find("main-pane").bounds().size.width >= px(224.));
    });
}

#[gpui_kit::test]
fn toolbar_keeps_contextual_markdown_tools_without_global_cancel(cx: &mut TestAppContext) {
    use notepp_core::commands as c;
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |_, cx| {
        app.update(cx, |app, cx| {
            app.settings.md_toolbar = true;
            for (language, visible) in [("Normal text", false), ("Markdown", true), ("Normal text", false)] {
                app.document().unwrap().editor.update(cx, |editor, _| editor.set_language(language));
                app.configure_chrome(cx);
                assert_eq!(app.toolbar_commands.contains(&c::ID_MD_BOLD), visible);
                assert_eq!(app.toolbar_commands.contains(&c::ID_PREVIEW_PDF), visible);
                assert!(!app.toolbar_commands.contains(&c::ID_CANCEL_FILE_WORK));
            }
        });
    });
}

#[gpui_kit::test]
fn f6_visits_real_visible_chrome_and_returns_to_editor(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    for expected in [Some(Bar::Tools), Some(Bar::Tabs), Some(Bar::Status), None] {
        ui(cx, window, |window, cx| {
            window.render_frame(cx);
            window.press("f6", cx);
        });
        cx.run_until_parked();
        ui(cx, window, |window, cx| assert_eq!(app.read(cx).chrome.read(cx).focused_bar(window, cx), expected));
    }

    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| {
            app.preference("show_toolbar", &Value::Bool(false), window, cx).unwrap();
            app.preference("show_tabbar", &Value::Bool(false), window, cx).unwrap();
        });
        window.render_frame(cx);
        window.press("f6", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        assert_eq!(app.read(cx).chrome.read(cx).focused_bar(window, cx), Some(Bar::Status));
        window.press("shift-f6", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| assert_eq!(app.read(cx).chrome.read(cx).focused_bar(window, cx), None));
}

#[gpui_kit::test]
fn generated_tab_commands_select_existing_tabs_and_reject_missing_targets(cx: &mut TestAppContext) {
    use notepp_core::commands as c;
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| {
            app.command(c::ID_NEW, window, cx);
            assert_eq!(app.active, 1);
            app.command(c::ID_TAB_BASE, window, cx);
            assert_eq!(app.active, 0);
            app.command(c::ID_TAB_BASE + 8, window, cx);
            assert_eq!(app.active, 0);
            assert!(app.message.contains("not available"));
        });
    });
}

#[gpui_kit::test]
fn floating_tabs_are_excluded_from_strip_events_and_next_tab(cx: &mut TestAppContext) {
    use crate::application::Page;
    use notepp_core::{commands as c, session::FloatRect};
    use notepp_ui_gpui::{chrome::ChromeEvent, contract::chrome::TabEvent};
    let profile = Profile::new();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| {
            app.command(c::ID_NEW, window, cx);
            app.command(c::ID_NEW, window, cx);
            let Page::Document(floating) = &app.pages[1] else { panic!("Expected document") };
            let floating = floating.id;
            let Page::Document(closing) = &app.pages[2] else { panic!("Expected document") };
            let closing = closing.id;
            app.layout.float(floating, FloatRect { x: 32, y: 32, w: 800, h: 600, maximized: false });
            assert_eq!(app.strip_indices(cx), vec![0, 2]);
            assert_eq!(app.tab_target(c::ID_TAB_BASE + 1), Some(1));
            assert_eq!(app.tab_target(c::ID_WINDOW_DOC_BASE + 1), Some(1));
            app.chrome_event(&ChromeEvent::Tab(TabEvent::Select(1)), window, cx);
            assert_eq!(app.active, 2);
            app.command(c::ID_NEXT_TAB, window, cx);
            assert_eq!(app.active, 0);
            app.active = 1;
            app.command(c::ID_NEXT_TAB, window, cx);
            assert_eq!(app.active, 1);
            app.active = 0;
            app.chrome_event(&ChromeEvent::Tab(TabEvent::Close(1)), window, cx);
            assert!(app.document_index(closing).is_none());
            assert!(app.document_index(floating).is_some());
        });
    });
}

#[gpui_kit::test]
fn a_finished_job_clears_its_message_and_gives_the_tools_back(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (handle, app) = open(cx, &profile);
    ui(cx, handle, |window, cx| app.update(cx, |app, cx| app.run_job("Working...", false, window, cx, |_| Ok(()), |_, (), _, _| {})));
    ui(cx, handle, |_, cx| assert_eq!(app.read(cx).message, "Working..."));
    cx.run_until_parked();
    ui(cx, handle, |window, cx| {
        window.render_frame(cx);
        assert_eq!(app.read(cx).message, "");
        assert!(!window.find(("tool", 0usize)).disabled().unwrap_or_default());
    });
}
