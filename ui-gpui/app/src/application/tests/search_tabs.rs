//! The Find panel docks under every tab, and with "Current tab" off it searches all open documents.
use super::{Profile, open, ui};
use gpui_kit::{TestAppContext, test::TestWindowExt as _};
use notepp_core::commands as c;

fn two_tabs(cx: &mut TestAppContext, profile: &Profile) -> (gpui_kit::WindowHandle<gpui_kit::base::Root>, gpui_kit::Entity<super::Application>) {
    let (first, second) = (profile.0.join("a.txt"), profile.0.join("b.txt"));
    std::fs::write(&first, "beta one").unwrap();
    std::fs::write(&second, "two beta beta").unwrap();
    let (window, app) = open(cx, profile);
    ui(cx, window, |window, cx| app.update(cx, |app, cx| app.open_paths(vec![first, second], window, cx)));
    cx.run_until_parked();
    (window, app)
}

fn texts(app: &gpui_kit::Entity<super::Application>, cx: &gpui_kit::App) -> Vec<String> {
    app.read(cx).pages.iter().filter_map(|page| if let super::Page::Document(doc) = page { Some(doc.editor.read(cx).model.text()) } else { None }).collect()
}

#[gpui_kit::test]
fn the_panel_stays_docked_when_the_tab_changes(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = two_tabs(cx, &profile);
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_FIND, window, cx));
        window.render_frame(cx);
        assert_eq!(window.find("opt-tab").checked(), Some(true), "Current tab is on by default");
        app.update(cx, |app, cx| app.select(0, window, cx));
        window.render_frame(cx);
        assert!(window.try_find("search-panel").is_some());
    });
}

#[gpui_kit::test]
fn every_tab_is_counted_searched_and_replaced_when_current_tab_is_off(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = two_tabs(cx, &profile);
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_REPLACE, window, cx));
        window.render_frame(cx);
        window.click("opt-tab", cx);
        window.click("search-find", cx);
        window.input("beta", cx);
        window.click(("search-action", 4usize), cx);
    });
    cx.run_until_parked();
    cx.read(|cx| assert_eq!(app.read(cx).message, "3 matches in 2 tabs."));
    ui(cx, window, |window, cx| {
        let last = app.read(cx).pages.len() - 1;
        app.update(cx, |app, cx| app.select(last, window, cx));
    });
    // b.txt has two matches of its own before the search moves on.
    for _ in 0..3 {
        ui(cx, window, |window, cx| window.click(("search-action", 0usize), cx));
        cx.run_until_parked();
    }
    cx.read(|cx| assert_eq!(app.read(cx).message, "Found in a.txt.", "the search goes on into the next tab"));
    ui(cx, window, |window, cx| {
        window.click("search-replace", cx);
        window.input("B", cx);
        window.click(("search-action", 3usize), cx);
    });
    cx.run_until_parked();
    cx.read(|cx| {
        assert_eq!(app.read(cx).message, "Replaced 3 matches in 2 tabs.");
        assert_eq!(texts(&app, cx).iter().filter(|text| text.contains("beta")).count(), 0);
    });
}
