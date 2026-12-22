#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
extern crate gpui_kit as gpui;

#[path = "chrome_progress/native_menu.rs"]
mod native_menu;

use gpui::{
    App, AppContext, Context, Entity, EventEmitter, MouseButton, Render, Subscription, TestAppContext, Window, WindowHandle,
    base::Root,
    test::{TestEventExt, TestQueryExt, TestWindowExt},
};
use notepp_ui_gpui::{
    chrome::{ChromeEvent, ChromeLabels, ChromeView, Header, MenuHeading, MenuView, PopupEvent},
    contract::{
        accessibility::Bar,
        chrome::{HeaderEvent, Segment, StatusEvent, Tab, TabEvent, ToolEvent, ToolItem},
        menu::Entry,
        progress::Progress,
        quick_pick::Item,
    },
    progress::{Completion, ProgressEvent, ProgressView},
    quick_pick::{QuickPickEvent, QuickPickView},
};
use std::{cell::RefCell, rc::Rc, sync::Arc, time::Duration};

fn open<T: Render>(cx: &mut TestAppContext, build: impl FnOnce(&mut Window, &mut Context<T>) -> T) -> (WindowHandle<Root>, Entity<T>) {
    cx.update(gpui::init);
    let mut entity = None;
    let window = cx.add_window(|window, app| {
        let view = app.new(|cx| build(window, cx));
        entity = Some(view.clone());
        Root::new(view, window, app)
    });
    (window, entity.unwrap())
}

fn ui<R>(cx: &mut TestAppContext, window: WindowHandle<Root>, update: impl FnOnce(&mut Window, &mut App) -> R) -> R {
    cx.update_window(window.into(), |_, window, cx| update(window, cx)).unwrap()
}

fn observe<T: EventEmitter<E>, E: Clone + 'static>(cx: &mut TestAppContext, entity: &Entity<T>) -> (Rc<RefCell<Vec<E>>>, Subscription) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let received = events.clone();
    let subscription = cx.update(|app| app.subscribe(entity, move |_, event, _| received.borrow_mut().push(event.clone())));
    (events, subscription)
}

fn entries() -> Vec<Entry> {
    vec![
        Entry::item(1, "&Disabled\tCtrl+D", false, None),
        Entry::Sep,
        Entry::sub("&Recent", vec![Entry::item(42, "&Open\tCtrl+O", true, Some(true)).with_swatch(Some((20, 40, 60)))]),
    ]
}

#[gpui::test]
fn menu_skips_disabled_rows_and_dispatches_the_nested_command_once(cx: &mut TestAppContext) {
    let (window, menu) = open(cx, |window, cx| MenuView::new(entries(), window, cx));
    let (events, _subscription) = observe(cx, &menu);
    ui(cx, window, |window, app| {
        menu.update(app, |menu, cx| {
            assert!(menu.activate(&[0], window, cx).is_err());
            assert!(menu.activate(&[2], window, cx).is_err());
            assert!(menu.activate(&[2, 8], window, cx).is_err());
            menu.focus(window, cx);
        });
        window.render_frame(app);
        window.press("down", app);
    });
    cx.run_until_parked();
    ui(cx, window, |window, app| {
        window.press("right", app);
    });
    cx.run_until_parked();
    ui(cx, window, |window, app| {
        window.press("enter", app);
    });
    cx.run_until_parked();
    assert_eq!(*events.borrow(), vec![PopupEvent::Command(42)]);
}

#[gpui::test]
fn menu_mnemonics_open_submenus_and_ignore_disabled_commands(cx: &mut TestAppContext) {
    let (window, menu) = open(cx, |window, cx| MenuView::new(entries(), window, cx));
    let (events, _subscription) = observe(cx, &menu);
    ui(cx, window, |window, app| {
        menu.update(app, |menu, cx| menu.focus(window, cx));
        window.render_frame(app);
        window.press("d", app);
        assert!(events.borrow().is_empty());
        window.press("r", app);
        window.press("o", app);
    });
    assert_eq!(*events.borrow(), vec![PopupEvent::Command(42)]);
}

#[gpui::test]
fn chrome_context_popup_uses_keyboard_routes_and_preserves_popup_on_invalid_request(cx: &mut TestAppContext) {
    let (window, chrome) = open(cx, |_, cx| ChromeView::new(ChromeLabels::default(), cx));
    let (events, _subscription) = observe(cx, &chrome);
    ui(cx, window, |window, app| {
        chrome.update(app, |chrome, cx| {
            chrome.open_popup(entries(), gpui::point(gpui::px(12.), gpui::px(12.)), window, cx).unwrap();
            assert!(chrome.open_popup(Vec::new(), gpui::Point::default(), window, cx).is_err());
            chrome.set_menus(Vec::new(), cx);
        });
        window.render_frame(app);
        window.press("r", app);
        window.press("o", app);
    });
    cx.run_until_parked();
    let events = events.borrow();
    assert_eq!(events.iter().filter(|event| matches!(event, ChromeEvent::Command(42))).count(), 1);
    assert!(events.iter().any(|event| matches!(event, ChromeEvent::Overlay(true))));
    assert!(events.iter().any(|event| matches!(event, ChromeEvent::Overlay(false))));
}

