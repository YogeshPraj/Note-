//! Notepad++'s Find dialog features: selection pre-fill, swap, history, Mark options, Copy Marked Text, Follow current
//! doc., Incremental highlight, Replace in Files and the result list's earlier searches.
use super::{Profile, open, ui};
use gpui_kit::{Entity, TestAppContext, WindowHandle, base::Root, test::TestWindowExt as _};
use notepp_core::commands as c;

fn with_file(cx: &mut TestAppContext, profile: &Profile, text: &str) -> (WindowHandle<Root>, Entity<super::Application>) {
    let path = profile.0.join("notes.txt");
    std::fs::write(&path, text).unwrap();
    let (window, app) = open(cx, profile);
    ui(cx, window, |window, cx| app.update(cx, |app, cx| app.open_paths(vec![path], window, cx)));
    cx.run_until_parked();
    (window, app)
}

fn editor(app: &Entity<super::Application>, cx: &gpui_kit::App) -> Entity<crate::rust_editor::Editor> {
    app.read(cx).document().unwrap().editor.clone()
}

#[gpui_kit::test]
fn find_takes_the_selection_and_swap_trades_the_boxes(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = with_file(cx, &profile, "alpha beta");
    ui(cx, window, |window, cx| {
        editor(&app, cx).update(cx, |editor, cx| editor.select_on_surface(6..10, cx));
        app.update(cx, |app, cx| app.command(c::ID_REPLACE, window, cx));
        window.render_frame(cx);
        assert_eq!(window.find("search-find").value(), Some("beta"));
        window.click("search-replace", cx);
        window.input("gamma", cx);
        window.click("search-swap", cx);
        window.render_frame(cx);
        assert_eq!(window.find("search-find").value(), Some("gamma"));
        assert_eq!(window.find("search-replace").value(), Some("beta"));
    });
}

#[gpui_kit::test]
fn searched_terms_are_kept_with_the_settings(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = with_file(cx, &profile, "one two one");
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_FIND, window, cx));
        window.render_frame(cx);
        window.click("search-find", cx);
        window.input("one", cx);
        window.click(("search-action", 2usize), cx);
    });
    cx.run_until_parked();
    cx.read(|cx| assert_eq!(app.read(cx).settings.find_history, ["one"]));
}

#[gpui_kit::test]
fn marks_add_up_bookmark_their_lines_and_copy(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = with_file(cx, &profile, "one\ntwo\nthree one");
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_MARK, window, cx));
        window.render_frame(cx);
        window.click("opt-bookmark", cx);
        window.click("search-find", cx);
        window.input("one", cx);
        window.click(("search-action", 0usize), cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        window.click("search-find", cx);
        window.press("secondary-a", cx);
        window.input("two", cx);
        window.click(("search-action", 0usize), cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        let editor = editor(&app, cx);
        assert_eq!(editor.read(cx).marked_ranges().len(), 3, "without Purge, marks add up");
        assert_eq!(editor.read(cx).model.bookmarks(), [0, 1, 2]);
        window.click(("search-action", 3usize), cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some("one\ntwo\none".into()));
}

#[gpui_kit::test]
fn follow_current_doc_fills_the_folder_and_incremental_counts(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = with_file(cx, &profile, "ab ab ab");
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_FIF, window, cx));
        window.render_frame(cx);
        window.click("opt-follow", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("search-directory").value(), Some(profile.0.display().to_string().as_str()));
        app.update(cx, |app, cx| app.command(c::ID_INCR, window, cx));
        window.render_frame(cx);
        window.click("opt-highlight", cx);
        window.click("search-find", cx);
        window.press("secondary-a", cx);
        window.input("ab", cx);
    });
    cx.run_until_parked();
    ui(cx, window, |_, cx| {
        assert_eq!(app.read(cx).search.view.as_ref().unwrap().read(cx).status, "3 matches");
        assert_eq!(editor(&app, cx).read(cx).marked_ranges().len(), 3);
    });
}

#[gpui_kit::test]
fn replace_in_files_asks_then_writes_closed_files_and_changes_open_tabs(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let folder = profile.0.join("tree");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("closed.txt"), "cat\r\ncat").unwrap();
    std::fs::write(folder.join("open.txt"), "a cat").unwrap();
    let (window, app) = open(cx, &profile);
    ui(cx, window, |window, cx| app.update(cx, |app, cx| app.open_paths(vec![folder.join("open.txt")], window, cx)));
    cx.run_until_parked();
    ui(cx, window, |window, cx| {
        app.update(cx, |app, cx| app.command(c::ID_FIF, window, cx));
        window.render_frame(cx);
        window.click("search-directory", cx);
        window.press("secondary-a", cx);
        window.input(&folder.display().to_string(), cx);
        window.click("search-find", cx);
        window.press("secondary-a", cx);
        window.input("cat", cx);
        window.click("search-replace", cx);
        window.input("dog", cx);
        window.click(("search-action", 1usize), cx);
    });
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("Yes");
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(folder.join("closed.txt")).unwrap(), "dog\r\ndog");
    assert_eq!(std::fs::read_to_string(folder.join("open.txt")).unwrap(), "a cat", "an open file is changed in its tab, not on disk");
    cx.read(|cx| {
        assert_eq!(editor(&app, cx).read(cx).model.text(), "a dog");
        assert!(app.read(cx).message.starts_with("Replaced 3 matches in 1 file and 1 open tab"), "{}", app.read(cx).message);
    });
}

#[gpui_kit::test]
fn an_earlier_search_stays_listed_under_the_new_one(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let (window, app) = with_file(cx, &profile, "one two");
    for term in ["one", "two"] {
        ui(cx, window, |window, cx| {
            app.update(cx, |app, cx| app.command(c::ID_FIND, window, cx));
            window.render_frame(cx);
            window.click("search-find", cx);
            window.press("secondary-a", cx);
            window.input(term, cx);
            window.click(("search-action", 3usize), cx);
        });
        cx.run_until_parked();
    }
    ui(cx, window, |window, cx| {
        window.render_frame(cx);
        window.click(("search-past", 0usize), cx);
        window.render_frame(cx);
        window.click(("search-past-result", 0usize), cx);
    });
    cx.run_until_parked();
    cx.read(|cx| assert_eq!(editor(&app, cx).read(cx).model.selected_text(), "one"));
}
