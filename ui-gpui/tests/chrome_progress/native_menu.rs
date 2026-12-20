use super::*;
use gpui::{Bounds, Point, point, px, size};

#[gpui::test]
fn native_popup_layers_keep_child_surfaces_visible_while_menus_switch(cx: &mut TestAppContext) {
    let (handle, chrome) = open(cx, |_, cx| {
        let mut chrome = ChromeView::new(ChromeLabels::default(), cx);
        chrome.set_menus(vec![MenuHeading { label: "&File".into(), entries: entries() }, MenuHeading { label: "&Edit".into(), entries: entries() }], cx);
        chrome
    });
    let (events, _subscription) = observe(cx, &chrome);
    cx.simulate_window_resize(handle.into(), size(px(400.), px(300.)));
    ui(cx, handle, |window, app| {
        window.simulate_popup_room(Some(Bounds::new(Point::default(), size(px(1200.), px(900.)))));
        for index in [0, 1, 0, 1] {
            chrome.update(app, |chrome, cx| chrome.open_menu(index, point(px(390.), px(28.)), window, cx).unwrap());
            window.render_frame(app);
            assert!(window.find_by_label("Disabled Ctrl+D").bounds().right() > px(400.), "menu must use the native popup layer, not the owner viewport");
        }
        window.press("r", app);
        window.press("o", app);
    });
    cx.run_until_parked();
    let events = events.borrow();
    assert!(!events.iter().any(|event| matches!(event, ChromeEvent::Overlay(true))), "native popup menus must never hide the whiteboard");
    assert_eq!(events.iter().filter(|event| matches!(event, ChromeEvent::Command(42))).count(), 1);
}

#[gpui::test]
fn menu_occlusion_is_retained_when_native_popups_are_unavailable_or_disabled(cx: &mut TestAppContext) {
    let (handle, chrome) = open(cx, |_, cx| ChromeView::new(ChromeLabels::default(), cx));
    let (events, _subscription) = observe(cx, &chrome);
    cx.simulate_window_resize(handle.into(), size(px(400.), px(300.)));
    for (supported, enabled) in [(false, true), (true, false)] {
        events.borrow_mut().clear();
        ui(cx, handle, |window, app| {
            window.simulate_popup_room(supported.then(|| Bounds::new(Point::default(), size(px(1200.), px(900.)))));
            gpui::base::set_popups_beyond_window(enabled, app);
            chrome.update(app, |chrome, cx| chrome.open_popup(entries(), point(px(390.), px(28.)), window, cx).unwrap());
            window.render_frame(app);
            assert!(window.find_by_label("Disabled Ctrl+D").bounds().right() <= px(400.));
            window.press("escape", app);
        });
        cx.run_until_parked();
        let events = events.borrow();
        assert!(events.iter().any(|event| matches!(event, ChromeEvent::Overlay(true))), "in-window fallback must still cover native children");
        assert!(events.iter().any(|event| matches!(event, ChromeEvent::Overlay(false))), "dismissing the fallback must restore native children");
    }
}

#[gpui::test]
fn native_input_dismisses_submenus_once_without_restoring_old_focus(cx: &mut TestAppContext) {
    let (handle, chrome) = open(cx, |_, cx| ChromeView::new(ChromeLabels::default(), cx));
    let (events, _subscription) = observe(cx, &chrome);
    let (before, native) = cx.update(|app| (app.focus_handle(), app.focus_handle()));
    ui(cx, handle, |window, app| {
        window.simulate_popup_room(Some(Bounds::new(Point::default(), size(px(1200.), px(900.)))));
        before.focus(window, app);
        chrome.update(app, |chrome, cx| chrome.open_popup(entries(), point(px(12.), px(28.)), window, cx).unwrap());
        window.render_frame(app);
        window.press("r", app);
        window.render_frame(app);
        window.find_by_label("Open Ctrl+O");
        native.focus(window, app);
        chrome.update(app, |chrome, cx| {
            chrome.dismiss_popup_for_native_input(cx);
            chrome.dismiss_popup_for_native_input(cx);
        });
    });
    cx.run_until_parked();
    ui(cx, handle, |window, app| {
        window.render_frame(app);
        assert!(window.try_find_by_label("Open Ctrl+O").is_none());
        assert!(window.try_find_by_label("Disabled Ctrl+D").is_none());
        assert!(native.is_focused(window), "outside native input must not restore the menu's old focus target");
        chrome.update(app, ChromeView::dismiss_popup_for_native_input);
    });
    cx.run_until_parked();
    let events = events.borrow();
    assert!(!events.iter().any(|event| matches!(event, ChromeEvent::Command(_) | ChromeEvent::Overlay(true))));
    assert_eq!(events.iter().filter(|event| matches!(event, ChromeEvent::Overlay(false))).count(), 2, "one open and one dismissal, not repeated dismissal");
}