#[gpui::test]
fn toolbar_dropdown_uses_measured_button_and_dispatches_once(cx: &mut TestAppContext) {
    let (window, chrome) = open(cx, |_, cx| ChromeView::new(ChromeLabels::default(), cx));
    let (events, _subscription) = observe(cx, &chrome);
    ui(cx, window, |window, app| {
        chrome.update(app, |chrome, cx| {
            chrome.set_tools(
                vec![ToolItem::<gpui::assets::IconName>::Button { cmd: 7, tip: "Export".into(), icon: None, faded: None }, ToolItem::Separator],
                Vec::new(),
                cx,
            );
            assert!(chrome.open_tool_popup(7, entries(), window, cx).is_err());
        });
        window.render_frame(app);
        assert!(window.find("kit-toolbar").bounds().size.height <= gpui::px(40.));
        assert_eq!(window.find_by_label("Export").bounds().size.height, gpui::rems(1.875).to_pixels(window.rem_size()));
        chrome.update(app, |chrome, cx| chrome.open_tool_popup(7, entries(), window, cx).unwrap());
        window.render_frame(app);
        window.press("r", app);
        window.press("o", app);
    });
    cx.run_until_parked();
    assert_eq!(events.borrow().iter().filter(|event| matches!(event, ChromeEvent::Command(42))).count(), 1);
    ui(cx, window, |window, app| {
        chrome.update(app, |chrome, cx| {
            chrome.set_tools(vec![ToolItem::<gpui::assets::IconName>::Button { cmd: 8, tip: "Copy".into(), icon: None, faded: None }], Vec::new(), cx);
            assert!(chrome.open_tool_popup(8, entries(), window, cx).is_err());
            assert!(chrome.open_tool_popup(7, entries(), window, cx).is_err());
        });
        window.render_frame(app);
        chrome.update(app, |chrome, cx| {
            chrome.open_tool_popup(8, entries(), window, cx).unwrap();
            chrome.set_tool_enabled(8, false, cx).unwrap();
            assert!(chrome.open_tool_popup(8, entries(), window, cx).is_err());
            assert!(chrome.open_tool_popup(99, entries(), window, cx).is_err());
        });
    });
}

#[gpui::test]
fn status_updates_preserve_keyboard_focus_for_the_same_action(cx: &mut TestAppContext) {
    let (window, chrome) = open(cx, |_, cx| {
        let mut chrome = ChromeView::new(ChromeLabels::default(), cx);
        chrome.set_status("Ready".into(), vec![Segment::button("UTF-8", 91)], cx);
        chrome
    });
    ui(cx, window, |window, app| {
        chrome.update(app, |chrome, cx| {
            chrome.focus_bar(Bar::Status, window, cx);
            chrome.set_status("Changed".into(), vec![Segment::button("UTF-16", 91)], cx);
            assert_eq!(chrome.focused_bar(window, cx), Some(Bar::Status));
        });
    });
}

fn tab(title: &str) -> Tab {
    Tab { title: title.into(), dirty: false, badge: None, pinned: false, color: None, level: 0, beside: false }
}

fn configure_chrome(view: &mut ChromeView, cx: &mut Context<ChromeView>) {
    let mut second = tab("Second");
    second.dirty = true;
    second.level = 1;
    second.beside = true;
    view.set_tabs(vec![tab("First"), second, Tab { pinned: true, ..tab("Kept") }], Some(0), cx).unwrap();
    view.set_status("Ready".into(), vec![Segment::button("UTF-8", 91), Segment::text("plain")], cx);
    view.set_header(Some(Header { title: "Pane".into(), current: true, close_label: Some("Dock back".into()), ..Header::default() }), cx);
}

