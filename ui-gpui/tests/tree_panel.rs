#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
extern crate gpui_kit as gpui;

use gpui_kit::{AppContext as _, Entity, TestAppContext, WindowHandle, base::Root};
use notepp_ui_gpui::{
    contract::theme::Theme,
    theme,
    tree_panel::{NodeKind, TreeNode, TreePanel, TreePanelEvent},
};
use std::{cell::RefCell, rc::Rc};

fn nodes(expanded: bool) -> Vec<TreeNode> {
    let mut folder = TreeNode::new("a", "a", NodeKind::Folder { expanded });
    folder.children.push(TreeNode::new("a/x", "x.md", NodeKind::Item));
    folder.children.push(TreeNode::new("a/loading", "Loading…", NodeKind::Notice));
    let mut note = TreeNode::new("b", "b.md", NodeKind::Item);
    note.tags.push("work".into());
    vec![folder, note]
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<Root>, Entity<TreePanel>, Rc<RefCell<Vec<TreePanelEvent>>>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        theme::apply(&Theme::light(), cx).unwrap();
    });
    let mut panel = None;
    let handle = cx.add_window(|window, cx| {
        let view = cx.new(|cx| TreePanel::new("test-tree", "Notes", Some("Search notes or #tag"), window, cx));
        panel = Some(view.clone());
        Root::new(view, window, cx)
    });
    let panel = panel.unwrap();
    let events = Rc::new(RefCell::new(Vec::new()));
    let seen = events.clone();
    cx.update(|cx| cx.subscribe(&panel, move |_, event: &TreePanelEvent, _| seen.borrow_mut().push(event.clone())).detach());
    (handle, panel, events)
}

#[gpui::test]
fn enter_toggles_folders_opens_items_and_updates_keep_the_selection(cx: &mut TestAppContext) {
    let (handle, panel, events) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        panel.update(cx, |panel, cx| {
            panel.set_nodes(&nodes(false), cx);
            panel.focus(window, cx);
        });
    })
    .unwrap();
    cx.simulate_keystrokes(handle.into(), "down enter down enter");
    assert_eq!(*events.borrow(), [TreePanelEvent::Expanded("a".into()), TreePanelEvent::Activate("a/x".into())]);
    cx.update(|cx| panel.update(cx, |panel, cx| panel.set_nodes(&nodes(true), cx)));
    assert_eq!(cx.read(|cx| panel.read(cx).selected_item(cx)), Some("a/x".into()));
    // Moving down skips the notice row, which nothing can open, and a row that is gone leaves nothing selected.
    cx.simulate_keystrokes(handle.into(), "down enter");
    assert_eq!(events.borrow().last(), Some(&TreePanelEvent::Activate("b".into())));
    cx.update(|cx| panel.update(cx, |panel, cx| panel.set_nodes(&[], cx)));
    assert_eq!(cx.read(|cx| panel.read(cx).selected(cx)), None);
}

#[gpui::test]
fn typing_in_the_search_box_reports_the_query(cx: &mut TestAppContext) {
    let (handle, panel, events) = open(cx);
    cx.update(|cx| panel.update(cx, |panel, cx| panel.set_nodes(&nodes(true), cx)));
    cx.update_window(handle.into(), |_, window, cx| panel.update(cx, |panel, cx| panel.focus_search(window, cx))).unwrap();
    cx.simulate_input(handle.into(), "#work");
    assert_eq!(events.borrow().last(), Some(&TreePanelEvent::Query("#work".into())));
    assert_eq!(cx.read(|cx| panel.read(cx).query(cx)), "#work");
}
