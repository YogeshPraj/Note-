use super::*;
use std::rc::Rc;

#[test]
fn cancelling_close_restores_each_documents_original_readonly_state() {
    let mut ws = Workspace::new(FakeSci::default());
    ws.new_tab();
    ws.new_tab();
    let protected = ws.tabs[0].doc;
    let editable = ws.tabs[1].doc;
    ws.with_doc(protected, |view| view.send(sci::SCI_SETREADONLY, 1, 0));
    let previous = ws.freeze_editing();
    for doc in [protected, editable] {
        assert_eq!(ws.with_doc(doc, |view| view.send(sci::SCI_GETREADONLY, 0, 0)), 1);
    }
    ws.thaw_editing(&previous);
    assert_eq!(ws.with_doc(protected, |view| view.send(sci::SCI_GETREADONLY, 0, 0)), 1);
    assert_eq!(ws.with_doc(editable, |view| view.send(sci::SCI_GETREADONLY, 0, 0)), 0);
}

#[test]
fn teardown_releases_each_workspace_reference_once_before_views_are_destroyed() {
    let released = Rc::new(RefCell::new(Vec::new()));
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), released: released.clone(), ..FakeSci::default() });
    for _ in 0..3 {
        ws.new_tab();
    }
    let documents: Vec<_> = ws.tabs.iter().map(|tab| tab.doc).collect();
    ws.attach_second(FakeSci { shown: Cell::new(900), released: released.clone(), ..FakeSci::default() });
    ws.attach_probe(FakeSci { shown: Cell::new(901), released: released.clone(), ..FakeSci::default() });
    assert!(ws.float_tab(0, Some(FakeSci { shown: Cell::new(902), released: released.clone(), ..FakeSci::default() })));
    released.borrow_mut().clear();
    ws.release_documents();
    ws.release_documents();
    let mut expected = documents;
    expected.extend([900, 901, 902]);
    expected.sort_unstable();
    released.borrow_mut().sort_unstable();
    assert_eq!(*released.borrow(), expected);
    assert!(ws.tabs.is_empty() && ws.floats.is_empty() && ws.second.is_none() && ws.probe.is_none());
}

#[test]
fn changing_monitors_updates_each_views_margins_without_changing_other_views_scale() {
    let mut ws = Workspace::new(FakeSci { next: Cell::new(100), scale: Cell::new(Some(100)), ..FakeSci::default() });
    ws.settings.bookmark_margin = true;
    ws.settings.line_numbers = true;
    ws.settings.fold_margin = true;
    for _ in 0..3 {
        ws.new_tab();
    }
    ws.attach_second(FakeSci { shown: Cell::new(900), scale: Cell::new(Some(150)), ..FakeSci::default() });
    assert!(ws.dock_tab(1, DockSide::Right));
    assert!(ws.float_tab(0, Some(FakeSci { shown: Cell::new(901), scale: Cell::new(Some(200)), ..FakeSci::default() })));
    ws.set_margins_visible(true);
    assert_eq!(*ws.sci.margins.borrow(), [16, 54, 16]);
    assert_eq!(*ws.second.as_ref().unwrap().view.margins.borrow(), [24, 81, 24]);
    assert_eq!(*ws.floats[0].view.as_ref().unwrap().margins.borrow(), [32, 108, 32]);
    ws.sci.scale.set(Some(200));
    ws.floats[0].view.as_ref().unwrap().scale.set(Some(100));
    ws.set_margins_visible(true);
    assert_eq!(*ws.sci.margins.borrow(), [32, 108, 32]);
    assert_eq!(*ws.second.as_ref().unwrap().view.margins.borrow(), [24, 81, 24]);
    assert_eq!(*ws.floats[0].view.as_ref().unwrap().margins.borrow(), [16, 54, 16]);
}