#[gpui::test]
fn chrome_routes_real_tab_drag_status_identity_and_header_events(cx: &mut TestAppContext) {
    let (window, chrome) = open(cx, |_, cx| {
        let mut chrome = ChromeView::new(ChromeLabels::default(), cx);
        configure_chrome(&mut chrome, cx);
        chrome
    });
    let (events, _subscription) = observe(cx, &chrome);
    ui(cx, window, |window, app| {
        window.render_frame(app);
        window.click("new-tab", app);
        window.click(("close-tab", 1usize), app);
        let first = window.find_by_label("First").bounds().center();
        let second = window.find_by_label("Second, modified, beside, level 1").bounds().center();
        window.pointer_down(second, MouseButton::Left, app);
        window.pointer_up(second, MouseButton::Left, app);
        window.pointer_down(first, MouseButton::Right, app);
        window.pointer_up(first, MouseButton::Right, app);
        window.drag(first, second, app);
        // Middle-click closes like the close button, except on a pinned tab.
        for at in [first, window.find_by_label("Kept, pinned").bounds().center()] {
            window.pointer_down(at, MouseButton::Middle, app);
            window.pointer_up(at, MouseButton::Middle, app);
        }
        window.click(("status-segment", 0usize), app);
        window.click("focus-pane", app);
        window.click("close-pane", app);
    });
    let events = events.borrow();
    for event in [
        ChromeEvent::Tab(TabEvent::New),
        ChromeEvent::Tab(TabEvent::Close(1)),
        ChromeEvent::Tab(TabEvent::Close(0)),
        ChromeEvent::Tab(TabEvent::Select(1)),
        ChromeEvent::Tab(TabEvent::Move(0, 1)),
        ChromeEvent::Header(HeaderEvent::Focus),
        ChromeEvent::Header(HeaderEvent::Close),
    ] {
        assert!(events.contains(&event), "missing {event:?}: {events:?}");
    }
    assert!(events.iter().any(|event| matches!(event, ChromeEvent::Tab(TabEvent::Context(0, _, _)))));
    assert!(!events.contains(&ChromeEvent::Tab(TabEvent::Close(2))), "a pinned tab stays open");
    assert!(events.iter().any(|event| matches!(event, ChromeEvent::Status(StatusEvent::Clicked(91, x, y)) if *x >= 0 && *y > 0)));
}

#[gpui::test]
fn chrome_shared_keyboard_navigation_activates_the_focused_tab(cx: &mut TestAppContext) {
    let (window, chrome) = open(cx, |_, cx| {
        let mut chrome = ChromeView::new(ChromeLabels::default(), cx);
        configure_chrome(&mut chrome, cx);
        chrome
    });
    let (events, _subscription) = observe(cx, &chrome);
    ui(cx, window, |window, app| {
        window.render_frame(app);
        chrome.update(app, |chrome, cx| chrome.focus_bar(Bar::Tabs, window, cx));
        window.press("right", app);
        window.press("enter", app);
        chrome.update(app, |chrome, cx| {
            assert!(chrome.tab_event(TabEvent::Move(0, 9), cx).is_err());
            assert!(chrome.status_event(1, (0, 0), cx).is_err());
        });
    });
    assert!(events.borrow().contains(&ChromeEvent::Tab(TabEvent::Select(1))), "{:?}", events.borrow());
}

#[gpui::test]
fn chrome_uses_supplied_toolbar_commands_and_opens_real_menu_popups(cx: &mut TestAppContext) {
    let (window, chrome) = open(cx, |_, cx| {
        let mut chrome = ChromeView::new(ChromeLabels::default(), cx);
        chrome.set_tools(
            vec![ToolItem::Button { cmd: 73, tip: "Provided command\tCtrl+P".into(), icon: Some(gpui::component::IconName::Plus), faded: None }],
            Vec::new(),
            cx,
        );
        chrome.set_menus(vec![MenuHeading { label: "&File".into(), entries: entries() }], cx);
        chrome.set_tool_enabled(73, false, cx).unwrap();
        chrome
    });
    let (events, _subscription) = observe(cx, &chrome);
    ui(cx, window, |window, app| {
        window.render_frame(app);
        window.click(("tool", 0usize), app);
        assert!(events.borrow().is_empty());
        chrome.update(app, |chrome, cx| chrome.set_tool_enabled(73, true, cx).unwrap());
        window.click(("tool", 0usize), app);
        window.click(("menu-heading", 0usize), app);
        window.press("r", app);
        window.press("o", app);
    });
    cx.run_until_parked();
    assert!(events.borrow().contains(&ChromeEvent::Tool(ToolEvent::Command(73))));
    assert!(events.borrow().contains(&ChromeEvent::Command(42)), "{:?}", events.borrow());
}

#[gpui::test]
fn hiding_a_focused_bar_requests_editor_focus_and_cannot_refocus_hidden_controls(cx: &mut TestAppContext) {
    use notepp_ui_gpui::{chrome::Visibility, contract::accessibility::Exit};
    let (window, chrome) = open(cx, |_, cx| {
        let mut chrome = ChromeView::new(ChromeLabels::default(), cx);
        chrome.set_tools(vec![ToolItem::Button::<gpui::component::IconName> { cmd: 1, tip: "New".into(), icon: None, faded: None }], Vec::new(), cx);
        chrome.set_menus(vec![MenuHeading { label: "&File".into(), entries: entries() }], cx);
        chrome
    });
    let (events, _subscription) = observe(cx, &chrome);
    ui(cx, window, |window, app| {
        window.render_frame(app);
        chrome.update(app, |chrome, cx| {
            chrome.focus_bar(Bar::Tools, window, cx);
            chrome.set_visibility(Visibility { tools: false, ..Visibility::default() }, window, cx);
        });
    });
    cx.run_until_parked();
    assert_eq!(events.borrow().as_slice(), &[ChromeEvent::Exit(Exit::Editor)]);
    ui(cx, window, |window, app| {
        chrome.update(app, |chrome, cx| {
            chrome.focus_bar(Bar::Menus, window, cx);
            chrome.focus_bar(Bar::Tools, window, cx);
        });
        window.render_frame(app);
        assert!(window.try_find(("tool", 0usize)).is_none());
        window.press("enter", app);
    });
    ui(cx, window, |window, app| {
        window.render_frame(app);
        window.find_by_label("Disabled Ctrl+D");
    });
}

fn picks() -> Vec<Item> {
    vec![Item::new("Close and Save", "", 7), Item::new("Save All", "Ctrl+Shift+S", 9), Item::new("Save", "Ctrl+S", 11)]
}

#[gpui::test]
fn quick_pick_ranks_shared_matches_and_uses_actual_keyboard_selection(cx: &mut TestAppContext) {
    let (window, picker) = open(cx, |window, cx| QuickPickView::new("Commands", picks(), 20, 2, window, cx).unwrap());
    let (events, _subscription) = observe(cx, &picker);
    ui(cx, window, |window, app| {
        picker.update(app, |picker, cx| picker.focus(window, cx));
        window.render_frame(app);
        window.input("SAVE", app);
    });
    cx.run_until_parked();
    ui(cx, window, |window, app| {
        assert_eq!(picker.read(app).ranked_ids(app), vec![9, 11, 7]);
        window.press("down", app);
        assert_eq!(picker.read(app).selected_id(app), Some(11));
        window.press("pagedown", app);
        assert_eq!(picker.read(app).selected_id(app), Some(7));
        window.press("pageup", app);
        assert_eq!(picker.read(app).selected_id(app), Some(9));
        window.press("enter", app);
        window.press("enter", app);
    });
    assert_eq!(*events.borrow(), vec![QuickPickEvent::Activated(9)]);
}

#[gpui::test]
fn quick_pick_empty_results_do_not_activate_and_escape_cancels_once(cx: &mut TestAppContext) {
    let (window, picker) = open(cx, |window, cx| QuickPickView::new("Commands", picks(), 20, 2, window, cx).unwrap());
    let (events, _subscription) = observe(cx, &picker);
    ui(cx, window, |window, app| {
        picker.update(app, |picker, cx| {
            picker.set_query("missing", window, cx);
            picker.focus(window, cx);
        });
        window.render_frame(app);
        window.press("down", app);
        window.press("enter", app);
        assert!(events.borrow().is_empty());
        window.press("escape", app);
        window.press("escape", app);
    });
    assert_eq!(*events.borrow(), vec![QuickPickEvent::Cancelled]);
}

#[gpui::test]
fn progress_cancel_request_never_overwrites_a_committed_success(cx: &mut TestAppContext) {
    let shared = Arc::new(Progress::default());
    let (window, progress) = open(cx, |_, cx| ProgressView::new(shared.clone(), "Saving", "Cancel", cx));
    let (events, _subscription) = observe(cx, &progress);
    cx.run_until_parked();
    shared.set(100, "Committed");
    cx.executor().advance_clock(Duration::from_millis(55));
    cx.run_until_parked();
    ui(cx, window, |window, app| {
        assert_eq!(progress.read(app).snapshot().percent, 100);
        window.render_frame(app);
        window.click("cancel-worker", app);
        window.click("cancel-worker", app);
        progress.update(app, |progress, cx| {
            assert!(progress.cancel_requested());
            assert_eq!(progress.completion(), &Completion::Running);
            progress.complete(Completion::Succeeded, cx).unwrap();
            assert_eq!(progress.snapshot().percent, 100);
            assert!(progress.complete(Completion::Cancelled, cx).is_err());
        });
        window.render_frame(app);
        assert_eq!(window.find("cancel-worker").disabled(), Some(true));
    });
    assert_eq!(*events.borrow(), vec![ProgressEvent::CancelRequested, ProgressEvent::Completed(Completion::Succeeded)]);
}
